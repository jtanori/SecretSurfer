# #73: non-Actions release contingency — proposal for review

## Decision and status

The maintainer chose option 1: maintainer-controlled machines or an
alternative CI service as a **contingency when GitHub Actions cannot run**.
This is not a replacement for the existing GitHub Actions workflows. When
Actions is available, the normal workflow and release procedure remain the
default; no workflow or required check is disabled by this proposal.

**Status: preparation only; release NO-GO.** The commands below can produce
supplementary candidate evidence without tagging, publishing, or making live
provider writes. They do not themselves satisfy the current requirement for
green checks on `main`, the hosted same-`ImageVersion` rebuild requirement,
or the automated tag build/upload sequence. Using non-Actions results in
place of any such requirement needs a **specific, reviewed amendment** to
`plans/release-73.md` and the applicable audit GO condition, covering the
actual infrastructure and evidence before release. Do not interpret the
choice of a contingency as approval to waive a gate, merge, tag, upload,
publish, or run a live-provider test.

## Activation and boundaries

1. Record the reason Actions is unavailable, the affected workflow runs,
   the candidate commit, and who is responsible for each external runner.
2. Prefer a clean, isolated checkout and official Rust toolchains on
   maintainer-controlled infrastructure. An alternative CI provider may run
   the same commands, but its trust, logs, isolation, and identity must be
   reviewed; it must not post a fabricated GitHub Actions success.
3. Evidence must identify the exact commit and tool versions, include full
   command output and exit status, and be retained outside the checkout.
   Keep logs access-controlled and inspect them before sharing; do not dump
   credentials or the whole environment. A failed, skipped, partial, or
   unavailable check is not a pass.
4. On restoration, run the normal GitHub workflows and replay the blocked
   backlog as required by the current plan. Contingency evidence is not a
   reason to turn them off or mark them successful.

## Candidate checks that can run now

Use a clean Linux checkout of the exact candidate. The commands are read-only
with respect to remote repositories, release assets, and providers, but
builds and fuzzing write local build/scratch files; the seed script refreshes
the local corpus and a fuzz failure can write local crash artifacts. Prepare
Rust 1.97.0 (including rustdoc, rustfmt and clippy), Rust 1.89.0, stable and
nightly via rustup, cargo-dist **0.22.0**, cargo-audit **0.22.2**, cargo-fuzz,
Python 3.11+, `gh`, `zsh`, and the project's C build dependencies. Network
access is needed for dependencies, advisory data, and action-pin provenance.
Record the exact installed versions; do not use the agent's unofficial
sandbox repack as final release evidence.

Keep individual logs and exit codes. One example in Bash, after arranging the
versions above and a private evidence directory **outside** the checkout:

```bash
(
set -euo pipefail
umask 077
: "${EVIDENCE_DIR:?set to a new, private directory outside the checkout}"
mkdir "$EVIDENCE_DIR" # fail rather than reuse stale evidence
repo=$(cd "$(git rev-parse --show-toplevel)" && pwd -P)
evidence=$(cd "$EVIDENCE_DIR" && pwd -P)
case "$evidence/" in "$repo/"*) echo "evidence must be outside the checkout" >&2; exit 1 ;; esac
status=$(git status --porcelain)
test -z "$status"
git rev-parse HEAD | tee "$EVIDENCE_DIR/commit.txt"
rustc -vV | tee "$EVIDENCE_DIR/rustc.txt"
cargo --version | tee "$EVIDENCE_DIR/cargo.txt"
rustc +stable -vV | tee "$EVIDENCE_DIR/stable.txt"
rustc +1.89.0 -vV | tee "$EVIDENCE_DIR/msrv.txt"
rustc +nightly -vV | tee "$EVIDENCE_DIR/nightly.txt"
cargo dist --version | tee "$EVIDENCE_DIR/cargo-dist.txt"
cargo audit --version | tee "$EVIDENCE_DIR/cargo-audit.txt"
cargo fuzz --version | tee "$EVIDENCE_DIR/cargo-fuzz.txt"
command -v zsh
test "${RUSTUP_TOOLCHAIN+x}" != x
test "$(rustc --version | awk '{print $2}')" = 1.97.0
test "$(rustc +1.89.0 --version | awk '{print $2}')" = 1.89.0
test "$(cargo dist --version | awk '{print $NF}')" = 0.22.0
test "$(cargo audit --version | awk '{print $NF}')" = 0.22.2

bash scripts/ci-local.sh --strict --release 2>&1 | tee "$EVIDENCE_DIR/ci-local.log"
RUSTUP_TOOLCHAIN=stable bash scripts/ci-local.sh --strict --release 2>&1 | tee "$EVIDENCE_DIR/ci-stable.log"
REQUIRE_DIST=1 bash scripts/tests/release-workflow-gate-test.sh 2>&1 | tee "$EVIDENCE_DIR/dist-gate.log"
cargo dist plan 2>&1 | tee "$EVIDENCE_DIR/dist-plan.log"
python3 scripts/tests/release-integrity-test.py 2>&1 | tee "$EVIDENCE_DIR/release-integrity.log"
python3 scripts/tests/release-cargo-wrapper-test.py 2>&1 | tee "$EVIDENCE_DIR/release-wrapper.log"
VERIFY_PINS=1 bash scripts/check-action-pins.sh . 2>&1 | tee "$EVIDENCE_DIR/action-pins.log"
bash scripts/tests/check-action-pins-test.sh 2>&1 | tee "$EVIDENCE_DIR/action-pin-fixtures.log"
bash scripts/tests/live-script-safety-test.sh 2>&1 | tee "$EVIDENCE_DIR/mock-live-safety.log"

unset FUZZ_ARGS FUZZ_MAX_LEN FUZZ_RSS_LIMIT_MB
bash scripts/fuzz_seed.sh 2>&1 | tee "$EVIDENCE_DIR/fuzz-seeds.log"
status=$(git status --porcelain -- fuzz/corpus)
test -z "$status"
cargo +nightly fuzz build 2>&1 | tee "$EVIDENCE_DIR/fuzz-build.log"
bash scripts/fuzz.sh --replay-corpus 2>&1 | tee "$EVIDENCE_DIR/fuzz-replay.log"
status=$(git status --porcelain)
test -z "$status"
git rev-parse HEAD | tee "$EVIDENCE_DIR/final-commit.txt"
cmp "$EVIDENCE_DIR/commit.txt" "$EVIDENCE_DIR/final-commit.txt"
)
```

