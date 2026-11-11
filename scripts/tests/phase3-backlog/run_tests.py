#!/usr/bin/env python3
"""Check harness for scripts/phase3-backlog.py against a fake `gh`.

Run: python3 scripts/tests/phase3-backlog/run_tests.py
Needs only the standard library. Exits non-zero if any check fails.
"""
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
SCRIPT = os.path.join(REPO, "scripts", "phase3-backlog.py")

spec = importlib.util.spec_from_file_location("p3", SCRIPT)
p3 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(p3)

passed = failed = 0


def check(name, cond, detail=""):
    global passed, failed
    if cond:
        passed += 1
        print("PASS", name)
    else:
        failed += 1
        print("FAIL", name, ("| " + detail) if detail else "")


def seed():
    """Mock GitHub state matching 2026-11-11 (before the update)."""
    issues = []
    titles = {30: "Wire heuristic scanner into `validate --strict`",
              31: "Rotation tracking",
              32: "Policies enforcement",
              33: "Pre-commit hook",
              34: "Audit log",
              35: "Schema-aware secret-scan CI job",
              36: "`secretweaver scan` standalone command",
              37: "Production safety rules pack"}
    olds = {31: (p3.OLD_31, p3.NEW_31), 32: (p3.OLD_32, p3.NEW_32), 33: (p3.OLD_33, p3.NEW_33),
            34: (p3.OLD_34, p3.NEW_34), 35: (p3.OLD_35, p3.NEW_35), 36: (p3.OLD_36, p3.NEW_36)}
    for n in range(30, 38):
        body = olds[n][0] if n in olds else "## Scope\noriginal body\n\n**FRD**: FR-SEC-%d\n" % (n - 29)
        issues.append({"number": n, "title": titles[n], "body": body, "state": "open",
                       "labels": [{"name": "kind:feature"}],
                       "milestone": {"number": 3, "title": p3.M3_TITLE}})
    for n, frag in ((11, "AWS"), (12, "Vault")):
        issues.append({"number": n, "title": "%s provider" % frag,
                       "body": "## Scope\n%s body\n\n**FRD**: FR-PRV-%d\n" % (frag, n - 6),
                       "state": "open", "labels": [{"name": "kind:feature"}],
                       "milestone": {"number": 2, "title": "Phase 2"}})
    return {"milestones": [{"number": 1, "title": "v0.1.0", "description": "d", "state": "closed"},
                           {"number": 2, "title": "Phase 2", "description": "d", "state": "open"},
                           {"number": 3, "title": p3.M3_TITLE,
                            "description": "Validation mode, scanner, policies, rotation, audit log.",
                            "state": "open"}],
            "labels": ["kind:feature", "kind:chore", "area:security", "area:providers"],
            "issues": issues}


def run(args, state_file, log_file, bin_dir):
    env = dict(os.environ, MOCK_STATE=state_file, MOCK_LOG=log_file,
               PATH=bin_dir + ":" + os.environ["PATH"])
    proc = subprocess.run([sys.executable, SCRIPT] + args, capture_output=True, text=True, env=env)
    return proc


def writes(log_file):
    if not os.path.exists(log_file):
        return []
    return [l.rstrip("\n") for l in open(log_file)]


def scenario():
    tmp = tempfile.mkdtemp(prefix="p3t-")
    state_file, log_file = os.path.join(tmp, "state.json"), os.path.join(tmp, "writes.log")
    json.dump(seed(), open(state_file, "w"))
    open(log_file, "w").close()
    return tmp, state_file, log_file


bin_dir = tempfile.mkdtemp(prefix="p3t-bin-")
shutil.copy(os.path.join(HERE, "mock_gh.py"), os.path.join(bin_dir, "gh"))
os.chmod(os.path.join(bin_dir, "gh"), 0o755)

