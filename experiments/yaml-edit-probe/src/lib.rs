//! Experimental synthetic-input probe, not a production schema editor.
//! Do not use this to rewrite files: the preliminary construct and insertion
//! checks do not prove complete YAML safety or comment attachment preservation,
//! and the probe performs no file safety checks.

use secretweaver::schema::migration::{propose, MigrationInsertion, MigrationPlan};
use std::collections::HashMap;
use yaml_edit::{lex, validator::Validator, Document, Mapping, Sequence, SyntaxKind};

// Coarse byte-level limits run before either YAML lexer or parser. They are
// deliberately conservative: brackets inside strings and comments count too.
// These limits reduce some inputs to the parsers; they do not prove bounded
// stack, CPU, memory, or safe handling of untrusted YAML.
fn preflight(text: &str) -> Result<(), &'static str> {
    const MAX_BYTES: usize = 1_048_576;
    const MAX_LINE_BYTES: usize = 16_384;
    const MAX_INDENT_BYTES: usize = 128;
    const MAX_FLOW_OPENERS: usize = 4_096;
    if text.len() > MAX_BYTES {
        return Err("source is too large");
    }
    let mut line_bytes = 0usize;
    let mut indentation = 0usize;
    let mut in_indent = true;
    let mut openers = 0usize;
    for byte in text.bytes() {
        if (byte < 0x20 && !matches!(byte, b'\n' | b'\r' | b'\t')) || byte == 0x7f {
            return Err("unsupported control character");
        }
        if byte == b'\n' {
            line_bytes = 0;
            indentation = 0;
            in_indent = true;
            continue;
        }
        line_bytes += 1;
        if line_bytes > MAX_LINE_BYTES {
            return Err("line exceeds prototype limits");
        }
        if in_indent {
            if matches!(byte, b' ' | b'\t') {
                indentation += 1;
                if indentation > MAX_INDENT_BYTES {
                    return Err("indentation exceeds prototype limits");
                }
            } else {
                in_indent = false;
            }
        }
        if matches!(byte, b'[' | b'{') {
            openers += 1;
            if openers > MAX_FLOW_OPENERS {
                return Err("flow markers exceed prototype limits");
            }
        }
    }
    Ok(())
}

// A conservative research gate, not a proof that all unsafe constructs or
// parser differences are detected. Never print lexer tokens or source text.
fn reject_unsupported(text: &str) -> Result<(), &'static str> {
    preflight(text)?;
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
// bytes. Return its byte offset so the comment-adjacency gate can inspect it.
fn insertion_offset(before: &str, after: &str) -> Result<usize, &'static str> {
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
    Ok(prefix)
}

// Conservatively refuse insertions within, on the same line as, or separated
// only by whitespace from a standalone comment. This does not prove comment
// association for all YAML and is research-only. It relies on lexer coverage,
// which is checked before offsets are used; never expose token contents.
fn reject_comment_adjacent(before: &str, offset: usize) -> Result<(), &'static str> {
    let tokens = lex(before);
    let mut position = 0usize;
    for (kind, token) in tokens {
        let end = position
            .checked_add(token.len())
            .ok_or("unsafe comment placement")?;
        if end > before.len() || before.get(position..end) != Some(token) {
            return Err("unsafe comment placement");
        }
        if kind == SyntaxKind::COMMENT {
            let line_start = before[..position].rfind('\n').map_or(0, |i| i + 1);
            let standalone = before[line_start..position].trim().is_empty();
            let near = if offset < position {
                let gap = &before[offset..position];
                gap.trim().is_empty() && (standalone || !gap.contains('\n'))
            } else if offset <= end {
                true
            } else {
                let gap = &before[end..offset];
                gap.trim().is_empty() && (standalone || !gap.contains('\n'))
            };
            if near {
                return Err("comment attachment may change");
            }
        }
        position = end;
    }
    if position != before.len() {
        return Err("unsafe comment placement");
    }
    Ok(())
}

