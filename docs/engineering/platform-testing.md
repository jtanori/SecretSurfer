# Platform testing guide — local-first workflows

Use this guide for **synthetic, non-production testing** of the current branch.
It is a baseline and a final-candidate checklist, not evidence that any command
has passed on a given machine. See [development](development.md),
[testing](testing.md), the [workflow matrix](../../plans/workflow-execution-matrix-0.2.md)
and the [execution plan](../../plans/finish-local-first-0.2.md). This guide does
not authorize provider writes, releases, or changes to existing release gates.

## What counts as evidence?

| Environment | Useful for | Not a substitute for |
| --- | --- | --- |
| Native Linux host | Linux runtime, filesystem, TTY, C toolchain and integration tests on its actual filesystem | Windows/macOS or release artifact matrix |
| Linux container | Repeatable Linux userspace/build baseline, including on a Linux VM | Native Windows/macOS; host filesystem semantics may differ; emulated architecture is not native runtime evidence |
| Native Windows 10+ on NTFS | Windows/MSVC runtime, NTFS and terminal behavior | Linux/macOS; final writer tests after implementation |
| Windows VM with Windows guest and virtual NTFS disk | Early Windows OS/MSVC and NTFS regression evidence; record hypervisor, host, guest and storage | Automatically claiming physical/native Windows hardware evidence or other platforms; confirm acceptability for the final gate separately |
| Native Intel macOS | Intel macOS runtime and filesystem behavior | Apple Silicon native runtime; Linux/Windows |
| Native Apple Silicon macOS | Apple Silicon runtime and filesystem behavior | Intel native runtime or other OSes; Rosetta/x86 runs are not arm64 evidence |
| macOS VM on permitted Apple hardware | Additional guest-OS coverage, if licensed and supported | Automatically claiming physical native hardware evidence; confirm final gate acceptability separately |
| WSL2 | Linux runtime on a Linux kernel; useful early testing | Native Windows/NTFS behavior; `/mnt/c` differs from WSL's Linux filesystem |
| Cross-compilation or QEMU emulation | Build/portability smoke and preliminary emulated runtime | Native target runtime or filesystem evidence |

Run macOS guests only on Apple hardware and in configurations permitted by the
applicable macOS license and virtualization product. Do not assume Docker
Desktop containers on Windows or macOS exercise those host operating systems:
Linux containers run in a Linux environment. Record the real architecture,
not just the target triple. ARM Linux release artifacts are a separate build
matrix requirement; an emulated smoke run does not prove native ARM runtime.

## Safety and evidence setup — all platforms

1. Use a clean disposable checkout of the **exact candidate commit**, a
   synthetic test directory, and a user account with no production cloud
   credentials. Do not point tests at real `.env` files or provider projects.
   Test mocks may use loopback; registry access is needed to fetch tools and
   crates unless a verified cache is prepared. Do not run live-provider scripts.
2. Record `git rev-parse HEAD`, `git status --short`, OS version/build, physical
   CPU architecture, guest/hypervisor or container image ID/digest, filesystem
   and mount type, Rust/Cargo versions, active target, C compiler, commands,
   exit codes and outcomes. A dirty tree is preliminary only; record the diff
   identity and rerun acceptance on a clean final candidate. Never upload
   credentials, real secret values, source files containing them, environment
   dumps or unsanitized logs. Inspect logs before sharing.
3. Run the automated baseline below, then terminal and filesystem scenarios.
   Mark every unsupported, skipped, failed or unimplemented case **not passed**;
   do not substitute a different test. Record failures and retain sanitized
   reproduction steps. This is not an authorization to waive a gate.
4. `cargo test` includes doctests. The repo pins Rust 1.97.0 in
   `rust-toolchain.toml`; MSRV is 1.89.0. An explicit `+1.89.0` is needed to
   override the pin for MSRV. `cargo test` exercises local mocks and writes
   temporary synthetic files. Some supply-chain tests invoke `bash`; install
   Git Bash on Windows and put its directory on PATH. Missing tools or failing
   shell scripts are failures/blocked evidence, not silently skipped successes.

