# Crates snapshot

The `.crate` archives of the 222 crates.io packages that `Cargo.lock` pins,
for building in a sandbox that cannot reach crates.io. Written by
`scripts/crates-snapshot.py`; read by `scripts/agent-sandbox.py crates`.

- Branch: `crates-snapshot/c5cc2d00b7a0`
- SHA-256 of the Cargo.lock it was made for: `c5cc2d00b7a004fea417d8354452a96573c1b78a665d815a3a2c08dcf9aded5f`
- Every archive was checked against the checksum in that Cargo.lock before it
  was committed. `SHA256SUMS` lists them; check with `sha256sum -c SHA256SUMS`.

This branch has no history in common with `main` and is never merged. Delete
it when it is no longer needed: `git push origin --delete crates-snapshot/c5cc2d00b7a0`.
