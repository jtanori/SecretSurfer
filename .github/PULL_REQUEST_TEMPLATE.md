<!-- Keep the subject a Conventional Commit: feat: / fix: / docs: / chore: / test: / ci: -->

## What & Why

<!-- What does this change, and why? Link any related issue: Closes #NNN -->

## Checklist

- [ ] `cargo test` is green (or the change is docs/chore only)
- [ ] `cargo fmt` applied and `cargo clippy` clean (where applicable)
- [ ] Behavior changes come with tests
- [ ] User-facing behavior documented (`docs/user/` or `README.md`)
- [ ] `docs/engineering/` updated if architecture/requirements changed
- [ ] `CHANGELOG.md` updated under `[Unreleased]`
- [ ] No secret values anywhere in the diff (if one was pushed, a follow-up commit does not remove it: revoke it and follow `SECURITY.md`)
- [ ] Commit message(s) follow Conventional Commits