## Linux — native host or Linux guest

Install Git, rustup, the C build chain, `make`, and `pkg-config` as described in
[development](development.md#platform-setup). In the disposable checkout:

```bash
git rev-parse HEAD
git status --short
uname -a
rustup show active-toolchain
rustc -Vv
cargo --version
rustup toolchain install 1.97.0 --component rustfmt --component clippy
rustup toolchain install 1.89.0 --profile minimal
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked
cargo test --locked
RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps
cargo +1.89.0 check --locked
```

Run each command separately and record its exit status (`$?` immediately
following it); continue only after resolving failures. For a local CI summary,
`scripts/ci-local.sh --strict` also requires the pinned cargo-audit and is not a
replacement for hosted CI, fuzz or platform/release gates. Run the
[common scenarios](#workflow-scenarios--every-platform) on a disposable
filesystem. Capture mount type and relevant access restrictions. On Linux also
exercise symlink/hard-link refusal, same-file aliases, permissions, stale-file
and component-swap cases using **synthetic files only**. The existing
`write_atomic_is_component_swap_resistant` test has failed intermittently in
the sandbox; record and investigate every failure, not just a retry.

### Optional Docker baseline

Use a **fresh disposable checkout with no local secrets**. A bind mount exposes
all files under it and allows the container to modify them; Cargo writes build
outputs. This example downloads a Rust image and dependencies and assumes a
working Docker daemon. It is a Linux-container baseline, not a platform gate:

```bash
docker pull rust:1.97.0-bookworm
docker image inspect rust:1.97.0-bookworm --format '{{.Id}} {{json .RepoDigests}}'
docker run --rm -it --mount "type=bind,src=$PWD,dst=/work" -w /work rust:1.97.0-bookworm bash
```

Inside the container, install any missing C/build dependencies per the Linux
setup above and run the Linux commands and scenarios. The image tag is mutable;
record the resolved digest and platform (`docker image inspect` and `uname -m`)
for reproducibility. The container's Git checkout owner may differ: fix the
ownership or use a disposable, explicitly trusted checkout if Git rejects it;
do not globally mark arbitrary paths safe. Exit and inspect the checkout for
changes. This recipe has not been validated in the agent sandbox (no Docker).

## Windows 10+ — MSVC and NTFS

Use a physical machine or an appropriately licensed Windows VM with its own
virtual **NTFS** disk. For an early VM baseline, create a Windows 10 or newer
x86-64 guest with Hyper-V, VirtualBox or another supported hypervisor and a
licensed installation image. Install Windows to the virtual disk, create a
non-production user, install updates and the tools below, and clone the branch
**inside the guest** on NTFS. Shared folders can have different link, locking
and permission semantics: do not count them as NTFS evidence. Record hypervisor,
VM configuration, Windows build and virtual disk details. A clean snapshot is
useful for repeatability, but is not native physical-hardware evidence.

Install Git for Windows (including Git Bash on PATH),
Visual Studio Build Tools with **Desktop development with C++**, and rustup
with the x86-64 MSVC toolchain. Check the actual libsodium build prerequisites
reported by Cargo/`libsodium-sys`; record missing tools rather than skipping a
failed build. Use PowerShell in the disposable checkout:

```powershell
git rev-parse HEAD
git status --short
Get-ComputerInfo | Select-Object WindowsProductName, WindowsVersion, OsBuildNumber, OsArchitecture
Get-Volume | Select-Object DriveLetter, FileSystem
rustup show active-toolchain
rustc -Vv
cargo --version
where.exe bash
rustup toolchain install 1.97.0-x86_64-pc-windows-msvc --component rustfmt --component clippy
rustup toolchain install 1.89.0-x86_64-pc-windows-msvc --profile minimal
```

Check each setup command's exit status; then use this helper so a failing Cargo
command stops the sequence instead of being hidden by PowerShell's native-command
behavior:

```powershell
function Run-Cargo { & cargo @args; if ($LASTEXITCODE -ne 0) { throw "cargo failed: $LASTEXITCODE" } }
Run-Cargo fmt --all -- --check
Run-Cargo clippy --locked --all-targets -- -D warnings
Run-Cargo build --locked
Run-Cargo test --locked
$oldRustdocFlags = $env:RUSTDOCFLAGS
$env:RUSTDOCFLAGS = '-D warnings'
try { Run-Cargo doc --locked --no-deps } finally { $env:RUSTDOCFLAGS = $oldRustdocFlags }
Run-Cargo +1.89.0 check --locked
```

Record results, including which tests are compiled out via `cfg`. Run common
scenarios in PowerShell and an interactive terminal; check non-TTY/stdin,
CRLF, spaces/Unicode in paths, existing output, permissions and reported
unknowns. On a dedicated synthetic directory, test NTFS hard links, symlinks
and junctions where privileges allow, directory replacement, file sharing/
locked handles and permissions. If creating a link requires privileges that
are unavailable, record **blocked**, not pass. Current non-Unix example and
import changes to existing files are preview-only; confirm no bytes change.
The future writer requires its own post-implementation race, stale-file,
replacement and durability tests; this baseline cannot certify it.

For a concrete hard-link baseline after `Run-Cargo build --locked`, the
following creates **only synthetic files in a new temporary directory**. Stop
if hard-link creation fails; record that case as blocked. Record the two exit
codes and verify both final hashes equal the original hash. The write is
expected to fail with a preview-only diagnostic on Windows. Run this snippet
in a dedicated PowerShell session with PowerShell 7's
`$PSNativeCommandUseErrorActionPreference` unset or false, so the expected
nonzero native exit can be inspected rather than converted into an exception:

```powershell
$sw = (Resolve-Path .\target\debug\secretweaver.exe).Path
$dir = Join-Path $env:TEMP ("sw-platform-" + [guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $dir | Out-Null
Push-Location $dir
try {
    $utf8 = [System.Text.UTF8Encoding]::new($false)
    [System.IO.File]::WriteAllText((Join-Path $dir 'victim.env'), "KEY=old`n", $utf8)
    [System.IO.File]::WriteAllText((Join-Path $dir 'input.env'), "KEY=new`n", $utf8)
    New-Item -ItemType HardLink -Path 'alias.env' -Target (Join-Path $dir 'victim.env') -ErrorAction Stop | Out-Null
    $before = (Get-FileHash victim.env -Algorithm SHA256).Hash
    & $sw import-env --from input.env --output alias.env --conflict overwrite
    $previewExit = $LASTEXITCODE
    & $sw import-env --from input.env --output alias.env --conflict overwrite --write
    $writeExit = $LASTEXITCODE
    $after = (Get-FileHash victim.env -Algorithm SHA256).Hash
    $alias = (Get-FileHash alias.env -Algorithm SHA256).Hash
    if ($previewExit -ne 0 -or $writeExit -eq 0 -or $before -ne $after -or $after -ne $alias) {
        throw 'Hard-link baseline did not meet expectations; investigate.'
    }
    'Hard-link baseline passed (synthetic data only).'
} finally { Pop-Location }
```

The temporary directory is deliberately retained for inspection; delete it only
after confirming its path and contents are synthetic. Hashes here concern only
synthetic test files; do not generate or share secret-derived fingerprints.

## macOS — Intel and Apple Silicon

Run separately on Intel and Apple Silicon hardware. Install Xcode Command Line
Tools (`xcode-select --install`), Git and rustup; execute the Linux shell
commands above in each native checkout, recording `sw_vers`, `uname -m`,
`rustc -Vv`, `sysctl -n machdep.cpu.brand_string` where available, and
filesystem/mount type. On Apple Silicon verify the process and Rust host are
`arm64`/`aarch64`, not a Rosetta x86_64 shell or compiler. Run common scenarios,
plus symlink/hard-link, mode/ownership, path/Unicode, stale-file and replacement
checks on a disposable volume. The Unix implementation may still differ across
APFS versions and mount arrangements; record the exact environment. An Intel
cross-build for arm64 or a Rosetta run is not native Apple Silicon evidence.

For supplementary VM testing, a macOS guest may be set up using Apple's
Virtualization framework or a compatible virtualization product on permitted
Apple hardware, subject to the host/guest versions and license. Install the
normal guest tools, clone inside the guest filesystem, record host architecture,
guest architecture, virtualization product and storage, and run the same
commands there. Do not equate a guest run, a shared host directory or an
architecture-translated process with the required native hardware evidence.

### Optional WSL baseline on Windows

If WSL2 is available, a Windows operator can install an Ubuntu distribution with
`wsl --install -d Ubuntu` from an appropriately authorized PowerShell session;
installation may require administrative approval and a reboot. Inside Ubuntu,
use a disposable checkout on the WSL Linux filesystem and run the Linux
instructions. Record WSL version and filesystem. This covers Linux guest
behavior only; it does not cover Windows-native executable or NTFS semantics.

## Workflow scenarios — every platform

In addition to `cargo test --locked`, run targeted existing tests (each command
is separate; use `Run-Cargo` on PowerShell):

```text
cargo test --locked --test cli onboarding_tests
cargo test --locked --test cli import_env_tests
cargo test --locked --test cli example_update_tests
cargo test --locked --test cli doctor_output_tests
cargo test --locked --test cli discovery_tests
cargo test --locked --test cli routing_safety_tests
cargo test --locked --test routing_migration_tests
cargo test --locked --test old_parser_compat_tests
cargo test --locked --test vercel_preview_tests
```

The tests use synthetic temp files and mocks. A matching filter can still select
zero tests on some platforms; check the count, cfg-dependent exclusions and
results rather than assuming coverage. Use a terminal in a fresh synthetic
folder for manual confirmation:

- **Setup:** guided init asks before selected file reads, previews names not
  values, cancellation/EOF changes nothing, and an existing schema is not
  overwritten. Test non-TTY/`--ci` separately; it retains the starter template.
- **Import and example:** preview leaves files unchanged; new-file creation
  requires the documented explicit action. Test masks, CRLF, malformed/duplicate
  data, destination collision, and non-Unix existing-file refusal. Do not use
  real values even to test redaction.
- **Doctor:** selected output is not read or created; JSON/exit behavior matches
  actual status, unavailable checks report unknown, and no shell adapter runs.
- **Discovery, routing and Vercel:** offline previews/cancel do not contact
  providers. Use mocked tests for consent, scopes, denied/incomplete responses,
  retarget/delete impact and partial failures; do not run live writes. Migration
  choices are not persisted and routed writes remain disabled on this branch.
- **Drift/policies/lifecycle:** exercise existing local comparison and offline
  conflict tests; mark route-aware policy enforcement and lifecycle acceptance
  **not implemented**, not passed.

Retest final implemented behavior, terminal input/confirmation and filesystem
race/failure scenarios after the safe writer and routing are added. Track
unavailable platform or architecture evidence explicitly.

## Final-candidate record template

```text
Candidate SHA / clean tree:
Date / tester / review mode:
Host hardware + architecture / OS + version / filesystem:
VM or container + host, image ID/digest, guest and storage (if applicable):
Rust/Cargo -Vv / C compiler / tools:
Commands / exit codes / test counts and skipped or cfg-excluded cases:
Manual scenario / expected / actual / sanitized evidence location:
Failures, blockers, residual risk and follow-up:
```

Final release additionally needs the applicable hosted CI/security audit,
independent review, fuzz corpus replay, artifact integrity and target builds
(including Linux musl x86-64/aarch64, Windows MSVC x86-64 and macOS x86-64/
aarch64). Follow [release procedure](development.md#release-procedure) and
[release contingency](../../plans/release-contingency-73.md); virtualization
here does not change those requirements. Re-run evidence on the final commit.
