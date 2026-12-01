//! Restricted whole-input grammar experiment; not a production YAML gate.
use std::collections::HashSet;

pub const MAX_INPUT: usize = 64 * 1024;
const MAX_STAGES: usize = 16;
const MAX_PROVIDERS: usize = 64;
const MAX_SECRETS: usize = 64;
const ERR: &str = "Input is outside the experimental grammar";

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
    pub newline: &'static str,
}

fn identifier(s: &str, upper: bool) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && (if upper {
            b[0].is_ascii_uppercase()
        } else {
            b[0].is_ascii_lowercase()
        })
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

// No escape sequences, tabs, controls, line wrapping or non-ASCII in scalars.
// YAML syntax indicators are only allowed inside a complete quoted scalar.
fn scalar(s: &str) -> bool {
    if s.len() > 1024 || s.is_empty() {
        return false;
    }
    if let Some(inner) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return inner
            .bytes()
            .all(|c| (b' '..=b'~').contains(&c) && c != b'"' && c != b'\\');
    }
    s.bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"._/-".contains(&c))
}
fn name_value(s: &str) -> bool {
    let value = s
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(s);
    identifier(value, false)
}
fn list(s: &str) -> bool {
    let Some(contents) = s.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return false;
    };
    !contents.is_empty()
        && contents
            .split(", ")
            .all(|item| identifier(item, false) || identifier(item, true))
}
fn stages_list(s: &str, stages: &HashSet<&str>) -> bool {
    if !list(s) {
        return false;
    }
    let contents = &s[1..s.len() - 1];
    let mut seen = HashSet::new();
    contents
        .split(", ")
        .all(|item| stages.contains(item) && seen.insert(item))
}

// Each nonempty non-header line must be consumed by the grammar. Blank lines
// are inert only because all comments after the header are rejected. Offsets
// are original-byte end positions including the complete line ending.
struct Cursor<'a> {
    lines: Vec<(&'a str, usize)>,
    pos: usize,
}
impl<'a> Cursor<'a> {
    fn peek(&mut self) -> Option<&'a str> {
        while self
            .lines
            .get(self.pos)
            .is_some_and(|(line, _)| line.is_empty())
        {
            self.pos += 1;
        }
        self.lines.get(self.pos).map(|(line, _)| *line)
    }
    fn take(&mut self) -> Result<(&'a str, usize), &'static str> {
        self.peek().ok_or(ERR)?;
        let result = self.lines[self.pos];
        self.pos += 1;
        Ok(result)
    }
    fn expect(&mut self, text: &str) -> Result<(), &'static str> {
        if self.take()?.0 == text {
            Ok(())
        } else {
            Err(ERR)
        }
    }
}
fn field<'a>(s: &'a str, spaces: usize) -> Result<(&'a str, &'a str), &'static str> {
    let s = s.strip_prefix(&" ".repeat(spaces)).ok_or(ERR)?;
    let (key, value) = s.split_once(':').ok_or(ERR)?;
    if !identifier(key, false) {
        return Err(ERR);
    }
    if value.is_empty() {
        return Ok((key, ""));
    }
    Ok((key, value.strip_prefix(' ').ok_or(ERR)?))
}
fn unique<'a>(set: &mut HashSet<&'a str>, name: &'a str) -> Result<(), &'static str> {
    if set.insert(name) {
        Ok(())
    } else {
        Err(ERR)
    }
}