# 1) plan-script parity: the new-issue bodies in the plan are the script's
plan = open(os.path.join(REPO, "plans", "phase-3-fully-featured.md")).read()
blocks = re.findall(r"```markdown\n(.*?)```", plan, re.S)
check("plan holds 8 issue bodies", len(blocks) == 8, "found %d" % len(blocks))
ok = all(any(b.strip() == body.strip() for b in blocks) for *_, body in p3.NEW_ISSUES)
check("plan bodies are identical to the script's", ok)
check("script still matches plan section 5.3 titles",
      all(("*%s*" % t) in plan or t in plan for _, t, *_ in p3.NEW_ISSUES))

# 2) dry run: reports the changes, writes nothing
tmp, sf, lf = scenario()
p = run(["--dry-run"], sf, lf, bin_dir)
check("dry run exit 0", p.returncode == 0, p.stdout[-300:])
check("dry run lists 18 planned changes", p.stdout.count("\n  - ") == 18,
      "counted %d" % p.stdout.count("\n  - "))
check("dry run writes nothing", writes(lf) == [])
check("dry run names milestone creation", "create milestone 'Phase 3.2" in p.stdout)
check("dry run names all 8 new issues", all(("create %s '" % r) in p.stdout for r, *_ in p3.NEW_ISSUES))
check("dry run names the 6 rewrites", all(("rewrite the body of #%d" % n) in p.stdout for n in p3.REWRITES))
check("dry run names the 2 notes",
      sum(1 for l in p.stdout.splitlines() if l.startswith("  - ") and "Phase 3 note to #" in l) == 2)
shutil.rmtree(tmp)

# 3) preconditions: refused runs change nothing
tmp, sf, lf = scenario()
state = json.load(open(sf))
state["issues"][1]["title"] = "renamed"  # #31
json.dump(state, open(sf, "w"))
p = run([], sf, lf, bin_dir)
check("renamed title: exit 2", p.returncode == 2, p.stdout[-200:])
check("renamed title: no writes", writes(lf) == [])
shutil.rmtree(tmp)

tmp, sf, lf = scenario()
state = json.load(open(sf))
for i in state["issues"]:
    if i["number"] == 32:
        i["body"] = "drifted"
json.dump(state, open(sf, "w"))
p = run([], sf, lf, bin_dir)
check("drifted body: exit 2 and names #32", p.returncode == 2 and "#32 body changed" in p.stdout)
check("drifted body: no writes", writes(lf) == [])
shutil.rmtree(tmp)

tmp, sf, lf = scenario()
state = json.load(open(sf))
state["labels"].remove("area:providers")
json.dump(state, open(sf, "w"))
p = run([], sf, lf, bin_dir)
check("missing label: exit 2", p.returncode == 2 and "area:providers" in p.stdout)
shutil.rmtree(tmp)

tmp, sf, lf = scenario()
state = json.load(open(sf))
for i in state["issues"]:
    if i["number"] == 33:
        i["state"] = "closed"
json.dump(state, open(sf, "w"))
p = run([], sf, lf, bin_dir)
check("closed issue: exit 2", p.returncode == 2 and "#33 is closed" in p.stdout)
shutil.rmtree(tmp)

# 4) full apply
tmp, sf, lf = scenario()
p = run([], sf, lf, bin_dir)
w = writes(lf)
check("apply exit 0", p.returncode == 0, p.stdout[-300:])
check("apply performed 18 writes", len(w) == 18, "saw %d" % len(w))
check("apply created the milestone", any(x.startswith("POST milestone 'Phase 3.2") for x in w))
check("apply extended milestone 3", any(x.startswith("PATCH milestone 3") for x in w))
check("apply created 8 issues", sum(x.startswith("POST issue") for x in w) == 8)
check("apply patched 8 bodies (6 rewrites + 2 notes)",
      sum(x.startswith("PATCH issue") and "'body'" in x for x in w) == 8,
      "saw %d body patches" % sum(x.startswith("PATCH issue") and "'body'" in x for x in w))
