//! Published parser research only. No provider I/O or file mutation.
#[cfg(test)]
mod tests {
    use rust_yaml::{LoaderType, Value, Yaml, YamlConfig};
    use yaml_rust2::{YamlEmitter, YamlLoader};

    fn at<'a>(value: &'a Value, key: &str) -> &'a Value {
        value
            .get(&Value::String(key.to_owned()))
            .expect("synthetic key")
    }

    #[test]
    fn both_parse_selected_project_fields() {
        let source = include_str!("../../../examples/secretweaver.example.yaml");
        let rust_yaml = Yaml::with_config(YamlConfig::secure())
            .load_str(source)
            .unwrap();
        assert_eq!(
            at(at(&rust_yaml, "project"), "name"),
            &Value::String("my-saas-app".into())
        );
        let docs = YamlLoader::load_from_str(source).unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0]["project"]["name"].as_str(), Some("my-saas-app"));
        assert_eq!(
            docs[0]["stages"]["local"]["providers"][0]["type"].as_str(),
            Some("env_file")
        );
        assert_eq!(
            docs[0]["secrets"]["DATABASE_URL"]["required"][0].as_str(),
            Some("local")
        );
    }

    #[test]
    fn rust_yaml_comment_round_trip_observes_text_not_only_semantics() {
        let yaml = Yaml::with_config(YamlConfig {
            loader_type: LoaderType::RoundTrip,
            preserve_comments: true,
            ..YamlConfig::secure()
        });
        let input = "# header\r\nversion: '1'\r\nproject: {name: test} # project\r\n# tail\r\n";
        let value = yaml.load_str_with_comments(input).unwrap();
        let output = yaml.dump_str_with_comments(&value).unwrap();
        println!("RUST_YAML_SAMPLE_INPUT={input:?}\nRUST_YAML_SAMPLE_OUTPUT={output:?}");
        println!("RUST_YAML_BYTE_IDENTICAL={}", input == output);
        assert_ne!(input, output);
        assert!(!output.contains("# tail"));
        let original = Yaml::with_config(YamlConfig::secure())
            .load_str(input)
            .unwrap();
        let emitted = Yaml::with_config(YamlConfig::secure())
            .load_str(&output)
            .unwrap();
        assert_eq!(at(&original, "version"), &Value::String("1".into()));
        assert_eq!(at(&emitted, "version"), &Value::Int(1));
    }

    #[test]
    fn yaml_rust2_load_emit_is_not_a_lossless_edit() {
        let input = "# header\nversion: '1' # version\nproject: {name: test}\n";
        let doc = YamlLoader::load_from_str(input).unwrap();
        let mut output = String::new();
        YamlEmitter::new(&mut output).dump(&doc[0]).unwrap();
        println!("YAML_RUST2_SAMPLE_OUTPUT={output:?}");
        assert_ne!(input, output);
        assert!(!output.contains("# header"));
    }

    #[test]
    fn rust_yaml_secure_limits_selected_input_size() {
        let mut cfg = YamlConfig::secure();
        cfg.limits.max_document_size = 32;
        let yaml = Yaml::with_config(cfg);
        assert!(yaml.load_str("key: value\n").is_ok());
        let large = format!("key: {}\n", "a".repeat(80));
        let rejected = yaml.load_str(&large).is_err();
        println!("RUST_YAML_32BYTE_LIMIT_REJECTED={rejected}");
        assert!(rejected);
    }

    #[test]
    fn observe_duplicate_keys_and_nul() {
        let config = YamlConfig::secure();
        assert!(!config.allow_duplicate_keys && config.strict_mode && config.safe_mode);
        let safe = Yaml::with_config(config);
        let duplicate = "key: first\nkey: second\n";
        let nul = "key: first\0rest\nother: second\n";
        let y2_dup = YamlLoader::load_from_str(duplicate);
        let y2_nul = YamlLoader::load_from_str(nul);
        let rust_dup = safe.load_str(duplicate);
        let rust_nul = safe.load_str(nul);
        println!("YAML_RUST2_DUP={y2_dup:?}\nYAML_RUST2_NUL={y2_nul:?}\nRUST_YAML_DUP={rust_dup:?}\nRUST_YAML_NUL={rust_nul:?}");
        assert!(y2_dup.is_err());
        let rust_dup = rust_dup.unwrap();
        assert_eq!(at(&rust_dup, "key"), &Value::String("second".into()));
        let rust_nul = rust_nul.unwrap();
        assert_eq!(at(&rust_nul, "key"), &Value::String("first\0rest".into()));
        assert_eq!(at(&rust_nul, "other"), &Value::String("second".into()));
        // Reports upstream issue #83, checked on this pinned published version.
        let doc = y2_nul.unwrap();
        assert_eq!(doc[0]["key"].as_str(), Some("first"));
        assert!(doc[0]["other"].is_badvalue());
    }
}
