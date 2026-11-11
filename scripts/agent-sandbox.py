#!/usr/bin/env python3
"""Offline Rust builds inside an agent sandbox that cannot reach crates.io.

The sandbox in which a coding agent works on this repository reaches
github.com, pypi.org and registry.npmjs.org and nothing else: no rustup, no
static.rust-lang.org, no crates.io. This script gives such a sandbox a build
and test loop anyway. It is of no use on a normal machine; use rustup and
scripts/ci-local.sh there.

    python3 scripts/agent-sandbox.py setup      # Rust toolchain, from PyPI
    python3 scripts/agent-sandbox.py crates     # dependencies, from the snapshot branch
    python3 scripts/agent-sandbox.py ci [...]   # scripts/ci-local.sh --offline, isolated
    python3 scripts/agent-sandbox.py run -- cargo test --locked some_test
    python3 scripts/agent-sandbox.py status     # what is installed; checks the isolation

Where the pieces come from, and what is trusted:

  Toolchain  `arena-rust-toolchain` 1.97.0 on PyPI, an UNOFFICIAL repack of
             the official Rust 1.97.0 components by an individual publisher.
             The three wheels and the archive they contain are pinned by
             SHA-256 below, and `rustc -vV` must report the commit of the
             official 1.97.0 tag. Its binaries cannot be compared with the
             official checksums from inside the sandbox, so they are treated
             as untrusted: they only ever run isolated (see below). The
             `zstandard` module that unpacks the archive also comes from PyPI
             and also runs isolated only. rustdoc is not part of the repack.
  Crates     The branch `crates-snapshot/<hash>` written by
             scripts/crates-snapshot.py. Every archive is checked against the
             SHA-256 in the working tree's Cargo.lock before anything is
             unpacked, so nothing but the lockfile has to be trusted.

Isolation of `run` and `ci` (and of every toolchain call this script makes),
using unprivileged Linux namespaces:

  * No network: a new network namespace with loopback only. This is the
    essential part. In the sandbox this was written for, a proxy adds the
    GitHub credentials to every request, so any process that can reach
    github.com can read and push to the repository, with or without a token.
  * The whole filesystem is read-only. The exceptions are the copy of the
    working tree, the build directory, and empty scratch mounts that cover
    the home directory, the checkout, /tmp, /run, /dev/shm and /dev/pts.
    Nothing can therefore be left behind for a later, unisolated process:
    not in this script's own directory, not in a PATH or Python directory
    that happens to be writable.
  * An empty environment (no GH_TOKEN, no GITHUB_TOKEN), private PID and IPC
    namespaces, no terminal, no capabilities, and no way to gain privileges
    through setuid programs or further user namespaces.
  * The command works on a copy of the working tree. Nothing is copied
    back: the only thing that leaves the isolation is the text it prints.
    Treat that text as data.

This is namespace isolation by the kernel, not a virtual machine. Do not run
anything from the build directory outside it. Only one `setup`, `crates`,
`run` or `ci` runs at a time, and nothing isolated outlives this script.

State lives in $SW_SANDBOX_DIR (default /var/tmp/secretweaver-sandbox), which
does not survive a recycled sandbox; `setup` and `crates` are repeatable.

Exit code: that of the isolated command for `run` and `ci` (125 if the
isolation could not be set up); otherwise 0 on success and 1 on failure
(`status`: 1 if an isolation check fails).
"""

from __future__ import annotations

import argparse
import ctypes
import fcntl
import hashlib
import importlib.util
import json
import os
import shlex
import shutil
import subprocess
import sys
import tarfile
import zipfile

SANDBOX = os.path.realpath(os.environ.get("SW_SANDBOX_DIR", "/var/tmp/secretweaver-sandbox"))
ROOT = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))

