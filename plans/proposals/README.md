# Proposals

Source documents the maintainer supplied as input for planning. They are kept
byte for byte as attached on 2026-11-11, so that plans and issues can cite the
exact text.

**Do not run the scripts in these documents.** Each one overwrites whole source
files (`cat > Cargo.toml`, `cat > src/main.rs`, ...). They were written against
an earlier tree, not against `main`, and would remove work that has been merged
since (for Phase 2 see §3.2 of the
[evaluation](../phase-2-environment-featured.md)). The backlog implements a
proposal as issues on top of `main`.

| File | Content | Status |
|---|---|---|
| [phase-2-environment-featured.md](phase-2-environment-featured.md) | The maintainer's request of 2026-11-11 with the "Phase 2: Environment Featured" script and its completion patch | Evaluated and planned in [../phase-2-environment-featured.md](../phase-2-environment-featured.md); tracked in the milestone "Phase 2 — Environment Featured (v0.2.0)" |
| [phase-3-part-1-scanner-policy.md](phase-3-part-1-scanner-policy.md) | "Phase 3 Plan: Fully Featured + Phase 3.1 Providers", part 1 of 4: overview, security scanner, policy engine | Stored. Not evaluated, not planned |
| [phase-3-part-2-audit-rotation-hooks.md](phase-3-part-2-audit-rotation-hooks.md) | Part 2 of 4: audit log, rotation tracking, pre-commit hook | Stored. Not evaluated, not planned |
| [phase-3-part-3-encryption-aws.md](phase-3-part-3-encryption-aws.md) | Part 3 of 4: git-crypt integration, schema splitting, AWS provider | Stored. Not evaluated, not planned |

Part 4 of the Phase 3 proposal has not been supplied. Parts 1 and 3 announce it
as the HashiCorp Vault, 1Password and GitLab providers plus a completion patch.

The test code in these documents contains placeholder credentials, for example
`AKIAIOSFODNN7EXAMPLE` and `sk_live_abcdefghijklmnopqrstuvwx`. They are
examples, not real secrets.

SHA-256 of the files as attached:

```text
074559b9ea52aa2010415a57fb71d9753de6b1a4d6deb56c978af347cc307fd5  phase-2-environment-featured.md
194a8b0e02dbc687c3504f18adbf43a2b233f0894a62c87c8051748847f81106  phase-3-part-1-scanner-policy.md
4a7e59c47ef34bdddae106d82bd523ea6ff2655667fc1f5ec37f7f381f647e1e  phase-3-part-2-audit-rotation-hooks.md
7ecf787fbba8e9300b93aacc88b4723bc36a4204a1652f251cf723a51549ea29  phase-3-part-3-encryption-aws.md
```