`set -o pipefail` is essential: a failing command before `tee` must fail the
sequence. The command list stops on failure; preserve the failing log and
record the exit code and any unrun commands separately. A successful local
suite still does **not** create GitHub status checks. `ci-local.sh` covers
fmt, clippy, build, test (including doctests), smoke, docs, MSRV, audit and
release profile in strict mode; it is not a byte-for-byte emulation of every
workflow job. In particular, retain the additional checks below.

## Evidence mapping and remaining work

| Existing gate | Contingency evidence or remaining work |
|---|---|
| CI on final `main` commit; release profile | Strict local suites using the pinned and stable toolchains; compare the exact commands/toolchains with the current `ci.yml`, include any additional job not covered, and retain the results. **Still not a green GitHub check** under the current plan. |
| Main guard / backlog | Verify the exact before/after range, each commit's merged PR or authorized `[direct-push-ok]` marker, and the blocked-run list using read-only GitHub API data. Preserve evidence. The existing replay requirement remains until specifically amended or Actions is restored. |
| M5 workflow provenance | Real cargo-dist 0.22.0 plan and `REQUIRE_DIST=1` gate on the final candidate **before** release commit/tag. Re-run after workflow changes as specified in the audit plan. |
| Action pins; audit | Verify pins against GitHub and run fixture tests; run the registry check and cargo-audit with the current advisory database. Record scan results and tool/database versions. GitGuardian's release-commit scan remains a separate gate; a different scanner is not assumed equivalent. |
| Fuzz gate 17 | Build every fuzz target and replay every committed seed with the blocking commands above at the final RC. Refreshed seeds alone or a timed exploratory run are not replay evidence. |
| Live providers gate 18 | Still paused. Obtain explicit approval **for each live write** and confirm the throwaway GitHub repository / Vercel scratch project and targets first. Mock safety tests above are not live tests. |
| Five target archives and global installers | Requires Linux musl x86-64 and aarch64, macOS x86-64 and aarch64, and Windows MSVC x86-64, plus global installer generation. Real cargo-dist, the locked-build wrapper, native/cross toolchains, archive contents and installer behavior must be validated on each applicable machine. A one-host smoke test is not a matrix. |
| Signed assets and independent rebuild | Signed annotated tag; detached `SHA256SUMS` signature by the same identity; complete asset set including per-target build-input files; independent rebuild and byte-for-byte comparison of **every** asset; clean-machine tag/signature/checksum verification. These requirements are not waived. |
| Fresh-clone smoke and release record | Verify the signed tag from a fresh clone, build/smoke against `examples/`, and record all results against the exact candidate and tag on #73. |

## What must be designed and reviewed before a non-Actions release

The present upload-only workflow produces its own per-target
`BUILD-INPUTS` and requires hosted `ImageOS`/`ImageVersion` values. A local
machine or another provider must **not** invent those values or call itself a
matching hosted image. A complete proposed alternative must, before any tag
or release write:

- identify the trusted, independently administered builders, per-target
  native or cross-build environments, exact immutable image/VM snapshot IDs,
  provisioning/toolchain versions, and source/lockfile/flag inputs;
- define and implement an honest build-input schema and asset-collection
  procedure for both initial and independent builds, including global
  installers, and test that `SHA256SUMS` covers the complete upload set;
- define an equivalent reproducibility condition, such as independently
  provisioned environments from the **same immutable image identity**, with
  matching flags and hash-by-hash comparison; this is a **proposal**, not an
  accepted substitute for the existing same-`ImageVersion` condition;
- define a reviewed, draft-only manual upload and verification procedure
  preserving the signed-tag prerequisite, draft guards, signed checksums,
  full asset verification, and separate publication authorization;
- map each blocked CI/main-guard/backlog check to specific retained evidence
  and state how any gaps are handled. No result may be represented as an
  actual GitHub Actions success.

The maintainer must review and explicitly approve those concrete substitutions
and their risk implications; otherwise the existing release plan remains
binding and release stays NO-GO. At present neither the alternative build and
upload tooling nor the environment identities have been selected or validated.
