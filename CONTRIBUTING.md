# Contributing to SecretWeaver

Thanks for helping make SecretWeaver better. This document is the short
path to a landed change; deeper material lives in `docs/engineering/`.

## Development Setup

See [docs/engineering/development.md](docs/engineering/development.md) —
in short: Rust 1.75+ (`rustup`), then `git clone`, `cargo build`,
`cargo test`.

## Ground Rules

1. **The schema file must always be safe to commit.** Never introduce a
   change that causes secret values to leak into logs, error messages,
   diffs of committed files, or the schema itself.
2. **Exit codes are a contract**: `0` = pass, `1` = fail. CI depends on it.
3. **Providers must pass the conformance suite** (`cargo test` runs it for
   `.env`; new providers must too).
4. Keep `secretweaver.yaml` out of this repository — it is user data.

## Workflow

```bash
git checkout -b feat/my-change
# edit, test, format
cargo fmt            # code must be rustfmt-clean
cargo clippy         # no warnings
cargo test           # all green
git push origin feat/my-change
```

Then open a pull request against `main`. PRs must:

- pass CI (`build-and-test`);
- include tests for behavior changes;
- update documentation (`README`, `docs/user/...` or `docs/engineering/...`
  as appropriate) when behavior changes;
- add a `CHANGELOG.md` entry under `[Unreleased]`;
- use a Conventional Commit-style title (`feat:`, `fix:`, `docs:`, `chore:`
  …) — releases are generated from commit history.

Commits on `main` are merges; branch protection requires CI to be green
before merging.

## Release Process

Releases are tagged from `main` after CI is green. See
[docs/engineering/development.md](docs/engineering/development.md#release-procedure)
for the checklist (and `docs/engineering/distribution.md` for installers and
artifacts). Tags are annotated, `vX.Y.Z`, SemVer.

## Reporting Bugs / Requesting Features

Use the issue templates. For security reports, see
[SECURITY.md](SECURITY.md) — do **not** open public issues.

## License

By contributing, you agree your contributions are licensed under the MIT
license, like the rest of the project.
