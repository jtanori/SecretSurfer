# SecretWeaver Documentation

Everything in one map. **User docs** follow [Diátaxis](https://diataxis.fr/):
tutorial (learning) · how-to (tasks) · reference (lookup) · explanation (understanding).
**Engineering docs** are for maintainers and contributors.

## For users

| Where | Type | What |
|---|---|---|
| [tutorials/getting-started.md](user/tutorials/getting-started.md) | Tutorial | From zero to validated secrets in ~15 minutes |
| [how-to/ci-cd.md](user/how-to/ci-cd.md) | How-to | Gate PRs and releases with SecretWeaver in GitHub Actions |
| [how-to/examples.md](user/how-to/examples.md) | How-to | Scenario walkthroughs: solo, team, unsupported tools, GitHub scoping |
| [how-to/troubleshooting.md](user/how-to/troubleshooting.md) | How-to | Error-by-error fixes (build, schema, validate, push/pull, CI) |
| [reference/cli-reference.md](user/reference/cli-reference.md) | Reference | Every command, flag, exit code, and output format |
| [reference/schema-reference.md](user/reference/schema-reference.md) | Reference | The complete `secretweaver.yaml` format |
| [reference/providers.md](user/reference/providers.md) | Reference | Provider matrix + contract for implementing one |
| [explanation/why-schema-is-safe.md](user/explanation/why-schema-is-safe.md) | Explanation | Why the schema is safe to commit |
| [explanation/faq.md](user/explanation/faq.md) | Explanation | Design rationale and common questions |

## For engineers

| Where | What |
|---|---|
| [engineering/frd.md](engineering/frd.md) | Functional requirements (FRD) with stable IDs + verification methods |
| [engineering/trd.md](engineering/trd.md) | Technical design (TRD): architecture, contracts, policies, known limits |
| [engineering/development.md](engineering/development.md) | Environment setup, build, test, dev workflow, release procedure |
| [engineering/review-and-promotion.md](engineering/review-and-promotion.md) | Author and agent review gates, merge and post-merge verification |
| [engineering/ADVERSARIAL-REVIEW.md](engineering/ADVERSARIAL-REVIEW.md) | Rust-specific adversarial code review checklist |
| [engineering/PR-TRIAGE.md](engineering/PR-TRIAGE.md) | CI-first PR triage sequence and finding classification |
| [engineering/testing.md](engineering/testing.md) | Test pyramid, layout, conformance suite, property tests, fuzzing, "what we don't test" |
| [engineering/distribution.md](engineering/distribution.md) | Packaging, installers, release checklist |
| [engineering/security.md](engineering/security.md) | Threat model, `.env` handling, rotation/policies (Phase 3) |
| [engineering/security-response.md](engineering/security-response.md) | Incident response: leaked-secret and vulnerability-report runbooks, credential inventory, pre-publication gate, exercise log |
| [engineering/security-audit-2026-11-v0.2.0.md](engineering/security-audit-2026-11-v0.2.0.md) | Independent v0.2.0 security and release-readiness audit (NO-GO, findings SW-01…SW-11) |
| [engineering/roadmap.md](engineering/roadmap.md) | Phases ↔ milestones ↔ backlog issue mapping (live, verified) |
| [engineering/decisions.md](engineering/decisions.md) | Architecture Decision Records |

## Repo-level files

[README](../README.md) · [CONTRIBUTING](../CONTRIBUTING.md) ·
[SECURITY](../SECURITY.md) · [CHANGELOG](../CHANGELOG.md) ·
[LICENSE](../LICENSE) (MIT) ·
[audit-exceptions.toml](../security/audit-exceptions.toml) (dependency-advisory
exceptions)