check("apply ends with all checks passed", "All checks passed: the backlog matches the plan." in p.stdout)
state = json.load(open(sf))
n3 = [i for i in state["issues"] if i["title"] == p3.NEW_ISSUES[2][1]][0]
check("N3 created in the new milestone", n3["milestone"]["title"] == p3.M32)
check("N3 carries the labels", sorted(l["name"] for l in n3["labels"]) == ["area:providers", "kind:feature"])
n1 = [i for i in state["issues"] if i["title"] == p3.NEW_ISSUES[0][1]][0]
check("N1 created in milestone 3", n1["milestone"]["number"] == 3)
b31 = [i for i in state["issues"] if i["number"] == 31][0]
check("#31 body is the new text", b31["body"].rstrip() == p3.NEW_31.rstrip())
b11 = [i for i in state["issues"] if i["number"] == 11][0]
check("#11 has exactly one note", b11["body"].count("**Phase 3 note") == 1)

# 5) idempotency
p = run([], sf, lf, bin_dir)
w2 = writes(lf)
check("second apply: nothing left", p.stdout.startswith("Nothing to change."), p.stdout[:200])
check("second apply: no new writes", len(w2) == 18, "saw %d" % len(w2))
check("second apply: all checks passed", "All checks passed" in p.stdout)
p = run(["--dry-run"], sf, lf, bin_dir)
check("dry run after apply: nothing to change + checks pass",
      "Nothing to change." in p.stdout and "All checks passed" in p.stdout)

# 6) drift layers after apply
state = json.load(open(sf))
for i in state["issues"]:
    if i["number"] == 34:
        i["body"] = "tampered"
json.dump(state, open(sf, "w"))
p = run(["--dry-run"], sf, lf, bin_dir)
check("tampered body after apply: preflight refuses (exit 2)",
      p.returncode == 2 and "#34 body changed since 2026-11-11" in p.stdout)
state = json.load(open(sf))
for i in state["issues"]:
    if i["number"] == 34:
        i["body"] = p3.NEW_34
    if i["title"] == p3.NEW_ISSUES[0][1]:
        i["milestone"] = {"number": 2, "title": "Phase 2"}   # N1 in the wrong milestone
json.dump(state, open(sf, "w"))
p = run(["--dry-run"], sf, lf, bin_dir)
check("wrong milestone after apply: verification fails (exit 1)",
      p.returncode == 1 and "sits in milestone 2" in p.stdout and "Verification failed" in p.stdout)

# 7) milestones-only mode
tmp, sf, lf = scenario()
p = run(["--milestones-only"], sf, lf, bin_dir)
check("milestones-only plans 2 changes", p.stdout.count("\n  - ") == 2, p.stdout[:400])
p = run(["--milestones-only"], sf, lf, bin_dir)
check("milestones-only apply: 2 writes", len(writes(lf)) == 2, "saw %d" % len(writes(lf)))
p = run(["--milestones-only", "--dry-run"], sf, lf, bin_dir)
check("milestones-only idempotent + checks pass",
      "Nothing to change." in p.stdout and "All checks passed" in p.stdout)
shutil.rmtree(tmp)

# 8) --show-bodies surfaces texts
tmp, sf, lf = scenario()
p = run(["--dry-run", "--show-bodies"], sf, lf, bin_dir)
check("--show-bodies prints new body of #31",
      p3.NEW_31.splitlines()[1] in p.stdout, p.stdout[-200:])
check("--show-bodies prints N1 body", "N1 " in p.stdout and "git-crypt-init" in p.stdout)
shutil.rmtree(tmp)

# 9) missing gh: error, exit 1
env = dict(os.environ, MOCK_STATE="/nonexistent", MOCK_LOG="/nonexistent", PATH="/nonexistent")
p = subprocess.run([sys.executable, SCRIPT, "--dry-run"], capture_output=True, text=True, env=env)
check("missing gh: exit 1 with a clear error", p.returncode == 1 and "gh is not installed" in p.stderr)

shutil.rmtree(bin_dir)
print("\n%d checks, %d failed" % (passed, failed))
sys.exit(1 if failed else 0)
