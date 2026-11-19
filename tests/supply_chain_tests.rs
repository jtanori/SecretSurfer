//! SW-09/SW-08 supply-chain checks that shell out to the repository scripts
//! (plan §6 named tests).

use std::process::Command;

/// SW-09: `scripts/check-action-pins.sh` passes on this repository — every
/// external `uses:` in `.github/workflows/*.yml` is pinned to a full 40-hex
/// commit SHA (local `./` references allowed).
#[test]
fn action_pin_lint_passes_on_this_repository() {
    let out = Command::new("bash")
        .args(["scripts/check-action-pins.sh", "."])
        .output()
        .expect("failed to run scripts/check-action-pins.sh");
    assert!(
        out.status.success(),
        "action-pin lint failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
