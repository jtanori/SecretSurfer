# Adversarial Rust review checklist

Use this checklist as a skeptical, change-focused pass alongside the canonical
[review and promotion procedure](review-and-promotion.md). Check only what is
relevant; explain N/A items where the PR evidence calls for it.

## Scope and hygiene

- [ ] Every changed line serves an acceptance criterion; revert drive-by edits.
- [ ] No debug leftovers, accidental generated files, or unexplained lockfile changes.
- [ ] Diff is limited to the intended files and behavior.

## Safety and errors

- [ ] No panicking calls in library or production paths (`unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!`).
- [ ] Errors have explicit, appropriate variants/contracts and are propagated or handled.
- [ ] No silently dropped errors (`let _ =`, lossy `.ok()` chains, ignored results).

## Ownership and performance

- [ ] No needless `.clone()` / `.to_owned()`; borrow where ownership is unnecessary.
- [ ] `String` versus `&str`, and `Vec` versus slice, match the ownership need.
- [ ] No repeated linear searches or quadratic loops over reusable data where indexing helps.
- [ ] No unnecessary `collect()` chains or avoidable allocations.

## API design

- [ ] Visibility is minimal (`pub(crate)` or private unless public API is needed).
- [ ] No speculative traits or generics without a concrete second implementation.
- [ ] Names and module boundaries match existing conventions.

## Tests and evidence

- [ ] Tests assert externally meaningful behavior, not tautological mocks of the implementation.
- [ ] Each bug fix has a regression test; failure modes and relevant edge cases are covered.
- [ ] Report exact verification commands and results; do not infer a pass.

## Documentation sync

- [ ] Changed public APIs have useful rustdoc.
- [ ] README and CHANGELOG are updated when the repo's maintenance conventions require it, or N/A is explained.
