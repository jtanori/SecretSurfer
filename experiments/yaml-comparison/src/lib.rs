//! Research-only, synthetic in-memory editor comparison. Not a schema writer.

#[cfg(test)]
mod self_built;
#[cfg(test)]
mod differential;

#[cfg(test)]
mod tests {
    use saneyaml::{ConfigPath, PathSegment};
    use secretweaver::schema::migration::propose;
    use serde_json::json;

    const BLOCK: &str = "# header\nversion: \"1\"\nproject: {name: test}\nstages:\n  local:\n    providers:\n      - type: env_file # kind\n        path: '.env.local' # path\nsecrets:\n  API_KEY: {required: [local]}\n";
    const FLOW: &str = "# header\nversion: \"1\"\nproject: {name: test}\nstages: {local: {providers: [{type: env_file, path: '.env.local'}]}} # tail\nsecrets: {API_KEY: {required: [local]}}\n";

    // Deliberately one fixed synthetic schema and one route, not a general
    // algorithm. The independent semantic verifier checks our intended result.
    fn saneyaml_candidate(source: &str) -> Result<String, String> {
        let plan = propose(source).map_err(|_| "legacy parse failed")?;
        let mut edit = saneyaml::edit(source).map_err(|_| "edit parse failed")?;
        let before_provider = edit.as_source().to_owned();
        edit.insert(
            ConfigPath::new([
                PathSegment::from("stages"),
                PathSegment::from("local"),
                PathSegment::from("providers"),
                PathSegment::from(0usize),
            ]),
            "id",
            "provider-1",
        )
        .map_err(|_| "provider insertion failed")?;
        require_single_insertion(&before_provider, edit.as_source())?;
        let before_routing = edit.as_source().to_owned();
        edit.insert(
            ConfigPath::root(),
            "routing",
            json!({"version": "1", "stages": {"local": {"API_KEY": ["provider-1"]}}}),
        )
        .map_err(|_| "routing insertion failed")?;
        require_single_insertion(&before_routing, edit.as_source())?;
        let candidate = edit.finish().map_err(|_| "finish failed")?;
        plan.verify_candidate_semantics(&candidate)
            .map_err(|_| "candidate semantics differ")?;
        Ok(candidate)
    }

    // An insertion-only check on each operation, not a comment safety proof
    // or a substitute for the original-offset witness used by the other probe.
    fn require_single_insertion(before: &str, after: &str) -> Result<(), String> {
        let inserted = after
            .len()
            .checked_sub(before.len())
            .ok_or("removed bytes")?;
        if inserted == 0 {
            return Err("did not insert bytes".into());
        }
        let prefix = before
            .bytes()
            .zip(after.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        if before.as_bytes()[prefix..] != after.as_bytes()[prefix + inserted..] {
            return Err("changed original bytes".into());
        }
        Ok(())
    }

    #[test]
    fn saneyaml_produces_semantically_correct_synthetic_block_and_flow_candidates() {
        for src in [BLOCK, FLOW] {
            let candidate = saneyaml_candidate(src).expect("synthetic candidate should parse");
            assert!(candidate.contains("provider-1"));
            assert!(candidate.contains("# header"));
        }
    }

    #[test]
    fn saneyaml_crlf_and_no_final_newline_are_observed() {
        let source = BLOCK.replace('\n', "\r\n");
        let out = saneyaml_candidate(&source).unwrap();
        assert!(!out.replace("\r\n", "").contains('\n'), "introduced LF");
        let source = BLOCK.trim_end_matches('\n');
        let out = saneyaml_candidate(source).unwrap();
        assert!(out.contains("routing"));
    }

    #[test]
    fn astral_editable_normalizes_crlf_in_version_0_0_3() {
        let source = "key: value\r\n";
        let parsed = astral_yaml_serde::EditableYaml::parse(source).unwrap();
        assert_ne!(parsed.source(), source);
        assert_eq!(parsed.source(), "key: value\n");
    }

    #[test]
    fn yaml_edit_research_gate_refuses_unsafe_comment_fixture() {
        let source = format!("{}# tail\n", BLOCK);
        assert!(secretweaver_yaml_edit_probe::candidate(&source).is_err());
    }

    #[test]
    fn saneyaml_tail_comment_position_requires_independent_review() {
        let source = format!("{}# tail\n", BLOCK);
        let out = saneyaml_candidate(&source).unwrap();
        // Keeping comment bytes is not proof of their attachment. This asserts
        // observable position, not that the mutation is safe for production.
        assert!(out.contains("# tail\n"));
        let comment = out.find("# tail").unwrap();
        let routing = out.find("routing:").unwrap();
        println!("Synthetic tail candidate:\n{out}");
        // Upstream 0.3.1 currently puts the new routing block *before* the
        // old trailing comment. The comment can consequently appear attached
        // to the newly inserted block; semantic equality does not detect this.
        assert!(
            routing < comment,
            "tail placement changed; re-review this case"
        );
        let expected = "# header\nversion: \"1\"\nproject: {name: test}\nstages:\n  local:\n    providers:\n      - type: env_file # kind\n        path: '.env.local' # path\n        id: provider-1\nsecrets:\n  API_KEY: {required: [local]}\nrouting:\n  stages:\n    local:\n      API_KEY:\n        - provider-1\n  version: \"1\"\n# tail\n";
        assert_eq!(out, expected);
    }

    #[test]
    fn saneyaml_accepts_anchors_without_project_specific_refusal_gate() {
        let source = BLOCK.replace("project: {name: test}", "project: &p {name: test}");
        assert!(saneyaml::edit(&source).is_ok());
        assert!(secretweaver_yaml_edit_probe::candidate(&source).is_err());
        // This is an API behavior observation, not a vulnerability finding.
        // Neither parser acceptance nor a semantic match authorizes a write.
    }
}
