"""Exercise the issue workflow with real form definitions and a local gh stand-in."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
TEMPLATES = ROOT / ".github" / "ISSUE_TEMPLATE"


def fake_gh(args):
    _, path, *flags = args
    method = flags[flags.index("--method") + 1] if "--method" in flags else "GET"
    data = json.load(sys.stdin) if "--input" in flags else {}
    file = Path(os.environ["FAKE_GITHUB"])
    state = json.loads(file.read_text())
    issue = state["issue"]
    path = path.removeprefix("repos/example/project/issues/42")
    if method == "GET" and path == "":
        result = issue
    elif method == "GET" and path == "/comments":
        result = [state["comments"]]
    elif method == "POST" and path == "/comments":
        state["comments"].append({"body": data["body"], "user": {"login": "github-actions[bot]"}})
        result = {}
    elif method == "POST" and path == "/labels":
        for name in data["labels"]:
            if {"name": name} not in issue["labels"]:
                issue["labels"].append({"name": name})
        result = issue["labels"]
    elif method == "DELETE" and path == "/labels/Needs%20Form":
        issue["labels"].remove({"name": "Needs Form"})
        result = issue["labels"]
    elif method == "PATCH" and path == "":
        issue.update(data)
        result = issue
    else:
        raise ValueError((method, path))
    file.write_text(json.dumps(state))
    print(json.dumps(result))


class IssueIntake(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        paths = sorted(TEMPLATES.glob("*.yml"))
        data = subprocess.check_output(
            ["ruby", "-rjson", "-ryaml", "-e",
             "puts JSON.generate(ARGV.map { |file| YAML.safe_load(File.read(file)) })",
             *paths], text=True)
        cls.templates = dict(zip((p.stem for p in paths), json.loads(data)))

    def submit(self, state, action):
        with tempfile.TemporaryDirectory() as directory:
            tmp = Path(directory)
            database = tmp / "state.json"
            database.write_text(json.dumps(state))
            event = tmp / "event.json"
            event.write_text(json.dumps({"action": action, "issue": {"number": 42}}))
            gh = tmp / "gh"
            gh.write_text(f"#!{sys.executable}\nimport runpy\nrunpy.run_path({str(Path(__file__).resolve())!r}, run_name='__main__')\n")
            gh.chmod(0o755)
            env = {**os.environ, "PATH": str(tmp) + os.pathsep + os.environ["PATH"],
                   "GITHUB_REPOSITORY": "example/project", "GITHUB_EVENT_PATH": str(event),
                   "FAKE_GITHUB": str(database), "PYTHONDONTWRITEBYTECODE": "1"}
            subprocess.run(["ruby", "scripts/ci/issue_intake.rb"], env=env, cwd=ROOT, check=True)
            return json.loads(database.read_text())

    @staticmethod
    def fresh(body):
        return {"issue": {"state": "open", "body": body, "labels": [],
                          "user": {"type": "User", "login": "reporter"}}, "comments": []}

    @staticmethod
    def body(form, **answers):
        sections = []
        for field in form["body"]:
            if field.get("validations", {}).get("required"):
                attrs = field["attributes"]
                value = answers.get(field["id"], attrs.get("options", ["Report details"])[0])
                sections.append(f"### {attrs['label']}\n\n{value}")
        return "\r\n\r\n".join(sections)

    def test_catalog_and_forms(self):
        names = {x["name"] for x in json.loads((ROOT / ".github/labels.json").read_text())}
        self.assertIn("Needs Form", names)
        self.assertIs(self.templates["config"]["blank_issues_enabled"], False)
        for name, form in self.templates.items():
            if name == "config":
                continue
            with self.subTest(form=name):
                expected = set(form["labels"])
                for field in form["body"]:
                    if field["id"] == "area":
                        opts = field["attributes"]["options"]
                        self.assertLessEqual(set(opts) - {"Other / Unsure"}, names)
                        expected.add(opts[0])
                self.assertLessEqual(expected, names)
                result = self.submit(self.fresh(self.body(form)), "opened")
                self.assertEqual(result["issue"]["state"], "open")
                self.assertEqual({x["name"] for x in result["issue"]["labels"]}, expected)

    def test_close_then_recover_once(self):
        feature = self.templates["2-feature"]
        missing = self.body(feature, outcome="<!-- missing -->\n_No response_")
        state = self.submit(self.fresh(missing), "opened")
        self.assertEqual(state["issue"]["state"], "closed")
        self.assertIn({"name": "Needs Form"}, state["issue"]["labels"])
        self.assertEqual(len(state["comments"]), 1)
        state["issue"].update(state="open", body=self.body(feature, area="Unknown module"))
        state = self.submit(state, "reopened")
        self.assertEqual(state["issue"]["state"], "closed")
        self.assertEqual(len(state["comments"]), 1)
        example = "### Example\nRun two tasks.\n```text\n### 功能模块 / Affected area\n```"
        state["issue"]["body"] = self.body(feature, area="Scheduler", **{"use-case": example})
        state = self.submit(state, "edited")
        self.assertEqual(state["issue"]["state"], "open")
        self.assertEqual({x["name"] for x in state["issue"]["labels"]}, {"Feature Request", "Scheduler"})

    def test_existing_reports_and_renovate(self):
        historical = self.fresh("An existing report")
        self.assertEqual(self.submit(historical, "edited"), historical)
        dashboard = self.fresh("Dependency groups")
        dashboard["issue"].update(title="Dependency Dashboard", user={"type": "Bot", "login": "renovate[bot]"})
        self.assertEqual(self.submit(dashboard, "opened"), dashboard)
        dashboard["issue"]["user"] = {"type": "User", "login": "reporter"}
        self.assertEqual(self.submit(dashboard, "opened")["issue"]["state"], "closed")


if __name__ == "__main__":
    if os.environ.get("FAKE_GITHUB"):
        fake_gh(sys.argv[1:])
    else:
        unittest.main()
