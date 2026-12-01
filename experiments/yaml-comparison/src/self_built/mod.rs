//! In-memory prototype only. It has no file or provider interface.
mod grammar;

use secretweaver::schema::migration::{MigrationInsertion, MigrationPlan};

const MAX_OUTPUT: usize = 1024 * 1024;
const ERR: &str = "Experimental migration refused";

// Return a proposal only after checking the exact source, the complete narrow
// grammar and the project's semantic and insertion witness validators. Those
// validators share serde_yaml; this is not independent parser evidence.
pub fn candidate(source: &str, plan: &MigrationPlan) -> Result<String, &'static str> {
    if !plan.source_matches(source) {
        return Err(ERR);
    }
    let layout = grammar::recognize(source).map_err(|_| ERR)?;
    if layout.providers.len() != plan.providers().len()
        || layout.stages.len() != plan.stages().len()
    {
        return Err(ERR);
    }
    let mut edits: Vec<(usize, String)> = Vec::new();
    for (site, (id, provider)) in layout.providers.iter().zip(plan.providers()) {
        let digits = id.strip_prefix("provider-").ok_or(ERR)?;
        if digits.is_empty()
            || !digits.bytes().all(|b| b.is_ascii_digit())
            || site.stage != provider.owner_stage()
        {
            return Err(ERR);
        }
        edits.push((site.offset, format!("        id: {id}{}", layout.newline)));
    }
    let eol = layout.newline;
    let mut routing = format!("routing:{eol}  version: \"1\"{eol}  stages:{eol}");
    for stage in &layout.stages {
        let data = plan.stages().get(stage).ok_or(ERR)?;
        if data.routes().len() != layout.secrets.len() {
            return Err(ERR);
        }
        routing.push_str(&format!("    {stage}:{eol}"));
        for key in &layout.secrets {
            let ids = data.routes().get(key).ok_or(ERR)?;
            if ids.len() > layout.providers.len()
                || ids.iter().any(|id| !plan.providers().contains_key(id))
            {
                return Err(ERR);
            }
            routing.push_str(&format!("      {key}: [{}]{eol}", ids.join(", ")));
            if routing.len() > MAX_OUTPUT {
                return Err(ERR);
            }
        }
    }
    edits.push((source.len(), routing));
    let mut output = String::new();
    let mut previous = 0;
    for (offset, text) in &edits {
        if *offset < previous || !source.is_char_boundary(*offset) {
            return Err(ERR);
        }
        let end = output
            .len()
            .checked_add(offset - previous)
            .and_then(|v| v.checked_add(text.len()))
            .ok_or(ERR)?;
        if end > MAX_OUTPUT {
            return Err(ERR);
        }
        output.push_str(&source[previous..*offset]);
        output.push_str(text);
        previous = *offset;
    }
    output.push_str(&source[previous..]);
    if output.len() > MAX_OUTPUT {
        return Err(ERR);
    }
    let witness: Vec<_> = edits
        .iter()
        .map(|(offset, text)| MigrationInsertion::new(*offset, text))
        .collect();
    plan.verify_candidate_insertions(&output, &witness)
        .map_err(|_| ERR)?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use secretweaver::schema::migration::propose;
    const SIMPLE: &str = "version: \"1\"\nproject:\n  name: test\nstages:\n  local:\n    providers:\n      - type: env_file\n        path: .env.local\nsecrets:\n  API_KEY:\n    required: [local]\n";
    const MULTI: &str = "version: \"1\"\nproject:\n  name: test\nstages:\n  local:\n    providers:\n      - type: env_file\n        path: .env.local\n      - type: env_file\n        path: .env.extra\n  staging:\n    providers:\n      - type: env_file\n        path: .env.staging\nsecrets:\n  API_KEY:\n    required: [local, staging]\n  OTHER_KEY:\n    required: [staging]\n";

    // Checkout settings may change fixture newlines. Normalize the *test
    // fixture only* before explicitly constructing and checking LF/CRLF cases.
    fn example_lf() -> String {
        include_str!("../../../../examples/secretweaver.example.yaml").replace("\r\n", "\n")
    }
    fn expected_lf() -> String {
        include_str!("fixtures/example-expected.yaml").replace("\r\n", "\n")
    }
    #[test]
    fn simple_result_is_exact() {
        let plan = propose(SIMPLE).unwrap();
        let output = candidate(SIMPLE, &plan).unwrap();
        assert_eq!(output, "version: \"1\"\nproject:\n  name: test\nstages:\n  local:\n    providers:\n      - type: env_file\n        path: .env.local\n        id: provider-1\nsecrets:\n  API_KEY:\n    required: [local]\nrouting:\n  version: \"1\"\n  stages:\n    local:\n      API_KEY: [provider-1]\n");
    }
    #[test]
    fn multiple_providers_and_narrowed_routes_are_bound_to_plan() {
        let mut plan = propose(MULTI).unwrap();
        plan.select_destinations("local", "API_KEY", &["provider-2".to_owned()])
            .unwrap();
        plan.select_destinations("staging", "OTHER_KEY", &[])
            .unwrap();
        let output = candidate(MULTI, &plan).unwrap();
        assert!(output.contains("      API_KEY: [provider-2]\n"));
        assert!(output.contains("      OTHER_KEY: []\n"));
        assert!(output.contains("        id: provider-3\n"));
        plan.verify_candidate_semantics(&output).unwrap();
    }
    #[test]
    fn stale_or_unrecognized_source_is_refused_without_echo() {
        let plan = propose(SIMPLE).unwrap();
        assert_eq!(
            candidate(&SIMPLE.replace(".env.local", ".env.other"), &plan).unwrap_err(),
            ERR
        );
        let source = SIMPLE.replace("project:", "# private marker\nproject:");
        let plan = propose(&source).unwrap();
        assert_eq!(candidate(&source, &plan).unwrap_err(), ERR);
    }
    #[test]
    fn example_matches_complete_golden_output_and_independent_parser() {
        use serde_json::{json, Value};
        let source = example_lf();
        let plan = propose(&source).unwrap();
        let output = candidate(&source, &plan).unwrap();
        assert_eq!(output, expected_lf());
        // A second parser is used only for this bounded synthetic test, not by
        // the editor. It supplements rather than replaces a parser review.
        let mut expected: Value = saneyaml::from_str(&source).unwrap();
        let mut routes = serde_json::Map::new();
        for (id, provider) in plan.providers() {
            let list = expected["stages"][provider.owner_stage()]["providers"]
                .as_array_mut()
                .unwrap();
            let slot = list
                .iter_mut()
                .find(|item| item.get("id").is_none())
                .unwrap();
            slot["id"] = json!(id);
        }
        for (stage, stage_plan) in plan.stages() {
            let mut keys = serde_json::Map::new();
            for (key, ids) in stage_plan.routes() {
                keys.insert(key.clone(), json!(ids));
            }
            routes.insert(stage.clone(), Value::Object(keys));
        }
        expected["routing"] = json!({"version":"1", "stages": routes});
        let actual: Value = saneyaml::from_str(&output).unwrap();
        assert_eq!(actual, expected);
    }

    #[test]
    fn repository_example_preserves_uniform_crlf_and_rejects_mixed_endings() {
        let lf = example_lf();
        let crlf = lf.replace('\n', "\r\n");
        let plan = propose(&crlf).unwrap();
        assert_eq!(
            candidate(&crlf, &plan).unwrap(),
            expected_lf().replace('\n', "\r\n")
        );
        let mixed = crlf.replacen("\r\n", "\n", 1);
        assert!(grammar::recognize(&mixed).is_err());
    }

    #[test]
    fn example_variants_refuse_comments_near_edit_sites_and_unknown_yaml() {
        let src = example_lf();
        let cases = [
            src.replace(
                "        path: \".env.local\"\n",
                "        path: \".env.local\" # comment\n",
            ),
            src.replace(
                "        path: \".env.local\"\n",
                "        path: \".env.local\"\n        # comment about provider?\n",
            ),
            format!("{src}# trailing comment\n"),
            src.replace("groups:\n", "# group note\ngroups:\n"),
            src.replace("  local:\n", "  local: &alias\n"),
            src.replace(
                "  DATABASE_URL:\n",
                "  DATABASE_URL:\n    unsupported: value\n",
            ),
            src.replace("  name: \"my-saas-app\"", "  name: \"bad\\\" # injection\""),
        ];
        for case in cases {
            assert_ne!(case, src, "fixture mutation did not take effect");
            assert!(grammar::recognize(&case).is_err());
        }
    }

    #[test]
    fn small_synthetic_coverage_corpus() {
        let sample = example_lf();
        // Curated fixed cases, not a representative real-world refusal rate.
        let cases = [
            ("simple", SIMPLE.to_owned(), true),
            ("multi", MULTI.to_owned(), true),
            ("example", sample.to_owned(), true),
            ("example-crlf", sample.replace('\n', "\r\n"), true),
            (
                "blank-lines",
                SIMPLE.replace("project:\n", "project:\n\n"),
                true,
            ),
            (
                "header-comment",
                format!("# synthetic header\n{SIMPLE}"),
                true,
            ),
            (
                "inline-comment",
                SIMPLE.replace("path: .env.local", "path: .env.local # comment"),
                false,
            ),
            (
                "adjacent-comment",
                SIMPLE.replace("secrets:", "# ambiguous\nsecrets:"),
                false,
            ),
            ("trailing-comment", format!("{SIMPLE}# tail\n"), false),
            ("anchor", SIMPLE.replace("local:", "local: &anchor"), false),
            ("mixed-endings", SIMPLE.replacen('\n', "\r\n", 1), false),
            (
                "flow-root",
                SIMPLE.replace("project:\n  name: test", "project: {name: test}"),
                false,
            ),
            (
                "unknown-field",
                SIMPLE.replace("project:", "unknown: yes\nproject:"),
                false,
            ),
            (
                "unicode-scalar",
                SIMPLE.replace("name: test", "name: café"),
                false,
            ),
        ];
        let mut accepted = 0;
        for (label, source, expected) in cases {
            let result = grammar::recognize(&source).is_ok();
            assert_eq!(result, expected, "synthetic case: {label}");
            if result {
                let plan = propose(&source).expect("accepted fixture must have a valid plan");
                let result =
                    candidate(&source, &plan).expect("accepted fixture must produce a proposal");
                assert!(plan.verify_candidate_semantics(&result).is_ok());
                accepted += 1;
            }
        }
        assert_eq!(accepted, 6); // 6 accepted, 8 refused; not a population estimate.
    }

    #[test]
    fn one_byte_mutations_are_verified_or_refused() {
        // Synthetic mutation corpus, not an exhaustive fuzz test. Refusal is
        // allowed at each gate; every returned candidate must verify.
        let (mut refused, mut candidates) = (0usize, 0usize);
        for i in 0..SIMPLE.len() {
            for replacement in [b'#', b' ', b'\n', b':', b'&', b'X'] {
                let mut bytes = SIMPLE.as_bytes().to_vec();
                bytes[i] = replacement;
                let input = String::from_utf8(bytes).unwrap();
                let result = grammar::recognize(&input)
                    .ok()
                    .and_then(|_| propose(&input).ok())
                    .and_then(|plan| candidate(&input, &plan).ok().map(|out| (plan, out)));
                if let Some((plan, out)) = result {
                    assert!(plan.verify_candidate_semantics(&out).is_ok());
                    assert!(plan.source_matches(&input));
                    candidates += 1;
                } else {
                    refused += 1;
                }
            }
        }
        assert!(refused > 0 && candidates > 0);
    }
}
