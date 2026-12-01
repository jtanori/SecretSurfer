//! Exact research grammar, not a general YAML parser or a production gate.

use std::collections::HashSet;

pub const MAX_INPUT: usize = 64 * 1024;
const MAX_STAGES: usize = 16;
const MAX_PROVIDERS: usize = 64;
const MAX_SECRETS: usize = 64;

#[derive(Debug, PartialEq, Eq)]
pub struct ProviderSite {
    pub stage: String,
    pub offset: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Layout {
    pub stages: Vec<String>,
    pub secrets: Vec<String>,
    pub providers: Vec<ProviderSite>,
}

// Restricted ASCII identifiers also avoid plain YAML null/bool scalar resolution.
fn identifier(s: &str, upper: bool) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && if upper {
            b[0].is_ascii_uppercase()
        } else {
            b[0].is_ascii_lowercase()
        }
        && b.iter().all(|c| {
            (if upper {
                c.is_ascii_uppercase()
            } else {
                c.is_ascii_lowercase()
            }) || c.is_ascii_digit()
                || *c == b'_'
                || (!upper && *c == b'-')
        })
        && !["true", "false", "null", "yes", "no", "on", "off"]
            .iter()
            .any(|v| s.eq_ignore_ascii_case(v))
}

// Each accepted line is complete, in the only allowed position, with LF.
// No comments, empty lines, tabs, CRLF, quotes (except fixed version), tags,
// anchors, directives, flow collections beyond required lists, or extensions.
// The full-input recognizer deliberately rejects rather than skips anything.
pub fn recognize(source: &str) -> Result<Layout, &'static str> {
    const ERR: &str = "Input is outside the experimental grammar";
    if source.len() > MAX_INPUT || !source.is_ascii() || !source.ends_with('\n') {
        return Err(ERR);
    }
    let mut lines = Vec::new();
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        offset += line.len();
        lines.push((&line[..line.len() - 1], offset));
    }
    let mut pos = 0;
    fn expect(
        lines: &[(&str, usize)],
        pos: &mut usize,
        expected: &str,
    ) -> Result<(), &'static str> {
        if lines.get(*pos).map(|line| line.0) != Some(expected) {
            return Err("Input is outside the experimental grammar");
        }
        *pos += 1;
        Ok(())
    }
    fn get<'a>(lines: &[(&'a str, usize)], pos: usize) -> Option<&'a str> {
        lines.get(pos).map(|line| line.0)
    }
    expect(&lines, &mut pos, "version: \"1\"")?;
    expect(&lines, &mut pos, "project:")?;
    let name = get(&lines, pos)
        .and_then(|s| s.strip_prefix("  name: "))
        .ok_or(ERR)?;
    if !identifier(name, false) {
        return Err(ERR);
    }
    pos += 1;
    expect(&lines, &mut pos, "stages:")?;
    let mut stages = Vec::new();
    let mut stage_set = HashSet::new();
    let mut providers = Vec::new();
    while get(&lines, pos) != Some("secrets:") {
        let stage = get(&lines, pos)
            .and_then(|s| s.strip_prefix("  "))
            .and_then(|s| s.strip_suffix(':'))
            .filter(|s| identifier(s, false))
            .ok_or(ERR)?;
        if stages.len() >= MAX_STAGES || !stage_set.insert(stage) {
            return Err(ERR);
        }
        stages.push(stage.to_owned());
        pos += 1;
        expect(&lines, &mut pos, "    providers:")?;
        let before = providers.len();
        while get(&lines, pos) == Some("      - type: env_file") {
            pos += 1;
            let path = get(&lines, pos)
                .and_then(|s| s.strip_prefix("        path: "))
                .ok_or(ERR)?;
            if !path.starts_with(".env")
                || path.len() > 128
                || !path
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._/-".contains(&c))
            {
                return Err(ERR);
            }
            if providers.len() >= MAX_PROVIDERS {
                return Err(ERR);
            }
            providers.push(ProviderSite {
                stage: stage.to_owned(),
                offset: lines[pos].1,
            });
            pos += 1;
        }
        if providers.len() == before {
            return Err(ERR);
        }
    }
    if stages.is_empty() {
        return Err(ERR);
    }
    expect(&lines, &mut pos, "secrets:")?;
    let mut secrets = Vec::new();
    let mut secret_set = HashSet::new();
    while pos < lines.len() {
        let key = get(&lines, pos)
            .and_then(|s| s.strip_prefix("  "))
            .and_then(|s| s.strip_suffix(':'))
            .filter(|s| identifier(s, true))
            .ok_or(ERR)?;
        if secrets.len() >= MAX_SECRETS || !secret_set.insert(key) {
            return Err(ERR);
        }
        secrets.push(key.to_owned());
        pos += 1;
        let required = get(&lines, pos)
            .and_then(|s| s.strip_prefix("    required: ["))
            .and_then(|s| s.strip_suffix(']'))
            .ok_or(ERR)?;
        let mut seen = HashSet::new();
        for stage in required.split(", ") {
            if !stage_set.contains(stage) || !seen.insert(stage) {
                return Err(ERR);
            }
        }
        pos += 1;
    }
    if secrets.is_empty() {
        return Err(ERR);
    }
    Ok(Layout {
        stages,
        secrets,
        providers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const INPUT: &str = "version: \"1\"\nproject:\n  name: test\nstages:\n  local:\n    providers:\n      - type: env_file\n        path: .env.local\nsecrets:\n  API_KEY:\n    required: [local]\n";

    #[test]
    fn exact_grammar_returns_original_byte_boundary() {
        let result = recognize(INPUT).unwrap();
        assert_eq!(result.stages, ["local"]);
        assert_eq!(result.secrets, ["API_KEY"]);
        assert_eq!(
            &INPUT[..result.providers[0].offset],
            INPUT.split_once("secrets:").unwrap().0
        );
    }

    #[test]
    fn refuses_unsupported_constructs_everywhere() {
        let cases = [
            INPUT.replace("project:", "# comment\nproject:"),
            INPUT.replace("path: .env.local", "path: .env.local # comment"),
            format!("{INPUT}# tail\n"),
            INPUT.replace('\n', "\r\n"),
            INPUT.trim_end().to_owned(),
            INPUT.replace("local:", "local: &anchor"),
            INPUT.replace(".env.local", "*alias"),
            INPUT.replace("project:", "project: !tag"),
            INPUT.replace("secrets:", "---\nsecrets:"),
            INPUT.replace("API_KEY:", "? API_KEY:"),
            INPUT.replace("API_KEY:", "API_KEY:\n    <<: {}"),
            INPUT.replace("name: test", "name: café"),
            INPUT.replace("name: test", "name: null"),
            INPUT.replace("required: [local]", "required: [local, local]"),
            INPUT.replace("required: [local]", "required: [other]"),
            INPUT.replace("  API_KEY:", "\n  API_KEY:"),
            INPUT.replace(
                "  API_KEY:",
                "  API_KEY:\n    required: [local]\n  API_KEY:",
            ),
        ];
        for case in cases {
            assert_eq!(
                recognize(&case).unwrap_err(),
                "Input is outside the experimental grammar"
            );
        }
    }

    #[test]
    fn limits_input_before_processing() {
        assert!(recognize(&"a".repeat(MAX_INPUT + 1)).is_err());
    }

    #[test]
    fn rejects_more_than_each_structural_limit() {
        let stage = "  local:\n    providers:\n      - type: env_file\n        path: .env.local\n";
        let mut too_many_stages = String::new();
        for i in 0..=MAX_STAGES {
            too_many_stages.push_str(&stage.replace("local:", &format!("stage{i}:")));
        }
        assert!(recognize(
            &INPUT
                .replace(stage, &too_many_stages)
                .replace("[local]", "[stage0]")
        )
        .is_err());
        let provider = "      - type: env_file\n        path: .env.local\n";
        assert!(recognize(&INPUT.replace(provider, &provider.repeat(MAX_PROVIDERS + 1))).is_err());
        let mut many = String::new();
        for i in 0..=MAX_SECRETS {
            many.push_str(&format!("  KEY_{i}:\n    required: [local]\n"));
        }
        assert!(recognize(&INPUT.replace("  API_KEY:\n    required: [local]\n", &many)).is_err());
    }

    #[test]
    fn rejects_extra_root_fields_and_empty_or_duplicate_stages() {
        assert!(recognize(&INPUT.replace("secrets:\n", "unknown: yes\nsecrets:\n")).is_err());
        assert!(recognize(&INPUT.replace(
            "  local:\n    providers:\n      - type: env_file\n        path: .env.local\n",
            ""
        ))
        .is_err());
        let stage = "  local:\n    providers:\n      - type: env_file\n        path: .env.local\n";
        assert!(recognize(&INPUT.replace(stage, &stage.repeat(2))).is_err());
    }
}
