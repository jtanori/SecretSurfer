#!/usr/bin/env python3
"""Check harness for scripts/ci-local.sh, including its --help update commands.

Run: python3 scripts/tests/ci-local/run_tests.py
Needs bash, git and the standard library. Fake cargo/rustc/rustdoc/rustup are
generated in a temporary directory and log every call to $FAKE_LOG. Each
scenario runs the copy of the script inside its own throwaway git checkout,
because the printed commands depend on the branch of the checkout that
contains the script. Exits non-zero if any check fails.
"""
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
SCRIPT = os.path.join(REPO, "scripts", "ci-local.sh")

FAKES = {
    "cargo": """#!/bin/sh
printf 'cargo %s\\n' "$*" >> "$FAKE_LOG"
case "$1 $2" in
"--version ") echo 'cargo 1.95.0 (gitabe10a3c 2026-10-30)' ;;
"--version -"|"--version --list") cat <<'EOF'
cargo 1.95.0 (gitabe10a3c 2026-10-30)
release: 1.95.0
commit-hash: gitabe10a3c
commit-date: 2026-10-30
host: x86_64-unknown-linux-gnu
EOF
;;
"--list") cat <<'EOF'
Installed Commands:
build
check
doc
fetch
fmt
test
EOF
;;
*) : ;;
esac
""",
    "rustc": """#!/bin/sh
printf 'rustc %s\\n' "$*" >> "$FAKE_LOG"
case "$1 $2" in
"--version ") echo 'rustc 1.95.0 (gitabe10a3c 2026-10-30)' ;;
"--version --verbose") cat <<'EOF'
rustc 1.95.0 (gitabe10a3c 2026-10-30)
binary: rustc
commit-hash: gitabe10a3c
commit-date: 2026-10-30
host: x86_64-unknown-linux-gnu
release: 1.95.0
EOF
;;
*) : ;;
esac
""",
    "rustdoc": """#!/bin/sh
printf 'rustdoc %s\\n' "$*" >> "$FAKE_LOG"
echo 'rustdoc 1.95.0 (gitabe10a3c 2026-10-30)'
""",
    "rustup": """#!/bin/sh
printf 'rustup %s\\n' "$*" >> "$FAKE_LOG"
case "$1" in
--version) echo 'rustup 1.28.2 (2026-09-26)' ;;
show) cat <<'EOF'
Default host: x86_64-unknown-linux-gnu
rustup home: /home/user/.rustup

installed toolchains
====================
stable-x86_64-unknown-linux-gnu (default)
1.88.0-x86_64-unknown-linux-gnu
EOF
;;
*) : ;;
esac
""",
}

passed = failed = 0


def check(name, cond, detail=""):
    global passed, failed
    if cond:
        passed += 1
        print("PASS", name)
    else:
        failed += 1
        print("FAIL", name, ("| " + str(detail)) if detail else "")


def run(script, args, env_extra=None, cwd=None):
    env = dict(os.environ)
    env["PATH"] = BIN + ":" + env["PATH"]
    env["FAKE_LOG"] = FAKE_LOG
    if env_extra:
        env.update(env_extra)
    return subprocess.run(["bash", script] + args, capture_output=True, text=True,
                          env=env, cwd=cwd)


def git(args, cwd, check_rc=True):
    r = subprocess.run(["git"] + args, capture_output=True, text=True, cwd=cwd)
    if check_rc:
        assert r.returncode == 0, (args, r.stderr)
    return r


def make_repo(tmp, remote=False):
    """A git checkout at tmp with the script under test and a fake origin."""
    os.makedirs(os.path.join(tmp, "scripts"))
    shutil.copy(SCRIPT, os.path.join(tmp, "scripts", "ci-local.sh"))
    with open(os.path.join(tmp, "Cargo.toml"), "w") as f:
        f.write('[package]\nname = "x"\nversion = "0.1.0"\nedition = "2024"\nrust-version = "1.88"\n')
    with open(os.path.join(tmp, ".gitignore"), "w") as f:
        f.write("target/\n")
    git(["init", "-q", "-b", "main"], tmp)
    git(["config", "user.email", "t@example.com"], tmp)
    git(["config", "user.name", "T"], tmp)
    git(["add", "-A"], tmp)
    git(["commit", "-qm", "init"], tmp)
    if remote:
        bare = tmp + ".remote.git"
        git(["init", "-q", "--bare", bare], tmp)
        git(["symbolic-ref", "HEAD", "refs/heads/main"], bare)
        git(["remote", "add", "origin", bare], tmp)
        git(["push", "-qu", "origin", "main"], tmp)
    return tmp


