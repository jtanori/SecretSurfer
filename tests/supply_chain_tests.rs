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

/// Review #122 F7(b): the upload/download artifact actions are pinned as a
/// matched pair. The artifact-service generations move together (upload v7
/// and download v8 are same-day joint releases on one toolkit); a half-bump
/// mixes generations inside the release workflow and every format-only gate
/// would pass. The assertion is on the parsed major of the version comment,
/// so the next re-pin is a one-line change here.
#[test]
fn artifact_actions_are_pinned_as_a_matched_pair() {
    fn pins(action: &str) -> Vec<String> {
        let mut versions = Vec::new();
        for entry in std::fs::read_dir(".github/workflows").unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("yml") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for line in text.lines() {
                if let Some(idx) = line.find(action) {
                    if let Some(comment) = line[idx..].split('#').nth(1) {
                        let v = comment.split_whitespace().next().unwrap_or("");
                        if v.starts_with('v') {
                            versions.push(v.to_string());
                        }
                    }
                }
            }
        }
        versions.sort();
        versions.dedup();
        versions
    }

    let upload = pins("actions/upload-artifact@");
    let download = pins("actions/download-artifact@");
    assert_eq!(
        upload.len(),
        1,
        "upload-artifact must carry exactly one pin version, got {upload:?}"
    );
    assert_eq!(
        download.len(),
        1,
        "download-artifact must carry exactly one pin version, got {download:?}"
    );
    let major = |v: &str| -> u32 {
        v.trim_start_matches('v')
            .split('.')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let (u, d) = (major(&upload[0]), major(&download[0]));
    assert_eq!(
        (u, d),
        (7, 8),
        "upload v{u} / download v{d} is not the matched pair (same-day joint releases)"
    );
}
