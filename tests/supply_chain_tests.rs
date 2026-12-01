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

/// The root toolchain overrides rustup's default. Installing a component for
/// stable does not install it for the pinned toolchain actually running cargo.
#[test]
fn ci_formatter_and_clippy_install_components_for_the_pinned_toolchain() {
    let toolchain = std::fs::read_to_string("rust-toolchain.toml").unwrap();
    let channel = toolchain
        .lines()
        .find_map(|line| {
            let (key, value) = line.trim().split_once('=')?;
            (key.trim() == "channel").then(|| value.trim().trim_matches('"').to_string())
        })
        .expect("pinned channel is missing");
    let workflow: serde_yaml::Value =
        serde_yaml::from_str(&std::fs::read_to_string(".github/workflows/ci.yml").unwrap())
            .unwrap();
    assert!(
        workflow["env"]["RUSTUP_TOOLCHAIN"].is_null(),
        "workflow overrides the pinned toolchain"
    );
    for (job, component) in [
        ("fmt", "rustfmt"),
        ("fmt-fix", "rustfmt"),
        ("clippy", "clippy"),
    ] {
        let job_config = &workflow["jobs"][job];
        assert!(
            job_config["env"]["RUSTUP_TOOLCHAIN"].is_null(),
            "{job} overrides the pinned toolchain"
        );
        let steps = job_config["steps"]
            .as_sequence()
            .expect("job steps missing");
        let installs: Vec<_> = steps
            .iter()
            .filter(|step| {
                step["uses"]
                    .as_str()
                    .is_some_and(|action| action.starts_with("dtolnay/rust-toolchain@"))
            })
            .collect();
        assert_eq!(installs.len(), 1, "{job} needs one toolchain installer");
        assert_eq!(
            installs[0]["with"]["toolchain"].as_str(),
            Some(channel.as_str()),
            "{job} must install the root-pinned toolchain"
        );
        let components = installs[0]["with"]["components"]
            .as_str()
            .expect("component missing");
        assert!(
            components
                .split(',')
                .map(str::trim)
                .any(|name| name == component),
            "{job} does not install {component}"
        );
    }
}

/// RUSTSEC-2026-0592: a nested blob origin must not recursively compute the
/// origin of another blob URL. Keep the fixture short so an affected build
/// fails this assertion rather than intentionally overflowing a test thread.
#[test]
fn nested_blob_url_origins_are_opaque() {
    let nested = format!("{}https://example.invalid/", "blob:".repeat(32));
    let parsed = url::Url::parse(&nested).expect("synthetic nested URL should parse");
    assert!(matches!(parsed.origin(), url::Origin::Opaque(_)));
    let ordinary = url::Url::parse("blob:https://example.invalid/id").unwrap();
    assert!(matches!(ordinary.origin(), url::Origin::Tuple(..)));
}
