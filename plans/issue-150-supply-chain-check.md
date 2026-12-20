Goal: Make the `supply-chain` CI job pass on main again. Root cause is a configuration
conflict introduced when actions/checkout moved to v7.0.1 (#124): the action-pin
provenance check and the cargo-dist release-workflow gate disagree about the checkout
reference in `.github/workflows/release.yml`.

Non-Goals:
- No weakening of the SW-09 pin contract (scripts/check-action-pins.sh stays authoritative)
- No changes to release artifact integrity steps
- No dependabot auto-merge changes (#47 separate)

Reuse inventory (actual paths/behaviors — audited against d5a84fb):
- .github/workflows/ci.yml:437-466 — the failing job: `cargo dist plan`
  (cargo-dist 0.22.0 --locked), `REQUIRE_DIST=1 bash scripts/tests/release-workflow-gate-test.sh`
  (regeneration gate), pin lint (regex), provenance `VERIFY_PINS=1` (resolves every
  pin via GitHub API — a SHA must be the real head commit of the claimed ref),
  fixtures scripts
- scripts/check-action-pins.sh — SW-09 contract: full 40-hex SHA + version comment;
  VERIFY_PINS=1 additionally requires the SHA to resolve as the ref's commit
- .github/workflows/release.yml — cargo-dist-generated; ci.yml pins
  `actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1`
- #150 body records the observed conflict: provenance rejects the v7.0.1 SHA
  (3d3c42e5…) as a tag/SHA mismatch while the regeneration gate expects the
  cargo-dist-generated reference

Type & signature changes:
- None in Rust. Only workflow/script configuration; any fix must keep
  `check-action-pins.sh` semantics intact or extend it explicitly with reviewed,
  fixture-covered behavior.

Steps (verification = CI jobs; local only fmt/check-diff):
1. Reproduce and pin down the exact failing step: fetch the latest failing
   `supply-chain` run logs on main (`gh run view --log-failed`) and identify whether
   the failure is (a) provenance (SHA does not resolve / does not match tag v7.0.1),
   or (b) the regeneration gate diffing release.yml against cargo-dist 0.22.0 output.
   Record the finding here. Local: gh only.
2. Decide the minimal fix among the #150 options:
   - (i) correct the checkout SHA to the true v7.0.1 commit across **all** affected
     workflows (.github/workflows/ci.yml, .github/workflows/fuzz.yml — the
     provenance check scans every workflow), so provenance and gate agree
     everywhere, or
   - (ii) teach VERIFY_PINS mode an explicit, fixture-covered allowlist for
     cargo-dist-generated references, or
   - (iii) regenerate workflows with a newer cargo-dist so generated output matches
     the pin contract.
   Preference order: (i) → (iii) → (ii). Record rationale here. Local: this file.
3. If choosing (i) or (iii), include `release-workflow-gate.patch` in the fix: the
   regeneration gate applies that patch and requires byte-identical output
   (`scripts/tests/release-workflow-gate-test.sh:161-172`). Changing only release.yml
   or the provenance checker leaves the gate failing. Extend the patch test coverage
   as needed. Local: this file + fixtures.
4. Implement the chosen fix; if (ii), extend scripts/check-action-pins.sh + its
   fixtures (scripts/tests/check-action-pins-test.sh) with tests. CI: CI suite.
4. Verify on a PR branch first (supply-chain must pass there), then merge and confirm
   main goes green: build-and-test, clippy, fmt, audit, msrv ×2, doc, supply-chain.
   CI: full gate on main after merge.
5. Post-merge: re-run dependabot PRs that were blocked by this job (e16f136 checkout
   bump branch exists) so the queue unblocks. Local: gh only.

Plan-audit notes:
- Added an explicit reproduction step (step 1): #150 records symptoms from three
  different PRs (#124/#149/#151) but never pinned which of the job's six steps fails;
  deciding between options (i)/(ii)/(iii) without that evidence risks churn.
- Kept #149's revert OUT of consideration: reverting checkout to v4.4.0 broke the
  regeneration gate and was already rejected (PR #149 closed).