def norm(text):
    return " ".join(text.split())


TMP = tempfile.mkdtemp(prefix="cit-")
BIN = os.path.join(TMP, "bin")
FAKE_LOG = os.path.join(TMP, "fake.log")
os.makedirs(BIN)
for name, body in FAKES.items():
    path = os.path.join(BIN, name)
    with open(path, "w") as f:
        f.write(body)
    os.chmod(path, 0o755)

# ── --help: the update commands ─────────────────────────────────────────
r = make_repo(tempfile.mkdtemp(prefix="cit-main-"), remote=True)
scr = os.path.join(r, "scripts", "ci-local.sh")
p = run(scr, ["--help"], cwd=r)
out = p.stdout
check("--help exits 0", p.returncode == 0, p.stderr[:200])
check("--help shows usage first", out.lstrip().startswith("Run locally what"), out[:120])
check("--help names the update commands", "Update commands for this checkout" in out)
check("--help on main pulls --ff-only", "git pull --ff-only origin main" in out)
check("--help on main runs --strict --release", "ci-local.sh --strict --release" in out)
check("--help on main warns not to commit", "Do not" in out and "commit on main" in norm(out))
check("--help names the branch dependence", "main" in norm(out) and "feature branch" in norm(out))
check("--help block is paste-able (no comment lines in the block)",
      not re.search(r"^    #", out, re.M))

git(["switch", "-qc", "feature/x"], r)
p = run(scr, ["--help"], cwd=r)
out = p.stdout
check("--help on a feature branch fetches", "git fetch origin" in out)
check("--help on a feature branch merges origin/main",
      "git merge --no-edit origin/main" in out, out[-400:])
check("--help merge uses --no-edit", "--no-edit" in out)
check("--help on a feature branch runs plain --strict",
      "ci-local.sh --strict" in out and "ci-local.sh --strict --release" not in out)
check("--help offers the tool updates",
      "rustup update stable" in out and "cargo-audit" in out)
check("--help offers the MSRV toolchain", "rustup toolchain install 1.88.0" in out)
check("--help state shows not pushed", "not on origin" in out)

# pushed state: fast-forward to what was pushed, and the push-first advice
git(["commit", "--allow-empty", "-qm", "wip"], r)
git(["push", "-qu", "origin", "feature/x"], r)
p = run(scr, ["--help"], cwd=r)
check("pushed branch offers fast-forward to its own branch",
      "git merge --ff-only origin/feature/x" in p.stdout, p.stdout[-300:])
check("pushed branch: push-before-evidence advice", "Push what is new before you" in p.stdout)

# hostile branch name is quoted, never bare
git(["checkout", "-q", "main"], r)
git(["branch", "-D", "feature/x"], r, check_rc=False)
git(["checkout", "-qb", "a;touch${IFS}x"], r)
git(["push", "-qu", "origin", "HEAD"], r)   # pushed: the name appears in the block
p = run(scr, ["--help"], cwd=r)
out = p.stdout
merge_lines = [l for l in out.splitlines() if "git merge --ff-only" in l and "touch" in l]
check("hostile branch name is escaped in the command block",
      len(merge_lines) == 1 and "a;touch${IFS}x" not in merge_lines[0]
      and "\\$" in merge_lines[0].replace("\$\{", "\${"), merge_lines[:1])
check("hostile branch name did not execute", not os.path.exists(os.path.join(r, "x")))
git(["checkout", "-q", "main"], r)

