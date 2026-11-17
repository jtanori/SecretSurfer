# #74 `sodiumoxide` audit exception + replacement decision — plan

- **Status:** planned (2026-11-17). Binding inputs: issue #74 acceptance criteria, ADR-0016 (exception policy), and decision **D3** of `plans/phase-2-completion.md` (accepted at planning: keep `sodiumoxide` for v0.2.0; port in Phase 2.1). If the maintainer revises D3 at review, §5's replacement branch applies.
- **Baseline:** `main` at `303d0ce4`. Suite 253/253.
- **Scope:** one PR (`security: acknowledge RUSTSEC-2021-0137 and record the sodiumoxide decision (#74)`): two files — `security/audit-exceptions.toml` and `docs/engineering/decisions.md`. No Rust code.

## 1. Verified facts (anchors)

| Fact | Anchor |
|---|---|
| Record schema: `id` (RUSTSEC-YYYY-NNNN), `crate`, `kind` ∈ (vulnerability, unmaintained, unsound, notice, other), `action` ∈ ignore/acknowledge, `owner` (GitHub handle), `rationale` ≥ 60 chars incl. removal path, `added` (never future), `expires` (after `added`, ≤180 days from `added` **and** from today), `tracking` (required for `ignore`, recommended for `acknowledge`) | `security/audit-exceptions.toml` header, `scripts/check_audit_exceptions.py` |
| `acknowledge` records are **never** mirrored into `.cargo/audit.toml`'s `ignore` list — cargo-audit keeps reporting the advisory | `security/audit-exceptions.toml` header |
| The checker runs in the `audit` CI job and also validates field-presence of `.cargo/audit.toml` | `scripts/check_audit_exceptions.py:9-25` |
| ADRs live in `docs/engineering/decisions.md`; highest existing is **ADR-0018** | `docs/engineering/decisions.md` |
| `sodiumoxide` 0.2.0 provides the sealed-box encryption for `github_actions` (D3 of the accepted plan: keep; the advisory is informational — unmaintained bindings around the bundled libsodium C library) | `Cargo.toml`, `plans/phase-2-completion.md` §3 |

## 2. The exception record (add to `security/audit-exceptions.toml`)

```toml
[[exception]]
id = "RUSTSEC-2021-0137"
crate = "sodiumoxide"
kind = "unmaintained"
action = "acknowledge"
owner = "jtanori"
rationale = "Unmaintained bindings around the bundled libsodium C library (informational advisory, no patched version); the github_actions sealed-box encryption depends on it. Kept for v0.2.0: porting crypto bindings before the release gate is the larger risk. Removal path: port sealed-box encryption to the maintained crypto_box crate in Phase 2.1 (tracked by the linked issue), then delete this record."
added = "<implementation date, YYYY-MM-DD>"
expires = "<added + 180 days, YYYY-MM-DD — computed at implementation time; the checker enforces the ≤180-day windows from both dates>"
tracking = "https://github.com/jtanori/SecretSurfer/issues/74"
```

Notes:
- `action = "acknowledge"` → **no** `.cargo/audit.toml` change. Re-run `python3 scripts/check_audit_exceptions.py` (accepts `--today` for dry-runs) until clean; it is stdlib Python and runs outside the sandbox too.
- The checker warns 30 days before expiry and fails after — renewal stays a deliberate act (ADR-0016).

## 3. The decision (append ADR-0019 to `docs/engineering/decisions.md`)

```markdown
## ADR-0019 — `sodiumoxide` stays for v0.2.0; port sealed-box encryption to `crypto_box` in Phase 2.1

**Status:** accepted (2026-11-17). Tracking: issue #74; exception RUSTSEC-2021-0137 in
`security/audit-exceptions.toml`.

**Context.** RUSTSEC-2021-0137 (informational: `sodiumoxide` is unmaintained) affects the
sealed-box encryption the `github_actions` provider uses. The advisory has no patched
version; the underlying bundled libsodium C library is maintained. ADR-0016 requires the
advisory to be acknowledged with an owner and expiry.

**Decision.** Keep `sodiumoxide` 0.2.0 for the v0.2.0 release. Port the sealed-box
encryption to the maintained `crypto_box` crate in Phase 2.1, tracked by issue #74 and the
exception's `tracking` field.

**Consequences.** cargo-audit keeps reporting the advisory (acknowledge, not ignore) —
visible until the port lands. The sealed-box decrypt mock test pins current behavior and
must stay green through the port; MSRV 1.89.0 must hold. The exception expires within 180
days and must be renewed deliberately or removed by the port (ADR-0016).
```

## 4. Acceptance criteria map

| AC | Covered by |
|---|---|
| `acknowledge` record with owner, rationale, expiry, this issue as tracking; `check_audit_exceptions.py` passes | §2 |
| A recorded decision: keep for v0.2.0 or move | §3 (keep, per accepted D3) |
| If replaced: sealed-box decrypt mock test green + MSRV 1.89 | §5 |

## 5. Replacement branch (only if the maintainer revises D3 at the PR)

Swap `sodiumoxide` for `crypto_box` in the sealed-box module (`src/providers/github_actions.rs` encryption path + `Cargo.toml`/`Cargo.lock`, which needs a fresh crates snapshot first): keep the sealed-box **decrypt mock test** green against a fixed ciphertext fixture (cross-implementation compatibility is the risk — the GitHub API's sealed boxes must still decrypt), hold MSRV 1.89.0, and drop the exception record instead of adding it. The ADR text flips to "replaced by `crypto_box` (ADR-0019)".

## 6. Verification and evidence

- `python3 scripts/check_audit_exceptions.py` → exit 0 (agent-run, recorded in the PR).
- `cargo audit` runs in the `audit` CI job / maintainer `ci-local.sh --strict` (sandbox has no cargo-audit) — the advisory will appear as an acknowledged finding, which is the intended state.
- Full suite green (no code changes in the keep branch; 253/253 unchanged).

## 7. Risks

- **Expiry discipline** — the record is a time box, not a shrug: the 180-day ceiling and the 30-day warning are the enforcement. The plan pins the date computation at implementation time so a stale plan cannot backdate extra time.
- **Replacement branch blast radius** — crypto code shared with the live GHA provider; the fixed-ciphertext fixture test is the guard. Deferred to Phase 2.1 by design.