fn require_safe_insertion(before: &str, after: &str) -> Result<usize, &'static str> {
    let offset = insertion_offset(before, after)?;
    // Difference offsets are bytes: reject an ambiguous split inside UTF-8.
    if !before.is_char_boundary(offset) {
        return Err("unsafe insertion boundary");
    }
    reject_comment_adjacent(before, offset)?;
    Ok(offset)
}

// Research-only journal: coordinates are always in the original snapshot,
// not the evolving document. Insertions touching a prior insertion are
// refused because their projection is ambiguous. Reconstruct before and after
// each step, then hand the final witness to the independent verifier.
struct RecordedInsertion {
    offset: usize,
    text: String,
}

#[derive(Default)]
struct InsertionJournal {
    edits: Vec<RecordedInsertion>,
}

impl InsertionJournal {
    fn reconstruct(&self, original: &str) -> Result<String, &'static str> {
        let mut result = String::new();
        let mut cursor = 0usize;
        for edit in &self.edits {
            let unchanged = original
                .get(cursor..edit.offset)
                .ok_or("invalid insertion witness")?;
            result.push_str(unchanged);
            result.push_str(&edit.text);
            if result.len() > 1_048_576 {
                return Err("candidate is too large");
            }
            cursor = edit.offset;
        }
        result.push_str(original.get(cursor..).ok_or("invalid insertion witness")?);
        if result.len() > 1_048_576 {
            return Err("candidate is too large");
        }
        Ok(result)
    }

    fn record(&mut self, original: &str, before: &str, after: &str) -> Result<(), &'static str> {
        if self.reconstruct(original)? != before {
            return Err("insertion journal differs from source");
        }
        if after.len() > 1_048_576 {
            return Err("candidate is too large");
        }
        let offset = require_safe_insertion(before, after)?;
        let inserted_len = after
            .len()
            .checked_sub(before.len())
            .ok_or("invalid insertion witness")?;
        let end = offset
            .checked_add(inserted_len)
            .ok_or("invalid insertion witness")?;
        let inserted = after.get(offset..end).ok_or("unsafe insertion boundary")?;
        let mut shift = 0usize;
        for edit in &self.edits {
            let start = edit
                .offset
                .checked_add(shift)
                .ok_or("invalid insertion witness")?;
            let end = start
                .checked_add(edit.text.len())
                .ok_or("invalid insertion witness")?;
            if offset < start {
                break;
            }
            if offset <= end {
                return Err("insertion touches a prior insertion");
            }
            shift = shift
                .checked_add(edit.text.len())
                .ok_or("invalid insertion witness")?;
        }
        let source_offset = offset
            .checked_sub(shift)
            .ok_or("invalid insertion witness")?;
        if source_offset > original.len() || !original.is_char_boundary(source_offset) {
            return Err("unsafe insertion boundary");
        }
        let position = self
            .edits
            .partition_point(|edit| edit.offset < source_offset);
        if self
            .edits
            .get(position)
            .is_some_and(|edit| edit.offset == source_offset)
        {
            return Err("insertion touches a prior insertion");
        }
        self.edits.insert(
            position,
            RecordedInsertion {
                offset: source_offset,
                text: inserted.to_string(),
            },
        );
        if self.reconstruct(original).as_deref() != Ok(after) {
            self.edits.remove(position);
            return Err("insertion journal differs from candidate");
        }
        Ok(())
    }

    fn verify(&self, plan: &MigrationPlan, candidate: &str) -> Result<(), &'static str> {
        let witness: Vec<_> = self
            .edits
            .iter()
            .map(|edit| MigrationInsertion::new(edit.offset, &edit.text))
            .collect();
        plan.verify_candidate_insertions(candidate, &witness)
            .map_err(|_| "candidate insertion witness or semantics differ")
    }
}

/// Build an in-memory candidate only, for evaluating the library's behavior.
/// Error messages are static because user-provided YAML can contain secrets.
pub fn candidate(text: &str) -> Result<String, &'static str> {
    reject_unsupported(text)?;
    let plan = propose(text).map_err(|_| "invalid legacy schema")?;
    candidate_with_plan(text, &plan)
}

