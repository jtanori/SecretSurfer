//! Experimental synthetic-input probe, not a production schema editor.
//! Do not use this to rewrite files: the preliminary construct and insertion
//! checks do not prove complete YAML safety or comment attachment preservation,
//! and the probe performs no file safety checks.

use secretweaver::schema::migration::propose;
use std::collections::HashMap;
use yaml_edit::{lex, validator::Validator, Document, Mapping, Sequence, SyntaxKind};

// A conservative research gate, not a proof that all unsafe constructs or
// parser differences are detected. Never print lexer tokens or source text.
fn reject_unsupported(text: &str) -> Result<(), &'static str> {
    if text.len() > 1_048_576 {
        return Err("source is too large");
    }
    if lex(text).iter().any(|(kind, _)| {
        matches!(
            kind,
            SyntaxKind::ANCHOR
                | SyntaxKind::REFERENCE
                | SyntaxKind::TAG
                | SyntaxKind::DIRECTIVE
                | SyntaxKind::MERGE_KEY
                | SyntaxKind::DOC_START
                | SyntaxKind::DOC_END
                | SyntaxKind::AMPERSAND
                | SyntaxKind::ASTERISK
                | SyntaxKind::EXCLAMATION
                | SyntaxKind::UNTERMINATED_STRING
                | SyntaxKind::ERROR
        )
    }) {
        return Err("unsupported or ambiguous YAML construct");
    }
    Ok(())
}

// Check each mutation is exactly one insertion and did not alter preexisting
// bytes. This says nothing about whether those bytes changed their attachment.
fn require_insert_only(before: &str, after: &str) -> Result<(), &'static str> {
    let inserted = after
        .len()
        .checked_sub(before.len())
        .ok_or("mutation changed existing bytes")?;
    if inserted == 0 {
        return Err("mutation did not insert bytes");
    }
    let prefix = before
        .bytes()
        .zip(after.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    if before.as_bytes()[prefix..] != after.as_bytes()[prefix + inserted..] {
        return Err("mutation changed existing bytes");
    }
    Ok(())
}

