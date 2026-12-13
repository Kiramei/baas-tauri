"""Execute the same release action code with fixtures and a network-free sender."""
import hashlib
import hmac
import importlib.util
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]


class ReleaseContracts(unittest.TestCase):
    def test_qq_transports_signed_release_notes_and_skips_queued_deliveries(self):
        spec = importlib.util.spec_from_file_location(
            "qq_transport", ROOT / "scripts/qq-release-notify/transport.py")
        transport = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(transport)
        first = {"id": 41, "tag_name": "0.0.13", "body": "## QQ 更新说明\n- 桌面更新",
                 "draft": False, "prerelease": False}
        second = {"id": 42, "tag_name": "baasx-v0.1.8-rc.1", "body": "## QQ 更新说明\n- 命令行更新",
                  "draft": False, "prerelease": True}
        secret = b"fixture"
        with tempfile.TemporaryDirectory() as tmp:
            state = Path(tmp)
            remote = state / "cnb.git"
            subprocess.run(["git", "init", "--bare", "--quiet", str(remote)], check=True)
            transport.publish(remote.as_uri(), first["tag_name"], first, secret)
            transport.publish(remote.as_uri(), second["tag_name"], second, secret)
            ref = transport.OUTBOX_REF
            tip = transport.git(remote, "rev-parse", ref).stdout
            transport.publish(remote.as_uri(), second["tag_name"], second, secret)
            self.assertEqual(transport.git(remote, "rev-parse", ref).stdout, tip)
            self.assertEqual(transport.git(remote, "ls-tree", "--name-only", ref).stdout.splitlines(),
                             [b"41.json", b"42.json"])
            with sqlite3.connect(state / "deliveries.sqlite3") as db:
                db.execute("CREATE TABLE deliveries (id INTEGER PRIMARY KEY, sent INTEGER, ready INTEGER)")
                db.execute("INSERT INTO deliveries VALUES (41, 0, 1)")
            db.close()
            with patch.object(transport.http.client, "HTTPConnection") as http:
                connection = http.return_value
                connection.getresponse.return_value.status = 202
                transport.poll(remote.as_uri(), state, 23841, secret)
                http.assert_called_once_with("127.0.0.1", 23841, timeout=8)
                connection.request.assert_called_once()
                method, route, body, headers = connection.request.call_args.args
                self.assertEqual((method, route, headers["X-GitHub-Event"]),
                                 ("POST", transport.HOOK_PATH, "release_ready"))
                self.assertEqual(json.loads(body)["release"], second)
                self.assertEqual(headers["X-Hub-Signature-256"],
                                 "sha256=" + hmac.new(secret, body, hashlib.sha256).hexdigest())
            envelope = json.loads(transport.git(remote, "show", ref + ":42.json").stdout)
            envelope["signature"] = "sha256=" + "0" * 64
            with self.assertRaisesRegex(ValueError, "signature"):
                transport.verified_notice(json.dumps(envelope), 42, secret)

    def test_release_asset_validation_and_monotonic_promotion(self):
        def call(args, data):
            return subprocess.run(["node","scripts/ci/release-contract.mjs",*args],
                                  cwd=ROOT,input=json.dumps(data),text=True,capture_output=True)
        for tag, expected in [("1.2.3","false"), ("1.2.4.rc1","false"), ("1.2.3.post2","true")]:
            result=call(["promote",tag],[[{"tag_name":"1.2.3.post1"}]])
            self.assertEqual((result.returncode,result.stdout.strip()),(0,expected))
        for kind in ["app","updater","baasx"]:
            self.assertNotEqual(call(["verify",kind,"v1.2.3"],{"assets":[]}).returncode,0)
        good=["SHA256SUMS"]+[f"baasx-1.2.3-{platform}{ext}" for platform in
              ("Linux-X64","Linux-ARM64","macOS-ARM64","macOS-X64","Windows-X64","Windows-ARM64") for ext in ("-bun.tgz",".tar.gz")]
        good += [f"baasx-1.2.3-Linux-ARMV7L{ext}" for ext in ("-node.tgz", ".tar.gz")]
        self.assertNotEqual(call(["verify","baasx","baasx-v1.2.3"],
                                {"assets":[{"name":s} for s in good + ["archive.sig"]]}).returncode,0)
        self.assertEqual(call(["verify","baasx","baasx-v1.2.3"],
                              {"assets":[{"name":s} for s in good]}).returncode,0)
        old = ["SHA256SUMS"] + [f"baasx-0.1.4-{platform}{ext}" for platform in
               ("Linux-X64", "macOS-ARM64", "Windows-X64") for ext in ("-bun.tgz", ".tar.gz")]
        self.assertEqual(call(["verify", "baasx", "baasx-v0.1.4"],
                              {"assets": [{"name": name} for name in old]}).returncode, 0)
        self.assertNotEqual(call(["verify", "baasx", "baasx-v0.1.5-rc.1"],
                                 {"assets": [{"name": name.replace("0.1.4", "0.1.5-rc.1")} for name in old]}).returncode, 0)

    def test_cnb_wait_ready_only_fails_before_polling(self):
        import textwrap
        action=(ROOT/".github/actions/sync-cnb-release/action.yml").read_text()
        source=action.split("    - name: Wait for GitHub release\n",1)[1].split("    - name:",1)[0]
        script=textwrap.dedent(source.split("      run: |\n",1)[1])
        with tempfile.TemporaryDirectory() as tmp:
            for name,body in [("gh","exit 1"),("sleep","touch \"$MARKER\"; exit 77")]:
                executable=Path(tmp,name); executable.write_text("#!/bin/sh\n"+body+"\n"); executable.chmod(0o755)
            env={**os.environ,"PATH":tmp+os.pathsep+os.environ["PATH"], "WAIT_TIMEOUT_MINUTES":"0",
                 "TAG_NAME":"v1.2.3","MINIMUM_ASSETS":"1","POLL_INTERVAL_SECONDS":"60","MARKER":tmp+"/slept"}
            result=subprocess.run(["bash","-c",script],cwd=tmp,env=env,capture_output=True)
            self.assertEqual(result.returncode,1)
            self.assertFalse(Path(env["MARKER"]).exists())