pub fn recognize(source: &str) -> Result<Layout, &'static str> {
    if source.len() > MAX_INPUT || !source.ends_with('\n') {
        return Err(ERR);
    }
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut lines = Vec::new();
    let mut offset = 0;
    let mut header = true;
    for full in source.split_inclusive('\n') {
        offset += full.len();
        let line = full.strip_suffix(newline).ok_or(ERR)?;
        if line.contains('\r')
            || line
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}'))
        {
            return Err(ERR);
        }
        // Only a contiguous file-header comment block, before the version.
        // No trailing or interspersed comments, even if preceded by blank lines.
        if header && (line.is_empty() || line.starts_with('#')) {
            continue;
        }
        header = false;
        if !line.is_ascii() || line.starts_with('#') {
            return Err(ERR);
        }
        lines.push((line, offset));
    }
    let mut c = Cursor { lines, pos: 0 };
    c.expect("version: \"1\"")?;
    c.expect("project:")?;
    let mut project_fields = HashSet::new();
    while c.peek() != Some("stages:") {
        let (key, value) = field(c.take()?.0, 2)?;
        unique(&mut project_fields, key)?;
        match key {
            "name" if name_value(value) => (),
            "description" if scalar(value) => (),
            _ => return Err(ERR),
        }
    }
    if !project_fields.contains("name") {
        return Err(ERR);
    }
    c.expect("stages:")?;
    let mut stages = Vec::new();
    let mut stage_set = HashSet::new();
    let mut providers = Vec::new();
    while c.peek() != Some("secrets:") {
        let stage = c
            .take()?
            .0
            .strip_prefix("  ")
            .and_then(|s| s.strip_suffix(':'))
            .filter(|s| identifier(s, false))
            .ok_or(ERR)?;
        if stages.len() >= MAX_STAGES {
            return Err(ERR);
        }
        unique(&mut stage_set, stage)?;
        stages.push(stage.to_owned());
        let mut seen = HashSet::new();
        loop {
            let Some(line) = c.peek() else {
                return Err(ERR);
            };
            if !line.starts_with("    ") {
                break;
            }
            let (key, value) = field(c.take()?.0, 4)?;
            unique(&mut seen, key)?;
            match key {
                "description" if scalar(value) => (),
                "providers" if value.is_empty() => {
                    let before = providers.len();
                    while c.peek() == Some("      - type: env_file") {
                        c.take()?;
                        let (line, offset) = c.take()?;
                        let path = line.strip_prefix("        path: ").ok_or(ERR)?;
                        let raw_path = path
                            .strip_prefix('"')
                            .and_then(|s| s.strip_suffix('"'))
                            .unwrap_or(path);
                        if !raw_path.starts_with(".env")
                            || raw_path.len() > 128
                            || !raw_path
                                .bytes()
                                .all(|x| x.is_ascii_alphanumeric() || b"._/-".contains(&x))
                            || providers.len() >= MAX_PROVIDERS
                        {
                            return Err(ERR);
                        }
                        providers.push(ProviderSite {
                            stage: stage.to_owned(),
                            offset,
                        });
                    }
                    if providers.len() == before {
                        return Err(ERR);
                    }
                }
                _ => return Err(ERR),
            }
        }
        if !seen.contains("providers") {
            return Err(ERR);
        }
    }
    if stages.is_empty() {
        return Err(ERR);
    }
    c.expect("secrets:")?;
    let mut secrets = Vec::new();
    let mut secret_set = HashSet::new();
    while let Some(line) = c.peek() {
        if line == "groups:" {
            break;
        }
        let key = c
            .take()?
            .0
            .strip_prefix("  ")
            .and_then(|s| s.strip_suffix(':'))
            .filter(|s| identifier(s, true))
            .ok_or(ERR)?;
        if secrets.len() >= MAX_SECRETS {
            return Err(ERR);
        }
        unique(&mut secret_set, key)?;
        secrets.push(key.to_owned());
        let mut seen = HashSet::new();
        while c.peek().is_some_and(|s| s.starts_with("    ")) {
            let (field_name, value) = field(c.take()?.0, 4)?;
            unique(&mut seen, field_name)?;
            match field_name {
                "description" | "format" | "pattern" | "example" | "sensitive" | "min_length"
                | "max_length"
                    if scalar(value) =>
                {
                    ()
                }
                "required" | "optional" if stages_list(value, &stage_set) => (),
                "tags" | "enum_values" | "depends_on" if list(value) => (),
                "default" | "generate" if value.is_empty() => {
                    let mut nested = HashSet::new();
                    while c.peek().is_some_and(|s| s.starts_with("      ")) {
                        let (key, value) = field(c.take()?.0, 6)?;
                        unique(&mut nested, key)?;
                        if !scalar(value)
                            || (field_name == "default" && !stage_set.contains(key))
                            || (field_name == "generate"
                                && !["type", "length", "charset"].contains(&key))
                        {
                            return Err(ERR);
                        }
                    }
                    if nested.is_empty() {
                        return Err(ERR);
                    }
                }
                _ => return Err(ERR),
            }
        }
        if !seen.contains("required") {
            return Err(ERR);
        }
    }
    if secrets.is_empty() {
        return Err(ERR);
    }
    if c.peek() == Some("groups:") {
        c.take()?;
        let mut groups = HashSet::new();
        while c.peek().is_some() {
            let group = c
                .take()?
                .0
                .strip_prefix("  ")
                .and_then(|s| s.strip_suffix(':'))
                .filter(|s| identifier(s, false))
                .ok_or(ERR)?;
            if groups.len() >= MAX_SECRETS {
                return Err(ERR);
            }
            unique(&mut groups, group)?;
            let mut seen = HashSet::new();
            while c.peek().is_some_and(|s| s.starts_with("    ")) {
                let (key, value) = field(c.take()?.0, 4)?;
                unique(&mut seen, key)?;
                match key {
                    "description" if scalar(value) => (),
                    "secrets" if list(value) => (),
                    _ => return Err(ERR),
                }
            }
            if !seen.contains("secrets") {
                return Err(ERR);
            }
        }
        if groups.is_empty() {
            return Err(ERR);
        }
    }
    if c.peek().is_some() {
        return Err(ERR);
    }
    Ok(Layout {
        stages,
        secrets,
        providers,
        newline,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const INPUT: &str = "version: \"1\"\nproject:\n  name: test\nstages:\n  local:\n    providers:\n      - type: env_file\n        path: .env.local\nsecrets:\n  API_KEY:\n    required: [local]\n";
    #[test]
    fn boundaries_and_line_endings() {
        let result = recognize(INPUT).unwrap();
        assert_eq!(result.newline, "\n");
        assert_eq!(
            &INPUT[..result.providers[0].offset],
            INPUT.split_once("secrets:").unwrap().0
        );
        let crlf = INPUT.replace('\n', "\r\n");
        let result = recognize(&crlf).unwrap();
        assert_eq!(result.newline, "\r\n");
        assert_eq!(
            &crlf[..result.providers[0].offset],
            crlf.split_once("secrets:").unwrap().0
        );
    }
    #[test]
    fn refuses_unsupported_constructs_and_ambiguous_comments() {
        let cases = [
            INPUT.replace("project:", "# comment\nproject:"),
            INPUT.replace("path: .env.local", "path: .env.local # comment"),
            INPUT.replace(
                "path: .env.local\n",
                "path: .env.local\n        # attached?\n",
            ),
            INPUT.replace("secrets:", "# next?\nsecrets:"),
            format!("{INPUT}# tail\n"),
            INPUT.replacen('\n', "\r\n", 1),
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
            INPUT.replace("required: [local]", "required: [unknown]"),
            INPUT.replace(
                "  API_KEY:",
                "  API_KEY:\n    required: [local]\n  API_KEY:",
            ),
            INPUT.replace(".env.local", "\".env.local\\\" # x\""),
            INPUT.replace("path: .env.local", "path: >-\n          .env.local"),
            INPUT.replace("secrets:", "unknown: yes\nsecrets:"),
            INPUT.replace("  local:\n", "  local:\n    inherits_from: local\n"),
        ];
        for case in cases {
            assert_eq!(recognize(&case).unwrap_err(), ERR);
        }
    }
    #[test]
    fn permits_only_top_header_and_blank_lines() {
        assert!(recognize(&format!(
            "# a header — ok\n# another\n\n{}",
            INPUT.replace("project:\n", "project:\n\n")
        ))
        .is_ok());
        assert!(recognize(&INPUT.replace("project:", "# not header\nproject:")).is_err());
    }
    #[test]
    fn repository_example_is_in_the_restricted_grammar() {
        // Git may check this text fixture out as CRLF on Windows; make the
        // fixture's intended LF form explicit before testing both variants.
        let source =
            include_str!("../../../../examples/secretweaver.example.yaml").replace("\r\n", "\n");
        let layout = recognize(&source).unwrap();
        assert_eq!(layout.providers.len(), 3);
        assert_eq!(layout.stages.len(), 3);
        assert_eq!(layout.secrets.len(), 8);
        assert_eq!(
            recognize(&source.replace('\n', "\r\n")).unwrap().newline,
            "\r\n"
        );
    }
    #[test]
    fn limits_input_before_processing() {
        assert!(recognize(&"a".repeat(MAX_INPUT + 1)).is_err());
    }
    #[test]
    fn rejects_more_than_structural_limits() {
        let stage = "  local:\n    providers:\n      - type: env_file\n        path: .env.local\n";
        let many: String = (0..=MAX_STAGES)
            .map(|i| stage.replace("local:", &format!("stage{i}:")))
            .collect();
        assert!(recognize(&INPUT.replace(stage, &many)).is_err());
        let provider = "      - type: env_file\n        path: .env.local\n";
        assert!(recognize(&INPUT.replace(provider, &provider.repeat(MAX_PROVIDERS + 1))).is_err());
        let many: String = (0..=MAX_SECRETS)
            .map(|i| format!("  KEY_{i}:\n    required: [local]\n"))
            .collect();
        assert!(recognize(&INPUT.replace("  API_KEY:\n    required: [local]\n", &many)).is_err());
    }
}