/// Build an in-memory candidate only, for evaluating the library's behavior.
/// Error messages are static because user-provided YAML can contain secrets.
pub fn candidate(text: &str) -> Result<String, &'static str> {
    reject_unsupported(text)?;
    let plan = propose(text).map_err(|_| "invalid legacy schema")?;
    // The probe re-renders the tree after every provider edit. Bound this
    // deliberately expensive strategy; it is not a production editor design.
    if plan.providers().len() > 128
        || plan
            .stages()
            .values()
            .map(|stage| stage.routes().len())
            .sum::<usize>()
            > 1024
    {
        return Err("proposal exceeds prototype limits");
    }
    let doc = text.parse::<Document>().map_err(|_| "parse failed")?;
    if !Validator::new().validate(&doc).is_empty() {
        return Err("validator reported a violation");
    }
    if doc.to_string() != text {
        return Err("source round-trip changed bytes");
    }
    let root = doc.as_mapping().ok_or("not a mapping")?;
    let stages = root.get_mapping("stages").ok_or("missing stages")?;
    let mut counts = HashMap::<String, usize>::new();
    for (id, provider) in plan.providers() {
        let index = counts.entry(provider.owner_stage().to_owned()).or_default();
        let node = stages
            .get_mapping(provider.owner_stage())
            .and_then(|s| s.get_sequence("providers"))
            .and_then(|s| s.get(*index))
            .ok_or("missing provider")?;
        let provider_mapping = node.as_mapping().ok_or("provider is not a mapping")?;
        let before = doc.to_string();
        provider_mapping.set("id", id.as_str());
        require_insert_only(&before, &doc.to_string())?;
        *index += 1;
    }
    let routing = Mapping::new();
    routing.set("version", "1");
    let stage_routes = Mapping::new();
    for (stage, data) in plan.stages() {
        let routes = Mapping::new();
        for (key, ids) in data.routes() {
            let destinations = Sequence::new_flow();
            for id in ids {
                destinations.push(id.as_str());
            }
            routes.set(key.as_str(), destinations);
        }
        stage_routes.set(stage.as_str(), routes);
    }
    routing.set("stages", stage_routes);
    let before = doc.to_string();
    root.set("routing", routing);
    let result = doc.to_string();
    require_insert_only(&before, &result)?;
    reject_unsupported(&result)?;
    plan.verify_candidate_semantics(&result)
        .map_err(|_| "candidate semantics differ")?;
    let final_doc = result
        .parse::<Document>()
        .map_err(|_| "candidate parse failed")?;
    if !Validator::new().validate(&final_doc).is_empty() {
        return Err("candidate validator reported a violation");
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = "# header\nversion: \"1\"\nproject: {name: test}\nstages:\n  local:\n    providers:\n      - type: env_file # kind\n        path: '.env.local' # path\nsecrets:\n  API_KEY: {required: [local]}\n# tail\n";
    const FLOW: &str = "# header\nversion: \"1\"\nproject: {name: test}\nstages: {local: {providers: [{type: env_file, path: '.env.local'}]}} # tail\nsecrets: {API_KEY: {required: [local]}}\n";

    #[test]
    fn exact_block_and_flow_mutations_in_synthetic_examples() {
        let routing =
            "routing:\n  version: '1'\n  stages:\n    local:\n      API_KEY: [provider-1]\n";
        let expected = BLOCK.replace(
            "        path: '.env.local' # path\n",
            "        path: '.env.local' # path\n        id: provider-1\n",
        ) + routing;
        assert_eq!(candidate(BLOCK).unwrap(), expected);
        let expected =
            FLOW.replace("path: '.env.local'", "path: '.env.local', id: provider-1") + routing;
        assert_eq!(candidate(FLOW).unwrap(), expected);
    }

    #[test]
    fn crlf_and_absent_final_newline_are_retained_in_samples() {
        let crlf = BLOCK.replace('\n', "\r\n");
        let output = candidate(&crlf).unwrap();
        assert_eq!(output, candidate(BLOCK).unwrap().replace('\n', "\r\n"));
        let no_newline = BLOCK.trim_end_matches('\n');
        let output = candidate(no_newline).unwrap();
        assert_eq!(output, candidate(BLOCK).unwrap().trim_end_matches('\n'));
        assert!(output.contains("# tail\nrouting:"));
    }

    #[test]
    fn inherited_multi_provider_and_quoted_unicode_names_match_plan_semantics() {
        let source = "# synthetic\nversion: '1'\nproject: {name: demo}\nstages:\n  base:\n    providers:\n      - {type: env_file, path: '.env'} # local\n      - {type: github_actions, repository: 'owner/repo'}\n  child: {inherits_from: base, providers: [{type: env_file, path: '.env.child'}]}\nsecrets:\n  'key: café': {required: [child]}\n";
        let output = candidate(source).unwrap();
        assert!(output.contains("provider-1"));
        assert!(output.contains("provider-2"));
        assert!(output.contains("provider-3"));
        assert!(output.contains("# local"));
    }

    #[test]
    fn mixed_line_endings_remain_present_in_sample() {
        let source = BLOCK.replacen("# header\n", "# header\r\n", 1);
        let output = candidate(&source).unwrap();
        assert!(output.starts_with("# header\r\nversion:"));
        assert!(output.contains("# kind\n"));
    }

    #[test]
    fn flow_root_and_block_scalar_keep_their_sampled_text() {
        let flow_root = "{version: '1', project: {name: demo}, stages: {local: {providers: [{type: env_file, path: .env}]}}, secrets: {KEY: {required: [local]}}}\n";
        let output = candidate(flow_root).unwrap();
        assert!(output.contains("id: provider-1"));
        assert!(output.contains("routing:"));
        let scalar = BLOCK.replace(
            "project: {name: test}\n",
            "project:\n  name: test\n  description: |\n    synthetic text\n    second line\n",
        );
        let output = candidate(&scalar).unwrap();
        assert!(output.contains("description: |\n    synthetic text\n    second line\n"));
    }

    #[test]
    fn duplicate_keys_are_reported_and_multiple_documents_are_rejected() {
        let duplicate = "stages: {}\nstages: {}\n".parse::<Document>().unwrap();
        assert!(!Validator::new().validate(&duplicate).is_empty());
        assert!("---\na: 1\n---\nb: 2\n".parse::<Document>().is_err());
    }

    #[test]
    fn preliminary_gate_refuses_constructs_without_echoing_contents() {
        for text in [
            "a: &anchor value\n",
            "a: *anchor\n",
            "<<: {a: 1}\n",
            "a: !custom synthetic-private-value\n",
            "a: !!str value\n",
            "%YAML 1.2\n---\na: 1\n",
            "---\na: 1\n---\nb: 2\n",
            "a: 1\n...\n",
            "a: \"unterminated synthetic-private-value\n",
        ] {
            let error = reject_unsupported(text).unwrap_err();
            assert!(!error.contains("synthetic-private-value"));
        }
        assert!(reject_unsupported(&" ".repeat(1_048_577)).is_err());
    }

    #[test]
    fn indicators_in_comments_quoted_strings_and_block_scalars_are_not_constructs() {
        let text = "# &anchor *alias !tag <<\na: '&anchor *alias !tag <<'\nb: \"&anchor *alias !tag <<\"\nc: |\n  &anchor *alias !tag <<\n";
        reject_unsupported(text).unwrap();
    }

    #[test]
    fn insertion_check_detects_changes_deletions_and_zero_length_mutations() {
        assert!(require_insert_only("abc", "aXYZbc").is_ok());
        assert!(require_insert_only("café", "café! ").is_ok());
        assert!(require_insert_only("abc", "abc").is_err());
        assert!(require_insert_only("abc", "ac").is_err());
        assert!(require_insert_only("abc", "aXYd").is_err());
        assert!(require_insert_only("abc", "XabYc").is_err());
        // Pure insertion can change an existing comment's meaning or attachment.
        assert!(require_insert_only("# note\nkey: x\n", "# note changed\nkey: x\n").is_ok());
    }

    #[test]
    fn oversized_proposal_is_refused_before_mutation() {
        let providers = "      - {type: env_file, path: .env}\n".repeat(129);
        let source = format!("version: '1'\nproject: {{name: test}}\nstages:\n  local:\n    providers:\n{providers}secrets:\n  KEY: {{required: [local]}}\n");
        assert_eq!(
            candidate(&source).unwrap_err(),
            "proposal exceeds prototype limits"
        );
    }

    #[test]
    fn anchors_are_accepted_by_upstream_and_need_a_separate_refusal_gate() {
        let source = BLOCK.replace("stages:\n", "stages: &anchor\n");
        let doc = source.parse::<Document>().unwrap();
        assert!(Validator::new().validate(&doc).is_empty());
        assert_eq!(doc.to_string(), source);
        assert_eq!(
            candidate(&source).unwrap_err(),
            "unsupported or ambiguous YAML construct"
        );
        // The independent gate refuses this even though upstream accepts it.
    }
}