/// Test an existing in-memory plan, including narrowed routes. The plan's
/// semantic verifier binds it to its own snapshot. Never use for file writes.
pub fn candidate_with_plan(text: &str, plan: &MigrationPlan) -> Result<String, &'static str> {
    reject_unsupported(text)?;
    if !plan.source_matches(text) {
        return Err("source differs from the reviewed snapshot");
    }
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
    let mut journal = InsertionJournal::default();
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
        journal.record(text, &before, &doc.to_string())?;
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
    journal.record(text, &before, &result)?;
    reject_unsupported(&result)?;
    journal.verify(plan, &result)?;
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

    const BLOCK: &str = "# header\nversion: \"1\"\nproject: {name: test}\nstages:\n  local:\n    providers:\n      - type: env_file # kind\n        path: '.env.local' # path\nsecrets:\n  API_KEY: {required: [local]}\n";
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
        assert!(output.contains("# path\n"));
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
    fn reviewed_plan_can_narrow_or_clear_destinations_without_rebinding() {
        let mut plan = propose(BLOCK).unwrap();
        plan.select_destinations("local", "API_KEY", &[]).unwrap();
        let output = candidate_with_plan(BLOCK, &plan).unwrap();
        assert!(output.contains("API_KEY: []"));
        assert!(candidate_with_plan(&BLOCK.replace("name: test", "name: other"), &plan).is_err());
        assert_eq!(
            candidate_with_plan(&BLOCK.replace("# header", "# changed header"), &plan).unwrap_err(),
            "source differs from the reviewed snapshot"
        );
    }

    #[test]
    fn inherited_selection_remains_bound_to_its_provider_configuration() {
        let source = "version: '1'\nproject: {name: demo}\nstages:\n  base:\n    providers:\n      - {type: env_file, path: .env.base}\n      - {type: env_file, path: .env.other}\n  child:\n    inherits_from: base\n    providers:\n      - {type: env_file, path: .env.child}\nsecrets:\n  API_KEY: {required: [child]}\n";
        let mut plan = propose(source).unwrap();
        plan.select_destinations(
            "child",
            "API_KEY",
            &["provider-3".into(), "provider-1".into()],
        )
        .unwrap();
        let output = candidate_with_plan(source, &plan).unwrap();
        plan.verify_candidate_semantics(&output).unwrap();
        assert!(output.contains("API_KEY: [provider-1, provider-3]"));
        assert!(output.contains("path: .env.base, id: provider-1"));
        assert!(output.contains("path: .env.child, id: provider-3"));
    }

    #[test]
    fn adjacent_standalone_comments_are_refused_instead_of_reattached() {
        let tail = format!("{BLOCK}# end comment\n");
        assert_eq!(
            candidate(&tail).unwrap_err(),
            "comment attachment may change"
        );
        let child = BLOCK.replace("secrets:\n", "        # about this provider\nsecrets:\n");
        assert_eq!(
            candidate(&child).unwrap_err(),
            "comment attachment may change"
        );
        let with_blank = format!("{BLOCK}# end comment\n\n");
        assert_eq!(
            candidate(&with_blank).unwrap_err(),
            "comment attachment may change"
        );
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
    fn byte_preflight_refuses_controls_and_coarse_limits_before_parsing() {
        for byte in (0u8..0x20).filter(|b| !matches!(*b, b'\n' | b'\r' | b'\t')) {
            let text = format!("{BLOCK}# synthetic-private{}\n", char::from(byte));
            assert_eq!(
                candidate(&text).unwrap_err(),
                "unsupported control character"
            );
        }
        assert_eq!(
            candidate(&format!("{BLOCK}# synthetic-private\u{7f}\n")).unwrap_err(),
            "unsupported control character"
        );
        let plan = propose(BLOCK).unwrap();
        assert_eq!(
            candidate_with_plan(&format!("{BLOCK}\0synthetic-private"), &plan).unwrap_err(),
            "unsupported control character"
        );
        assert!(preflight(&format!("{}x", " ".repeat(128))).is_ok());
        assert_eq!(
            preflight(&format!("{}x", " ".repeat(129))).unwrap_err(),
            "indentation exceeds prototype limits"
        );
        assert!(preflight(&"x".repeat(16_384)).is_ok());
        assert_eq!(
            preflight(&"x".repeat(16_385)).unwrap_err(),
            "line exceeds prototype limits"
        );
        assert!(preflight(&"[".repeat(4_096)).is_ok());
        assert_eq!(
            preflight(&"[".repeat(4_097)).unwrap_err(),
            "flow markers exceed prototype limits"
        );
        let exact_limit = "#\n".repeat(1_048_576 / 2);
        assert!(preflight(&exact_limit).is_ok());
        assert_eq!(
            candidate(&(exact_limit + "x")).unwrap_err(),
            "source is too large"
        );
        assert!(preflight("\t# unicode café\r\nvalue: 'ok'\n").is_ok());
    }

    #[test]
    fn repository_example_yields_a_verified_in_memory_candidate() {
        // Git may check out fixtures with CRLF on Windows; exercise both
        // endings independently rather than accidentally producing CRCRLF.
        let source =
            include_str!("../../../examples/secretweaver.example.yaml").replace("\r\n", "\n");
        for newline in ["\n", "\r\n"] {
            let original = source.replace('\n', newline);
            let plan = propose(&original).unwrap();
            let output = candidate_with_plan(&original, &plan).unwrap();
            plan.verify_candidate_semantics(&output).unwrap();
            assert!(output.contains("id: provider-1"));
            assert!(output.contains("id: provider-2"));
            assert!(output.contains("id: provider-3"));
            assert!(output.contains("# Example SecretWeaver schema."));
            if newline == "\r\n" {
                assert!(!output.replace("\r\n", "").contains('\n'));
            }
            let mut changed = original.clone();
            changed.push_str("# stale\n");
            assert_eq!(
                candidate_with_plan(&changed, &plan).unwrap_err(),
                "source differs from the reviewed snapshot"
            );
        }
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
        assert!(insertion_offset("abc", "aXYZbc").is_ok());
        assert!(insertion_offset("café", "café! ").is_ok());
        assert!(insertion_offset("abc", "abc").is_err());
        assert!(insertion_offset("abc", "ac").is_err());
        assert!(insertion_offset("abc", "aXYd").is_err());
        assert!(insertion_offset("abc", "XabYc").is_err());
        // Byte preservation by itself does not protect comment meaning.
        assert!(insertion_offset("# note\nkey: x\n", "# note changed\nkey: x\n").is_ok());
        assert!(require_safe_insertion("# note\nkey: x\n", "# note changed\nkey: x\n").is_err());
    }

    #[test]
    fn journal_tracks_original_offsets_across_out_of_order_mutations() {
        let original = "abcd";
        let mut journal = InsertionJournal::default();
        journal.record(original, original, "abcYd").unwrap();
        journal.record(original, "abcYd", "aXbcYd").unwrap();
        assert_eq!(journal.reconstruct(original).unwrap(), "aXbcYd");
        assert_eq!(
            journal.edits.iter().map(|e| e.offset).collect::<Vec<_>>(),
            [1, 3]
        );
        let initial = journal.reconstruct(original).unwrap();
        assert!(journal.record(original, &initial, "aX!bcYd").is_err());
        assert_eq!(journal.reconstruct(original).unwrap(), initial);
        assert!(journal.record(original, "wrong", "wrongX").is_err());
        assert_eq!(journal.reconstruct(original).unwrap(), initial);
    }

    #[test]
    fn journal_handles_utf8_boundaries_and_refuses_edit_overlap() {
        let original = "café";
        let mut journal = InsertionJournal::default();
        journal.record(original, original, "caXfé").unwrap();
        journal.record(original, "caXfé", "caXféZ").unwrap();
        assert_eq!(journal.reconstruct(original).unwrap(), "caXféZ");
        assert!(journal.record(original, "caXféZ", "caXYféZ").is_err());
        assert_eq!(journal.reconstruct(original).unwrap(), "caXféZ");
    }

    #[test]
    fn final_witness_rejects_tampering_and_semantic_changes() {
        let plan = propose(BLOCK).unwrap();
        let provider_edit = BLOCK.replace(
            "        path: '.env.local' # path\n",
            "        path: '.env.local' # path\n        id: provider-1\n",
        );
        let candidate = candidate(BLOCK).unwrap();
        let mut journal = InsertionJournal::default();
        journal.record(BLOCK, BLOCK, &provider_edit).unwrap();
        journal.record(BLOCK, &provider_edit, &candidate).unwrap();
        journal.verify(&plan, &candidate).unwrap();
        assert!(journal
            .verify(&plan, &candidate.replace("# header", "# changed"))
            .is_err());
        let saved = journal.edits[0].text.clone();
        journal.edits[0].text.push(' ');
        assert!(journal.verify(&plan, &candidate).is_err());
        journal.edits[0].text = saved;
        let invalid = candidate.replace("API_KEY: [provider-1]", "API_KEY: []");
        journal.edits[1].text = journal.edits[1]
            .text
            .replace("API_KEY: [provider-1]", "API_KEY: []");
        assert_eq!(journal.reconstruct(BLOCK).unwrap(), invalid);
        assert!(journal.verify(&plan, &invalid).is_err());
    }

    #[test]
    fn synthetic_layout_corpus_is_reproducible_or_refused() {
        let variants = [
            "{type: env_file, path: '.env'}",
            "{type: github_actions, repository: 'owner/repo'}",
            "{type: vercel, project_id: 'prj_demo', target: [preview]}",
            "{type: shell, name: 'adapter', push_command: 'x', pull_command: 'y', list_command: 'z'}",
        ];
        let comments = ["", " # provider note", "\n      # standalone provider note"];
        let mut accepted = 0;
        let mut refused = 0;
        for provider in variants {
            for comment in comments {
                for newline in ["\n", "\r\n"] {
                    for end_newline in [true, false] {
                        for trailing in [false, true] {
                            let mut text = format!("# header\nversion: '1'\nproject: {{name: demo}}\nstages:\n  local:\n    providers:\n      - {provider}{comment}\nsecrets:\n  KEY: {{required: [local]}}\n");
                            if trailing {
                                text.push_str("# trailing comment\n");
                            }
                            let mut text = text.replace('\n', newline);
                            if !end_newline {
                                text.truncate(text.len() - newline.len());
                            }
                            let first = candidate(&text);
                            let second = candidate(&text);
                            assert_eq!(first, second);
                            match first {
                                Ok(output) => {
                                    accepted += 1;
                                    assert!(output.contains("# header"));
                                    if !comment.is_empty() {
                                        assert!(output.contains(comment.trim()));
                                    }
                                    propose(&text)
                                        .unwrap()
                                        .verify_candidate_semantics(&output)
                                        .unwrap();
                                }
                                Err(error) => {
                                    refused += 1;
                                    assert!(!error.contains("owner/repo"));
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(accepted > 0);
        assert!(refused > 0);
    }

    #[test]
    fn additional_nested_constructs_are_refused_without_echo() {
        for text in [
            "a: {nested: &anchor synthetic-private}\n",
            "a: [*anchor]\n",
            "a: !<tag:example.com,2026:secret> synthetic-private\n",
            "a: [!!str synthetic-private]\n",
            "a: {<<: {x: 1}}\n",
            "%TAG !e! tag:example.com,2026:\n---\na: x\n",
            "a: 1\n---\na: 2\n",
        ] {
            let error = reject_unsupported(text).unwrap_err();
            assert!(!error.contains("synthetic-private"));
        }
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