# ── The pinned toolchain ──────────────────────────────────────────────────
RUST_VERSION = "1.97.0"
# Commit of the tag 1.97.0 in rust-lang/rust; `rustc -vV` must report it.
RUST_COMMIT = "2d8144b7880597b6e6d3dfd63a9a9efae3f533d3"
# (URL, SHA-256 of the wheel, member holding the archive part)
WHEELS = [
    (
        "https://files.pythonhosted.org/packages/58/6e/c55b35eb689d486e1eb2fc98615d58da78647e6c48a252d2d4c38f5b0ef3/"
        "arena_rust_toolchain_data1-1.97.0-py3-none-any.whl",
        "d449884dec227a6e11a05f234b077173ec8577e6e721526ed8f0c938aeec9459",
        "arena_rust_toolchain_data1/part_1",
    ),
    (
        "https://files.pythonhosted.org/packages/46/d1/0d00d455a721151d5e891427bb2f815135a0ba402d93aa5db69ca6bb6ab5/"
        "arena_rust_toolchain_data2-1.97.0-py3-none-any.whl",
        "8d141cae480e2ced3a37b679a7f45f39db93f8c770459aef875a397bfadfb4b7",
        "arena_rust_toolchain_data2/part_2",
    ),
    (
        "https://files.pythonhosted.org/packages/1c/34/6bfa67332bcc7d0065e02c94e823234445e06861ef257d2a998556674aa7/"
        "arena_rust_toolchain_data3-1.97.0-py3-none-any.whl",
        "3a072ae64760773ea6b71dc8cc25c824bdc2d663b26e8dda5814bdaeb39147d7",
        "arena_rust_toolchain_data3/part_3",
    ),
]
# SHA-256 of the three parts concatenated (a .tar.zst).
ARCHIVE_SHA256 = "a49d5ff67dc2a2f0301443e78faa0c09fa1a5d0bf5b6617002ebe21d14721383"
# Unpacks the archive. Python has no zstd support of its own before 3.14.
ZSTANDARD = "zstandard==0.25.0"

# Runs inside the isolation: python3 -c EXTRACTOR <archive> <target directory>
EXTRACTOR = """
import sys, tarfile, zstandard
archive, target = sys.argv[1:3]
# Python 3.12+ wants an explicit extraction filter; older ones do not know it.
options = {"filter": "data"} if hasattr(tarfile, "data_filter") else {}
with open(archive, "rb") as source, zstandard.ZstdDecompressor().stream_reader(source) as stream:
    with tarfile.open(fileobj=stream, mode="r|") as tar:
        for member in tar:
            parts = member.name.split("/")
            if parts[-1].startswith("._"):
                continue  # macOS metadata files of the packer, not part of Rust
            regular = member.isfile() or member.isdir()
            if member.name.startswith("/") or ".." in parts or not regular or member.mode & 0o6000:
                sys.exit("unexpected entry in the toolchain archive: " + member.name)
            tar.extract(member, target, **options)
"""

# Runs first inside the new mount namespace: python3 -c READ_ONLY. One call
# makes every mount read-only, including those that no path leads to.
READ_ONLY = """
import ctypes, os, sys

class MountAttr(ctypes.Structure):
    _fields_ = [(name, ctypes.c_uint64) for name in ("attr_set", "attr_clr", "propagation", "userns_fd")]

MOUNT_SETATTR, AT_FDCWD, AT_RECURSIVE, MOUNT_ATTR_RDONLY = 442, -100, 0x8000, 0x1
attr = MountAttr(attr_set=MOUNT_ATTR_RDONLY)
libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
call = (ctypes.c_long(MOUNT_SETATTR), ctypes.c_long(AT_FDCWD), ctypes.c_char_p(b"/"), ctypes.c_long(AT_RECURSIVE))
if libc.syscall(*call, ctypes.byref(attr), ctypes.c_size_t(ctypes.sizeof(attr))) != 0:
    reason = os.strerror(ctypes.get_errno())
    sys.exit("agent-sandbox: mount_setattr failed (" + reason + "); it needs Linux 5.12 or later")
"""


class Fatal(Exception):
    """An error that ends the run with a message and exit code 1."""


def path(*parts: str) -> str:
    return os.path.join(SANDBOX, *parts)


