"""Move signed release events through CNB into the existing QQ delivery queue."""

import argparse
import base64
from contextlib import closing
import hashlib
import hmac
import http.client
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import tempfile
import time
from urllib.parse import quote


REPOSITORY = "Kiramei/baas-tauri"
CNB_REMOTE = "https://cnb.cool/kiramei/baas-tauri.git"
OUTBOX_REF = "refs/heads/qq-release-notifications"
HOOK_PATH = "/hooks/baas-qq-release"
MAX_PAYLOAD_BYTES = 2 * 1024 * 1024
APP_TAG = re.compile(r"v?\d+\.\d+\.\d+(?:\.post\d+)?", re.ASCII)
BAASX_TAG = re.compile(r"baasx-v?\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?", re.ASCII)
NOTICE_FILE = re.compile(r"([1-9][0-9]*)\.json")


def release_notice(tag, release):
    if not (APP_TAG.fullmatch(tag) or BAASX_TAG.fullmatch(tag)):
        raise ValueError("Unsupported QQ release tag")
    if (release.get("tag_name") != tag or release.get("draft") is not False
            or type(release.get("id")) is not int or release["id"] <= 0
            or type(release.get("prerelease")) is not bool
            or (APP_TAG.fullmatch(tag) and release["prerelease"])):
        raise ValueError("Expected a published release for the requested tag")
    body = release.get("body")
    if body is not None and not isinstance(body, str):
        raise ValueError("Invalid release notes")
    return {
        "action": "published",
        "repository": {"full_name": REPOSITORY},
        "release": {key: release.get(key) for key in ("id", "tag_name", "draft", "prerelease", "body")},
    }


def signature(secret, payload):
    return "sha256=" + hmac.new(secret, payload, hashlib.sha256).hexdigest()


def signed_notice(tag, release, secret):
    payload = json.dumps(release_notice(tag, release), ensure_ascii=False, sort_keys=True).encode("utf-8")
    if len(payload) > MAX_PAYLOAD_BYTES:
        raise ValueError("Release notes exceed the QQ receiver's request limit")
    return json.dumps({"payload": base64.b64encode(payload).decode("ascii"),
                       "signature": signature(secret, payload)}).encode("ascii") + b"\n"


def verified_notice(data, release_id, secret):
    envelope = json.loads(data)
    payload = base64.b64decode(envelope["payload"], validate=True)
    signed = envelope["signature"]
    if (not isinstance(signed, str) or not signed.isascii() or len(payload) > MAX_PAYLOAD_BYTES
            or not hmac.compare_digest(signed, signature(secret, payload))):
        raise ValueError("Invalid notification signature")
    notice = json.loads(payload)
    release = notice["release"]
    if notice != release_notice(release["tag_name"], release) or release["id"] != release_id:
        raise ValueError("Notification does not match its release identity")
    return payload, signed


def git(repository, *args, data=None, check=True):
    return subprocess.run(["git", "-C", str(repository), *args], input=data, stdout=subprocess.PIPE,
                          check=check, timeout=40)


def outbox_tip(repository, remote):
    ref = git(repository, "ls-remote", "--exit-code", "--refs", remote, OUTBOX_REF, check=False)
    if ref.returncode == 2:
        return None
    ref.check_returncode()
    git(repository, "fetch", "--quiet", "--depth=1", "--no-tags", remote, OUTBOX_REF)
    return git(repository, "rev-parse", "FETCH_HEAD").stdout.decode("ascii").strip()


def publish(remote, tag, release, secret):
    envelope = signed_notice(tag, release, secret)
    with tempfile.TemporaryDirectory(prefix="qq-release-publish-") as directory:
        git(directory, "init", "--bare", "--quiet")
        path = f"{release['id']}.json"
        blob = git(directory, "hash-object", "-w", "--stdin", data=envelope).stdout.decode("ascii").strip()
        for attempt in range(4):
            tip = outbox_tip(directory, remote)
            git(directory, "read-tree", tip or "--empty")
            git(directory, "update-index", "--add", "--cacheinfo", f"100644,{blob},{path}")
            tree = git(directory, "write-tree").stdout.decode("ascii").strip()
            if tip and git(directory, "rev-parse", tip + "^{tree}").stdout.decode("ascii").strip() == tree:
                return
            parents = ["-p", tip] if tip else []
            commit = git(directory, "-c", "user.name=github-actions[bot]", "-c",
                         "user.email=41898282+github-actions[bot]@users.noreply.github.com",
                         "commit-tree", tree, *parents, "-m", f"Queue QQ notification for {tag}")
            update = commit.stdout.decode("ascii").strip() + ":" + OUTBOX_REF
            push = git(directory, "push", remote, update, check=False)
            if push.returncode == 0:
                return
            if attempt == 3:
                push.check_returncode()
            time.sleep(2 ** attempt)