# detached HEAD
r2 = make_repo(tempfile.mkdtemp(prefix="cit-det-"))
scr2 = os.path.join(r2, "scripts", "ci-local.sh")
git(["checkout", "-q", "--detach"], r2)
p = run(scr2, ["--help"], cwd=r2)
check("detached HEAD: says switch to main", "git switch main" in p.stdout)

# not a checkout
outside = tempfile.mkdtemp(prefix="cit-none-")
shutil.copy(SCRIPT, os.path.join(outside, "ci-local.sh"))
p = run(os.path.join(outside, "ci-local.sh"), ["--help"], cwd=outside)
check("not a checkout: plain message, no commands",
      "is not a git checkout" in p.stdout and "git merge" not in p.stdout)

# no cargo/rustup on PATH (this sandbox's natural state): the notes appear
r4 = make_repo(tempfile.mkdtemp(prefix="cit-notools-"))
p = subprocess.run(["bash", os.path.join(r4, "scripts", "ci-local.sh"), "--help"],
                   capture_output=True, text=True, cwd=r4, env=dict(os.environ))
check("missing cargo: install note", "cargo is not on PATH" in p.stdout)
# a PATH with cargo but neither rustup nor any other toolchain tool, on any
# machine: system binaries except the toolchain names, plus the fake cargo
cargo_only = os.path.join(TMP, "cargo-only")
os.makedirs(cargo_only)
for name in ("cargo", "rustc", "rustdoc"):
    shutil.copy(os.path.join(BIN, name), cargo_only)
skip = {"cargo", "rustup", "rustc", "rustdoc"}
for d in ("/usr/bin", "/bin"):
    for name in os.listdir(d):
        if name not in skip and not os.path.exists(os.path.join(cargo_only, name)):
            try:
                os.symlink(os.path.join(d, name), os.path.join(cargo_only, name))
            except OSError:
                pass
p = subprocess.run(["bash", os.path.join(r4, "scripts", "ci-local.sh"), "--help"],
                   capture_output=True, text=True, cwd=r4,
                   env=dict(os.environ, PATH=cargo_only, FAKE_LOG=FAKE_LOG))
check("missing rustup: update note", "rustup is not on PATH" in p.stdout)

# shallow clone: the caveat appears
shallow = tempfile.mkdtemp(prefix="cit-shallow-")
shutil.rmtree(shallow)
clone = subprocess.run(["git", "clone", "-q", "-b", "main", "--depth", "1",
                        "file://" + r + ".remote.git", shallow], capture_output=True, text=True)
assert clone.returncode == 0, clone.stderr
p = run(os.path.join(shallow, "scripts", "ci-local.sh"), ["--help"], cwd=shallow)
check("shallow clone: caveat printed", "shallow clone" in p.stdout, p.stdout[-300:])

# from scripts/ with CDPATH set: the root still resolves
r3 = make_repo(tempfile.mkdtemp(prefix="cit-cd-"))
p = run(os.path.join(r3, "scripts", "ci-local.sh"), ["--help"],
        env_extra={"CDPATH": "/tmp"}, cwd=os.path.join(r3, "scripts"))
check("from scripts/ with CDPATH: still resolves",
      p.returncode == 0 and "Update commands" in p.stdout)

# uncommitted changes are counted
with open(os.path.join(r3, "f1"), "w") as f:
    f.write("x")
p = run(os.path.join(r3, "scripts", "ci-local.sh"), ["--help"], cwd=r3)
check("uncommitted changes counted", "Uncommitted changes: 1" in p.stdout)

# 80 columns (clean output without hostile names)
p = run(os.path.join(r4, "scripts", "ci-local.sh"), ["--help"], cwd=r4)
section = p.stdout.split("Update commands for this checkout", 1)[-1]
longest = max((len(l) for l in section.splitlines()), default=0)
check("update section fits 80 columns", longest <= 80, "longest %d" % longest)

shutil.rmtree(TMP, ignore_errors=True)
print("\n%d checks, %d failed" % (passed, failed))
sys.exit(1 if failed else 0)
