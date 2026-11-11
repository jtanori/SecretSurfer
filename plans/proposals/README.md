# Proposals

Source documents the maintainer supplied as input for planning. They are kept
byte for byte as attached on 2026-11-11, so that plans and issues can cite the
exact text.

**Do not run the scripts in these documents.** Each one overwrites whole source
files (`cat > Cargo.toml`, `cat > src/main.rs`, `cat > src/schema/types.rs`,
...). None was written against `main`: the Phase 2 scripts assume the v0.1.0
code, and every later part assumes the files that the parts before it would
have written. Run on `main`, they would remove work that has been merged since
(for Phase 2 see §3.2 of the [evaluation](../phase-2-environment-featured.md)).
The backlog implements a proposal as issues on top of `main`.

| File | Attached as | Content | Status |
|---|---|---|---|
| [phase-2-environment-featured.md](phase-2-environment-featured.md) | `phase_2_plan.md` | The maintainer's request of 2026-11-11 with the "Phase 2: Environment Featured" script and its completion patch | Evaluated and planned in [../phase-2-environment-featured.md](../phase-2-environment-featured.md); tracked in the milestone "Phase 2 — Environment Featured (v0.2.0)" |
| [phase-3-part-1-scanner-policy.md](phase-3-part-1-scanner-policy.md) | `phase_3_1.md` | "Phase 3 Plan: Fully Featured + Phase 3.1 Providers", part 1 of 4: overview, security scanner, policy engine | Stored. Not evaluated, not planned |
| [phase-3-part-2-audit-rotation-hooks.md](phase-3-part-2-audit-rotation-hooks.md) | `phase_3_2.md` | Part 2 of 4: audit log, rotation tracking, pre-commit hook | Stored. Not evaluated, not planned |
| [phase-3-part-3-encryption-aws.md](phase-3-part-3-encryption-aws.md) | `phase_3_3.md` | Part 3 of 4: git-crypt integration, schema splitting, AWS provider | Stored. Not evaluated, not planned |
| [phase-3-part-4-vault-1password-gitlab.md](phase-3-part-4-vault-1password-gitlab.md) | `phase_3_4.md` | Part 4 of 4: HashiCorp Vault, 1Password Connect and GitLab CI providers, the schema types and provider registry for them, integration tests | Stored. Not evaluated, not planned |
| [phase-3.2-part-1-gcp-azure.md](phase-3.2-part-1-gcp-azure.md) | `phase_3_5.md` | "Phase 3.2", part 1 of 2: GCP Secret Manager and Azure Key Vault providers, schema types and provider registry | Stored. Not evaluated, not planned |
| [phase-3.2-part-2-netlify-kubernetes.md](phase-3.2-part-2-netlify-kubernetes.md) | `phase_3_6.md` | "Phase 3.2", part 2 of 2: Netlify and Kubernetes Secrets providers, schema types and provider registry, tests | Stored. Not evaluated, not planned |

The phase names in these documents ("Phase 3.1", "Phase 3.2", "v1.0") are the
proposal's own. The [roadmap](../../docs/engineering/roadmap.md) has no Phase
3.1 or 3.2, and its Phase 3 is "Security & Compliance (v0.3.0)". A stored
document does not change the backlog: a plan maps it to the roadmap first, as
the evaluation did for Phase 2.

The test code in these documents contains placeholder credentials, for example
`AKIAIOSFODNN7EXAMPLE`, `sk_live_abcdefghijklmnopqrstuvwx` and `test-token`.
They are examples, not real secrets.

SHA-256 of the files as attached:

```text
074559b9ea52aa2010415a57fb71d9753de6b1a4d6deb56c978af347cc307fd5  phase-2-environment-featured.md
194a8b0e02dbc687c3504f18adbf43a2b233f0894a62c87c8051748847f81106  phase-3-part-1-scanner-policy.md
4a7e59c47ef34bdddae106d82bd523ea6ff2655667fc1f5ec37f7f381f647e1e  phase-3-part-2-audit-rotation-hooks.md
7ecf787fbba8e9300b93aacc88b4723bc36a4204a1652f251cf723a51549ea29  phase-3-part-3-encryption-aws.md
a16ab5020704b0115cddf4d910e079c90ac74f2eef15832c61b66246e0e3e0cb  phase-3-part-4-vault-1password-gitlab.md
7e6208b74571345abec77376c6c4f36a3dc9a7439facb6a77608c1611515f354  phase-3.2-part-1-gcp-azure.md
1d538f640785d3c11b17820b054b8cfc0d4eb04514d725acce763793a0422756  phase-3.2-part-2-netlify-kubernetes.md
```