def enqueue(port, payload, signed):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=8)
    try:
        connection.request("POST", HOOK_PATH, payload, {
            "Content-Type": "application/json",
            "X-GitHub-Event": "release_ready",
            "X-Hub-Signature-256": signed,
        })
        status = connection.getresponse().status
        if status != 202:
            raise ValueError(f"QQ receiver returned HTTP {status}")
    finally:
        connection.close()


def poll(remote, state, port, secret):
    with tempfile.TemporaryDirectory(prefix="qq-release-poll-") as directory:
        git(directory, "init", "--bare", "--quiet")
        tip = outbox_tip(directory, remote)
        if not tip:
            return
        database = (state / "deliveries.sqlite3").as_uri() + "?mode=ro"
        with closing(sqlite3.connect(database, uri=True, timeout=8)) as db:
            ready = {row[0] for row in db.execute("SELECT id FROM deliveries WHERE ready=1 OR sent=1")}
        blobs = git(directory, "ls-tree", "-z", tip).stdout.split(b"\0")
        failed = False
        for entry in blobs:
            if not entry:
                continue
            metadata, name = entry.decode("utf-8", errors="replace").split("\t", 1)
            match = NOTICE_FILE.fullmatch(name)
            mode, kind, blob = metadata.split()
            if not match or mode != "100644" or kind != "blob":
                continue
            release_id = int(match[1])
            if release_id in ready:
                continue
            try:
                size = int(git(directory, "cat-file", "-s", blob).stdout)
                if size > 2 * MAX_PAYLOAD_BYTES:
                    raise ValueError("Notification envelope is too large")
                data = git(directory, "cat-file", "blob", blob).stdout
                payload, signed = verified_notice(data, release_id, secret)
                enqueue(port, payload, signed)
                print(f"Release {release_id} accepted by the QQ receiver", flush=True)
            except (ValueError, KeyError, TypeError, AttributeError, OSError, http.client.HTTPException) as exc:
                print(f"Could not queue release {release_id} ({exc})", file=sys.stderr)
                failed = True
        if failed:
            raise ValueError("Some QQ notifications could not be queued")


def secret_from_env(name):
    secret = os.environ.get(name)
    if not secret:
        raise ValueError(f"Missing {name}")
    return secret.encode("utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    writer = commands.add_parser("publish")
    writer.add_argument("tag")
    commands.add_parser("poll")
    args = parser.parse_args()
    try:
        if args.command == "publish":
            if os.environ.get("GITHUB_REPOSITORY") != REPOSITORY or not os.environ.get("CNB_TOKEN"):
                raise ValueError("QQ publication requires the source repository and CNB credentials")
            if not (APP_TAG.fullmatch(args.tag) or BAASX_TAG.fullmatch(args.tag)):
                raise ValueError("Unsupported QQ release tag")
            secret = secret_from_env("QQ_WEBHOOK_SECRET")
            release = json.loads(subprocess.check_output(
                ["gh", "api", f"repos/{REPOSITORY}/releases/tags/{quote(args.tag, safe='')}"], timeout=30))
            publish(CNB_REMOTE, args.tag, release, secret)
            print(f"Release {args.tag} notification stored on CNB")
        else:
            poll(CNB_REMOTE, Path(os.environ["STATE_DIRECTORY"]), int(os.environ.get("HOOK_PORT", "23841")),
                 secret_from_env("HOOK_SECRET"))
    except (ValueError, KeyError, OSError, sqlite3.Error, subprocess.SubprocessError) as exc:
        parser.exit(1, f"{exc}\n")


if __name__ == "__main__":
    main()