def sha256_file(name: str) -> str:
    digest = hashlib.sha256()
    with open(name, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def snapshot_module():
    """scripts/crates-snapshot.py: the lockfile parser and the branch naming."""
    # No bytecode cache: it would be written to scripts/__pycache__/ in the checkout,
    # and `ci` would then report the commit as having an uncommitted change.
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("crates_snapshot", os.path.join(ROOT, "scripts", "crates-snapshot.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def git(*args: str, binary: bool = False, where: str = ROOT):
    result = subprocess.run(["git", "-C", where, *args], capture_output=True, check=False)
    if result.returncode != 0:
        raise Fatal(f"git {' '.join(args[:3])} failed: {result.stderr.decode(errors='replace').strip()}")
    return result.stdout if binary else result.stdout.decode().strip()


def inside(directory: str, parent: str) -> bool:
    return directory == parent or directory.startswith(parent.rstrip(os.sep) + os.sep)


_lock = None


def exclusive() -> None:
    """One `setup`, `crates`, `run` or `ci` at a time: they share the copy and the build directory."""
    global _lock
    if _lock is not None:
        return
    scratch_directories()  # fails before anything is created if the sandbox directory is badly placed
    os.makedirs(SANDBOX, exist_ok=True)
    handle = open(path(".lock"), "a+", encoding="utf-8")
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        handle.seek(0)
        holder = handle.read().strip() or "unknown"
        handle.close()
        raise Fatal(f"another agent-sandbox command is still running ({holder}); wait for it or end it") from None
    handle.truncate(0)
    handle.write(f"pid {os.getpid()}: {' '.join(sys.argv[1:5])}\n")
    handle.flush()
    _lock = handle  # stays open, and with it the lock, until this process ends


def end_with_parent() -> None:
    """In the child, before exec: die when the process that started it dies."""
    PR_SET_PDEATHSIG, SIGKILL = 1, 9
    ctypes.CDLL(None).prctl(PR_SET_PDEATHSIG, SIGKILL)


# ── Isolation ─────────────────────────────────────────────────────────────


def scratch_directories() -> list:
    """Directories that are covered by empty mounts inside the isolation."""
    scratch = {"/tmp", "/run", "/dev/shm", "/dev/pts"}
    home = os.path.realpath(os.path.expanduser("~"))
    if home not in ("/", "") and os.path.isdir(home):
        scratch.add(home)
    if not any(inside(ROOT, directory) for directory in scratch):
        scratch.add(ROOT)
    for directory in scratch:
        if inside(SANDBOX, directory):
            raise Fatal(f"SW_SANDBOX_DIR ({SANDBOX}) lies inside {directory}, which the isolation hides; choose another place")
    return sorted(directory for directory in scratch if os.path.isdir(directory))


def isolated(command: list, cwd: str, extra_env: dict | None = None, writable: tuple = (), capture: bool = False):
    """Run command without network or credentials, on a read-only system.

    `writable` lists the directories below the sandbox directory that the
    command may change. Returns the exit code (125: the isolation could not
    be set up), or (exit code, output) with capture=True.
    """
    for tool in ("unshare", "mount", "ip", "setpriv"):
        if not shutil.which(tool):
            raise Fatal(f"`{tool}` is not available; the isolation cannot be set up")
    env = {
        "PATH": f"{path('toolchain', 'prefix', 'bin')}:/usr/bin:/bin",
        "HOME": "/tmp/home",
        "CARGO_HOME": "/tmp/home/.cargo",
        "CARGO_TARGET_DIR": path("target"),
        "TMPDIR": "/tmp",
        "LANG": "C.UTF-8",
        "TERM": "dumb",
    }
    env.update(extra_env or {})
    scratch = scratch_directories()
    for directory in writable:
        if not inside(directory, SANDBOX) or directory == SANDBOX:
            raise Fatal(f"{directory} is not below the sandbox directory")
        os.makedirs(directory, exist_ok=True)
    setup = [
        "set -euo pipefail",
        "trap 'echo \"agent-sandbox: the isolation could not be set up\" >&2; exit 125' ERR",
        # 1. Everything read-only; /proc is the private one of the new PID
        #    namespace and is needed for step 4.
        " ".join(shlex.quote(part) for part in (os.path.realpath(sys.executable), "-c", READ_ONLY)),
        "mount -n -o remount,rw,bind /proc",
    ]
    # 2. What may be written: bind mounts of their own.
    for directory in map(shlex.quote, writable):
        setup += [f"mount -n --bind {directory} {directory}", f"mount -n -o remount,rw,bind {directory}"]
    # 3. Empty scratch space over everything that must not be seen.
    setup += [f"mount -n -t tmpfs -o mode=1777,nosuid,nodev tmpfs {shlex.quote(directory)}" for directory in scratch]
    setup += ["mkdir -p /tmp/home", "ip link set lo up", f"cd {shlex.quote(cwd)}"]
    # 4. Give up the rights that made the mounts: a nested user namespace
    #    with the caller's own uid cannot undo any of them. It is the one
    #    further user namespace that may be created, so the command cannot
    #    make itself root of yet another one. The shell stays as process 1
    #    of the PID namespace, so that the command itself is an ordinary
    #    process (process 1 ignores signals it does not handle).
    setup.append("echo 1 > /proc/sys/user/max_user_namespaces")
    inner = ["unshare", "--user", f"--map-user={os.getuid()}", f"--map-group={os.getgid()}", "--"]
    inner += ["setpriv", "--no-new-privs", "env", "-i", *[f"{key}={value}" for key, value in env.items()]]
    inner += ["/bin/bash", "-c", '"$@"; exit $?', "bash", *command]
    setup.append("exec " + " ".join(shlex.quote(part) for part in inner))
    outer = ["env", "-i", "PATH=/usr/sbin:/usr/bin:/sbin:/bin", "unshare", "--user", "--map-root-user"]
    outer += ["--net", "--pid", "--ipc", "--fork", "--kill-child", "--mount-proc", "--mount", "--", "/bin/bash", "-c", "\n".join(setup)]
    result = subprocess.run(
        outer,
        check=False,
        stdin=subprocess.DEVNULL,
        start_new_session=True,  # no controlling terminal
        preexec_fn=end_with_parent,  # with --kill-child: nothing isolated outlives this script
        stdout=subprocess.PIPE if capture else None,
        stderr=subprocess.STDOUT if capture else None,
    )
    if capture:
        return result.returncode, result.stdout.decode(errors="replace")
    return result.returncode


def isolated_output(command: list, extra_env: dict | None = None, writable: tuple = ()) -> str:
    """Like isolated(), returning what the command printed; failure is fatal."""
    code, text = isolated(command, SANDBOX, extra_env, writable, capture=True)
    if code != 0:
        raise Fatal(f"{' '.join(command[:2])} failed inside the isolation (exit {code}):\n{text.strip()}")
    return text


def remove_tree(directory: str) -> None:
    """Delete a directory that isolated code could write to. Follows no links."""
    if os.path.islink(directory):
        os.unlink(directory)
    if not os.path.lexists(directory):
        return
    os.chmod(directory, 0o700)
    for current, directories, _files in os.walk(directory):  # top-down: a directory is fixed before it is entered
        for name in directories:
            full = os.path.join(current, name)
            if not os.path.islink(full):
                os.chmod(full, 0o700)
    shutil.rmtree(directory)


# ── setup: the toolchain ──────────────────────────────────────────────────


def command_setup(_args) -> int:
    if os.path.isfile(path("toolchain", "prefix", "bin", "rustc")) and os.path.isfile(path("toolchain", ".verified")):
        print(f"Toolchain already installed in {path('toolchain')}.")
        return 0
    exclusive()
    interpreter = os.path.realpath(sys.executable)
    if any(inside(interpreter, directory) for directory in scratch_directories()):
        raise Fatal(f"{interpreter} is not visible inside the isolation; run this script with the system's python3")
    downloads, pydeps, target = path("downloads"), path("pydeps"), path("toolchain")
    os.makedirs(downloads, exist_ok=True)
    archive = os.path.join(downloads, "toolchain.tar.zst")
    with open(archive, "wb") as combined:
        for url, expected, member in WHEELS:
            wheel = os.path.join(downloads, url.rsplit("/", 1)[1])
            if not (os.path.isfile(wheel) and sha256_file(wheel) == expected):
                print(f"Downloading {os.path.basename(wheel)} ...", flush=True)
                subprocess.run(["curl", "--fail", "--silent", "--show-error", "--location", "--output", wheel, url], check=True)
            if sha256_file(wheel) != expected:
                raise Fatal(f"{os.path.basename(wheel)} does not have the pinned SHA-256; refusing to use it")
            with zipfile.ZipFile(wheel) as bundle, bundle.open(member) as part:
                shutil.copyfileobj(part, combined, 1 << 20)
    if sha256_file(archive) != ARCHIVE_SHA256:
        raise Fatal("the combined toolchain archive does not have the pinned SHA-256; refusing to use it")

    # pip only unpacks the wheel here; the module is loaded inside the isolation.
    print(f"Fetching {ZSTANDARD} from PyPI ...", flush=True)
    shutil.rmtree(pydeps, ignore_errors=True)
    pip = [interpreter, "-m", "pip", "install", "--quiet", "--disable-pip-version-check", "--no-deps", "--only-binary=:all:"]
    subprocess.run([*pip, "--target", pydeps, ZSTANDARD], check=True)

    print("Extracting the toolchain ...", flush=True)
    shutil.rmtree(target, ignore_errors=True)
    python_env = {"PYTHONPATH": pydeps, "PYTHONDONTWRITEBYTECODE": "1"}
    isolated_output([interpreter, "-c", EXTRACTOR, archive, target], python_env, writable=(target,))
    report = isolated_output(["rustc", "-vV"])
    if f"release: {RUST_VERSION}\n" not in report or f"commit-hash: {RUST_COMMIT}\n" not in report:
        raise Fatal(f"the installed rustc does not report {RUST_VERSION} at {RUST_COMMIT}:\n{report}")
    cargo = isolated_output(["cargo", "--version"]).strip()
    with open(os.path.join(target, ".verified"), "w", encoding="utf-8") as stamp:
        stamp.write(report)
    for directory in (downloads, pydeps):
        shutil.rmtree(directory)
    print(report.splitlines()[0])
    print(cargo)
    print(f"Toolchain installed in {target}. It is an unofficial repack: use it through `run` and `ci` only.")
    return 0


# ── crates: the dependencies ──────────────────────────────────────────────


def unpack_crate(archive: str, name: str, version: str, checksum: str, vendor: str) -> None:
    top = f"{name}-{version}"
    files = {}
    with tarfile.open(archive, mode="r:gz") as tar:
        for member in tar:
            parts = member.name.split("/")
            if parts[0] != top or ".." in parts or member.name.startswith("/"):
                raise Fatal(f"{os.path.basename(archive)}: unexpected entry {member.name}")
            if member.isdir():
                continue
            if not member.isfile():
                raise Fatal(f"{os.path.basename(archive)}: {member.name} is not a regular file")
            relative = "/".join(parts[1:])
            target = os.path.join(vendor, top, *parts[1:])
            os.makedirs(os.path.dirname(target), exist_ok=True)
            digest = hashlib.sha256()
            with tar.extractfile(member) as source, open(target, "wb") as out:
                for chunk in iter(lambda: source.read(1 << 20), b""):
                    digest.update(chunk)
                    out.write(chunk)
            os.chmod(target, 0o755 if member.mode & 0o100 else 0o644)
            files[relative] = digest.hexdigest()
    # The format `cargo vendor` writes: cargo compares `package` with the
    # lockfile and `files` with the directory before it builds.
    with open(os.path.join(vendor, top, ".cargo-checksum.json"), "w", encoding="utf-8") as handle:
        json.dump({"files": files, "package": checksum}, handle)


def command_crates(args) -> int:
    snapshot = snapshot_module()
    with open(os.path.join(ROOT, "Cargo.lock"), encoding="utf-8") as handle:
        lock_text = handle.read()
    lock_hash = hashlib.sha256(lock_text.encode("utf-8")).hexdigest()
    packages = snapshot.parse_lock(lock_text)
    branch = snapshot.BRANCH_PREFIX + lock_hash[:12]
    stamp = path("vendor", ".lock-sha256")
    if os.path.isfile(stamp) and open(stamp, encoding="utf-8").read().strip() == lock_hash:
        print(f"Crates for this Cargo.lock are already unpacked in {path('vendor')}.")
        return 0
    exclusive()

    # The archives go into a repository of their own, so that the working
    # clone does not grow by the size of the snapshot.
    known = subprocess.run(["git", "-C", ROOT, "remote", "get-url", args.remote], capture_output=True, text=True, check=False)
    url = known.stdout.strip() if known.returncode == 0 else args.remote
    store, crates, vendor = path("snapshot.git"), path("crates"), path("vendor")
    for directory in (store, crates):
        shutil.rmtree(directory, ignore_errors=True)
    os.makedirs(crates)
    try:
        subprocess.run(["git", "init", "--quiet", "--bare", store], check=True)
        print(f"Fetching {branch} from {url} ...", flush=True)
        fetch = subprocess.run(
            ["git", "-C", store, "fetch", "--quiet", "--no-tags", "--depth=1", url, f"refs/heads/{branch}"],
            capture_output=True,
            text=True,
            check=False,
        )
        if fetch.returncode != 0:
            raise Fatal(
                f"the snapshot branch {branch} could not be fetched:\n  {fetch.stderr.strip()}\n"
                "It is created on a machine with internet access by: python3 scripts/crates-snapshot.py\n"
                "(a new Cargo.lock needs a new snapshot)."
            )
        commit = git("rev-parse", "FETCH_HEAD", where=store)
        # Verify every archive before the first one is unpacked.
        for name, version, checksum in packages:
            file_name = snapshot.file_name(name, version)
            archive = os.path.join(crates, file_name)
            with open(archive, "wb") as out:
                out.write(git("cat-file", "blob", f"{commit}:{file_name}", binary=True, where=store))
            actual = sha256_file(archive)
            if actual != checksum:
                raise Fatal(f"{file_name} in the snapshot has SHA-256 {actual}; Cargo.lock says {checksum}. Nothing was unpacked.")
        # Only now do the crates of an earlier lockfile go away.
        shutil.rmtree(vendor, ignore_errors=True)
        os.makedirs(vendor)
        try:
            for name, version, checksum in packages:
                unpack_crate(os.path.join(crates, snapshot.file_name(name, version)), name, version, checksum, vendor)
        except BaseException:
            shutil.rmtree(vendor, ignore_errors=True)  # never leave a partly unpacked set behind
            raise
    finally:
        for directory in (store, crates):
            shutil.rmtree(directory, ignore_errors=True)

    # Cargo reads .cargo/config.toml from the parent directories of the
    # directory it runs in; the copy of the working tree is <sandbox>/src.
    os.makedirs(path(".cargo"), exist_ok=True)
    with open(path(".cargo", "config.toml"), "w", encoding="utf-8") as config:
        config.write(
            "# Written by scripts/agent-sandbox.py: build from the verified crates snapshot.\n"
            '[source.crates-io]\nreplace-with = "snapshot"\n\n'
            f"[source.snapshot]\ndirectory = {json.dumps(vendor)}\n\n"
            "[net]\noffline = true\n"
        )
    with open(stamp, "w", encoding="utf-8") as handle:
        handle.write(lock_hash + "\n")
    print(f"{len(packages)} crates verified against Cargo.lock and unpacked into {vendor} (snapshot commit {commit[:12]}).")
    return 0


# ── run / ci ──────────────────────────────────────────────────────────────


def sync_sources() -> str:
    """Copy the working tree (tracked and untracked, not ignored) to the sandbox."""
    target = path("src")
    remove_tree(target)  # isolated code wrote here: start from nothing
    os.makedirs(target)
    listed = git("ls-files", "-z", "--cached", "--others", "--exclude-standard", binary=True).decode().split("\0")
    count, directories = 0, set()
    for relative in filter(None, listed):
        source = os.path.join(ROOT, relative)
        if not os.path.lexists(source):
            continue  # deleted in the working tree
        destination = os.path.join(target, relative)
        os.makedirs(os.path.dirname(destination), exist_ok=True)
        shutil.copy2(source, destination, follow_symlinks=False)  # keeps mtimes: unchanged files are not rebuilt
        count += 1
        parent = os.path.dirname(relative)
        while parent:
            directories.add(parent)
            parent = os.path.dirname(parent)
    # The same for the directories, deepest first: cargo looks at them for
    # a build script's `rerun-if-changed=<directory>`.
    for relative in sorted(directories, key=len, reverse=True):
        shutil.copystat(os.path.join(ROOT, relative), os.path.join(target, relative))
    print(f"[agent-sandbox] {count} files copied to {target}", flush=True)
    return target


def lock_state() -> tuple:
    """(SHA-256 of the working tree's Cargo.lock, SHA-256 the crates were unpacked for or None)."""
    with open(os.path.join(ROOT, "Cargo.lock"), "rb") as handle:
        current = hashlib.sha256(handle.read()).hexdigest()
    stamp = path("vendor", ".lock-sha256")
    if not os.path.isfile(stamp):
        return current, None
    with open(stamp, encoding="utf-8") as handle:
        return current, handle.read().strip()


def prepare() -> str:
    """Checks before `run` and `ci`; returns the directory of the copy."""
    if not os.path.isfile(path("toolchain", ".verified")):
        raise Fatal("no toolchain yet: run `python3 scripts/agent-sandbox.py setup`")
    exclusive()
    current, unpacked = lock_state()
    if unpacked is None:
        print("[agent-sandbox] no crates yet (`crates`): only steps without dependencies, such as fmt, can work", flush=True)
    elif unpacked != current:
        print("[agent-sandbox] Cargo.lock changed since the crates were unpacked: run `crates` again", flush=True)
    return sync_sources()


def command_run(command: list) -> int:
    if not command:
        raise Fatal("nothing to run: python3 scripts/agent-sandbox.py run -- <command> [args...]")
    source = prepare()
    return isolated(command, source, writable=(source, path("target")))


def command_ci(options: list) -> int:
    source = prepare()
    # The copy has no .git, so tell ci-local.sh what it is looking at.
    changes = len(git("status", "--porcelain").splitlines())
    note = f"agent sandbox, isolated copy of the working tree, unofficial Rust {RUST_VERSION} repack (scripts/agent-sandbox.py)"
    current, unpacked = lock_state()
    if unpacked != current:
        note += "; the crates for this Cargo.lock are NOT unpacked, so every step that needs a dependency fails"
    context = {
        "CI_LOCAL_COMMIT": f"{git('rev-parse', 'HEAD')} ({'clean' if not changes else f'{changes} uncommitted change(s)'})",
        "CI_LOCAL_NOTE": note,
    }
    return isolated(["scripts/ci-local.sh", "--offline", *options], source, context, writable=(source, path("target")))


# ── status ────────────────────────────────────────────────────────────────

# Runs inside the isolation with nothing writable. $1: the sandbox directory;
# the rest: directories that must be empty. One line per finding; a line that
# starts with FAIL is a hole.
PROBE = r"""
sandbox=$1; shift
processes=(/proc/[0-9]*)
echo "uid $(id -u), $(env | wc -l) environment variables, visible processes: ${#processes[@]}"
if env | cut -d= -f1 | grep -q -i -E 'token|secret|password|credential'; then echo "FAIL: credentials in the environment"; fi
if [ "$(ip -o link | wc -l)" != 1 ]; then echo "FAIL: more network interfaces than loopback"; fi
if (exec 3<>/dev/tcp/140.82.112.3/443) 2>/dev/null; then echo "FAIL: github.com is reachable"; else echo "network: loopback only"; fi
for directory in "$@"; do
  if [ -n "$(ls -A "$directory" 2>&1)" ]; then echo "FAIL: $directory is not empty"; fi
done
echo "hidden: $*"
for directory in "$sandbox" "$sandbox/toolchain" /var/tmp /usr/local/bin /etc; do
  [ -d "$directory" ] || continue
  if (: > "$directory/.agent-sandbox-probe") 2>/dev/null; then rm -f "$directory/.agent-sandbox-probe"; echo "FAIL: $directory is writable"; fi
done
echo "writable mounts: $(awk '$6 !~ /(^|,)ro(,|$)/ && $5 !~ /^\/proc(\/|$)/ {print $5}' /proc/self/mountinfo | sort -u | tr '\n' ' ')"
if [ "$(awk '/^NoNewPrivs:/ {print $2}' /proc/self/status)" != 1 ]; then echo "FAIL: privileges can still be gained"; fi
if [ "$(awk '/^CapEff:/ {print $2}' /proc/self/status)" != 0000000000000000 ]; then echo "FAIL: the process holds capabilities"; fi
if unshare --user true 2>/dev/null; then echo "FAIL: a user namespace can be created"; fi
if tty >/dev/null 2>&1 || (: < /dev/tty) 2>/dev/null; then echo "FAIL: a terminal is attached"; else echo "no terminal"; fi
"""


def command_status(_args) -> int:
    print(f"sandbox directory: {SANDBOX}")
    if not os.path.isfile(path("toolchain", ".verified")):
        print("toolchain: not installed (run `setup`)")
    else:
        with open(path("toolchain", ".verified"), encoding="utf-8") as handle:
            print("toolchain: " + handle.readline().strip())
    current, unpacked = lock_state()
    if unpacked is None:
        print(f"crates: none (run `crates`; needs the branch crates-snapshot/{current[:12]})")
    elif unpacked == current:
        print(f"crates: unpacked for the current Cargo.lock ({current[:12]})")
    else:
        print(f"crates: unpacked for another Cargo.lock; run `crates` again (needs crates-snapshot/{current[:12]})")
    scratch = scratch_directories()
    os.makedirs(SANDBOX, exist_ok=True)
    hidden = [directory for directory in scratch if directory != "/tmp"]  # /tmp holds the isolated HOME
    report = isolated_output(["/bin/bash", "-c", PROBE, "probe", SANDBOX, *hidden]).strip().splitlines()
    writable = next((line.split(":", 1)[1].split() for line in report if line.startswith("writable mounts:")), None)
    if writable is None or sorted(writable) != scratch:
        report.append(f"FAIL: the writable mounts are not exactly the scratch mounts ({' '.join(scratch)})")
    for line in report:
        print("isolation: " + line)
    return 1 if any(line.startswith("FAIL") for line in report) else 0


def main(argv: list | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    parser = argparse.ArgumentParser(description="Offline Rust builds inside an agent sandbox (see the file header).")
    commands = parser.add_subparsers(dest="name", required=True, metavar="{setup,crates,run,ci,status}")
    commands.add_parser("setup", help="install the pinned Rust toolchain from PyPI").set_defaults(run=command_setup)
    crates = commands.add_parser("crates", help="fetch, verify and unpack the crates snapshot for Cargo.lock")
    crates.add_argument("--remote", default="origin", help="remote that holds the snapshot branch (default: origin)")
    crates.set_defaults(run=command_crates)
    commands.add_parser(
        "run",
        usage="%(prog)s -- COMMAND [ARGS...]",
        help="run -- COMMAND [ARGS...]: run a command in isolation on a copy of the working tree",
        description="Run COMMAND in isolation, in a fresh copy of the working tree. Its standard input is empty; its exit code is returned.",
    )
    commands.add_parser("ci", help="ci [OPTIONS]: scripts/ci-local.sh --offline in isolation; options are passed on")
    commands.add_parser("status", help="show what is installed and check the isolation").set_defaults(run=command_status)
    try:
        # `run` and `ci` hand everything after their name to the command,
        # options included, so argparse must not look at it.
        if argv[:1] == ["run"] and argv[1:] not in (["-h"], ["--help"]):
            return command_run(argv[2:] if argv[1:2] == ["--"] else argv[1:])
        if argv[:1] == ["ci"]:
            return command_ci(argv[1:])
        args = parser.parse_args(argv)
        return args.run(args)
    except Fatal as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    except subprocess.CalledProcessError as error:
        print(f"error: {' '.join(map(str, error.cmd[:3]))} ... exited with {error.returncode}", file=sys.stderr)
        return 1
    except OSError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
