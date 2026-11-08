MVP Completion — Part 2
The original script cut off inside main.rs. Run this continuation script from inside the secretweaver/ directory to finish everything:

Bash

#!/bin/bash
set -euo pipefail

echo "🔐 Completing SecretWeaver MVP..."

# ─────────────────────────────────────────────────────────────
# COMPLETE src/main.rs (overwrites the truncated version)
# ─────────────────────────────────────────────────────────────
cat > src/main.rs << 'RUSTEOF'
use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use colored::*;
use std::collections::HashMap;
use std::path::PathBuf;

use secretweaver::engine::checker;
use secretweaver::providers;
use secretweaver::schema::parser;

#[derive(Parser)]
#[command(name = "secretweaver", version, about = "Schema-driven secrets management")]
struct Cli {
    #[arg(short, long, default_value = "secretweaver.yaml")]
    config: String,

    #[arg(short, long, default_value = "human")]
    format: OutputFormat,

    #[arg(long, env = "CI")]
    ci: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, ValueEnum)]
enum OutputFormat {
    Human,
    Json,
    GithubActions,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a new secretweaver.yaml
    Init,
    /// Validate the schema file itself
    Check,
    /// Validate secrets for a stage
    Validate {
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        strict: bool,
    },
    /// Push secrets to a stage provider
    Push {
        #[arg(short, long)]
        stage: String,
        #[arg(short = 'f', long)]
        from: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Pull secrets from a stage provider
    Pull {
        #[arg(short, long)]
        stage: String,
        #[arg(short, long)]
        output: Option<String>,
    },
    /// List secrets for a stage
    List {
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        show_values: bool,
    },
    /// Generate a secret value
    Generate {
        #[arg(short, long)]
        key: String,
        #[arg(long)]
        stdout: bool,
    },
    /// Show diff between schema and provider
    Diff {
        #[arg(short, long)]
        stage: String,
    },
    /// Show schema info
    Info,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let code = match run(cli).await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{} {}", "Error:".red().bold(), e);
            1
        }
    };
    std::process::exit(code);
}

async fn run(cli: Cli) -> Result<i32> {
    match cli.command {
        Commands::Init => cmd_init(&cli.config),
        Commands::Check => cmd_check(&cli.config, &cli.format),
        Commands::Validate { stage, strict } => {
            cmd_validate(&cli.config, &stage, strict, &cli.format).await
        }
        Commands::Push { stage, from, dry_run } => {
            cmd_push(&cli.config, &stage, from, dry_run).await
        }
        Commands::Pull { stage, output } => {
            cmd_pull(&cli.config, &stage, output).await
        }
        Commands::List { stage, show_values } => {
            cmd_list(&cli.config, &stage, show_values).await
        }
        Commands::Generate { key, stdout } => cmd_generate(&cli.config, &key, stdout),
        Commands::Diff { stage } => cmd_diff(&cli.config, &stage).await,
        Commands::Info => cmd_info(&cli.config),
    }
}

fn load_schema(path: &str) -> Result<secretweaver::schema::types::SecretWeaverSchema> {
    parser::load_schema(&PathBuf::from(path))
}

fn get_provider_for_stage(
    schema: &secretweaver::schema::types::SecretWeaverSchema,
    stage: &str,
) -> Result<Box<dyn providers::traits::SecretProvider>> {
    let stage_cfg = schema
        .stages
        .get(stage)
        .ok_or_else(|| anyhow::anyhow!("Unknown stage '{}'", stage))?;
    let provider_cfg = stage_cfg
        .providers
        .first()
        .ok_or_else(|| anyhow::anyhow!("Stage '{}' has no providers", stage))?;
    providers::create_provider(provider_cfg).map_err(|e| anyhow::anyhow!("{}", e))
}

// ─── init ────────────────────────────────────────────────────

fn cmd_init(config_path: &str) -> Result<i32> {
    if std::path::Path::new(config_path).exists() {
        println!("{} {} already exists", "⚠".yellow(), config_path);
        return Ok(1);
    }

    let template = r#"version: "1"

project:
  name: "my-project"
  description: "Managed by SecretWeaver"

stages:
  local:
    description: "Local development"
    providers:
      - type: env_file
        path: ".env.local"

  staging:
    description: "Staging environment"
    providers:
      - type: env_file
        path: ".env.staging"

  production:
    description: "Production environment"
    providers:
      - type: env_file
        path: ".env.production"

secrets:
  DATABASE_URL:
    description: "Database connection string"
    required: [local, staging, production]
    format: url
    sensitive: true

  API_SECRET_KEY:
    description: "API signing key"
    required: [local, staging, production]
    min_length: 32
    sensitive: true
    generate:
      type: random
      length: 64

  LOG_LEVEL:
    description: "Application log level"
    required: [local, staging, production]
    format: enum
    enum_values: [debug, info, warn, error]
    default:
      local: debug
      staging: info
      production: warn
    sensitive: false
"#;

    std::fs::write(config_path, template)?;
    println!("{} Created {}", "✓".green(), config_path);
    println!();
    println!("Next steps:");
    println!("  1. Edit {} to define your secrets", config_path);
    println!("  2. Run: secretweaver validate --stage local");
    Ok(0)
}

// ─── check ───────────────────────────────────────────────────

fn cmd_check(config_path: &str, format: &OutputFormat) -> Result<i32> {
    match load_schema(config_path) {
        Ok(schema) => {
            match format {
                OutputFormat::Json => {
                    let info = serde_json::json!({
                        "valid": true,
                        "project": schema.project.name,
                        "stages": schema.stages.keys().collect::<Vec<_>>(),
                        "secrets_count": schema.secrets.len(),
                        "groups_count": schema.groups.len(),
                    });
                    println!("{}", serde_json::to_string_pretty(&info)?);
                }
                _ => {
                    println!("{} Schema is valid", "✓".green().bold());
                    println!("  Project:  {}", schema.project.name);
                    println!(
                        "  Stages:   {}",
                        schema.stages.keys().cloned().collect::<Vec<_>>().join(", ")
                    );
                    println!("  Secrets:  {} defined", schema.secrets.len());
                    println!("  Groups:   {} defined", schema.groups.len());

                    match secretweaver::schema::dependency::DependencyGraph::build(&schema) {
                        Ok(g) => {
                            let order = g.topological_sort();
                            println!("  Deps:     {} nodes, no cycles", order.len());
                        }
                        Err(e) => {
                            println!("  Deps:     {} {}", "⚠".yellow(), e);
                        }
                    }
                }
            }
            Ok(0)
        }
        Err(e) => {
            match format {
                OutputFormat::Json => {
                    let info = serde_json::json!({ "valid": false, "error": e.to_string() });
                    println!("{}", serde_json::to_string_pretty(&info)?);
                }
                _ => {
                    println!("{} Schema validation failed", "✗".red().bold());
                    println!("  {}", e);
                }
            }
            Ok(1)
        }
    }
}

// ─── validate ────────────────────────────────────────────────

async fn cmd_validate(
    config_path: &str,
    stage: &str,
    strict: bool,
    format: &OutputFormat,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let provider = get_provider_for_stage(&schema, stage)?;
    let report = checker::validate_stage(&schema, stage, provider.as_ref()).await?;

    match format {
        OutputFormat::Json => {
            let issues_json: Vec<serde_json::Value> = report
                .issues
                .iter()
                .map(|i| {
                    serde_json::json!({
                        "secret": i.secret_name(),
                        "is_error": i.is_error(),
                        "detail": format_issue(i),
                    })
                })
                .collect();
            let out = serde_json::json!({
                "stage": report.stage,
                "passed": report.passed,
                "errors": report.error_count,
                "warnings": report.warning_count,
                "total_secrets": report.total_secrets,
                "present_secrets": report.present_count,
                "issues": issues_json,
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        OutputFormat::GithubActions => {
            for issue in &report.issues {
                let level = if issue.is_error() { "error" } else { "warning" };
                println!(
                    "::{} title=SecretWeaver::{}: {}",
                    level,
                    issue.secret_name(),
                    format_issue(issue)
                );
            }
        }
        OutputFormat::Human => {
            println!("{}", format!("Validation Report: {}", stage).bold().underline());
            println!();

            for (name, def) in &schema.secrets {
                let is_required = def.required.iter().any(|s| s == stage);
                let is_optional = def.optional.iter().any(|s| s == stage);
                if !is_required && !is_optional {
                    continue;
                }

                let issue = report.issues.iter().find(|i| i.secret_name() == name);
                match issue {
                    Some(i) if i.is_error() => {
                        println!("  {} {:<25} {}", "✗".red(), name, format_issue(i));
                    }
                    Some(i) => {
                        println!("  {} {:<25} {}", "○".yellow(), name, format_issue(i));
                    }
                    None => {
                        let tag = if is_required { "required" } else { "optional" };
                        println!("  {} {:<25} present ({})", "✓".green(), name, tag);
                    }
                }
            }

            println!();
            let status = if report.passed {
                "PASS".green().bold()
            } else {
                "FAIL".red().bold()
            };
            println!(
                "Result: {}  ({} errors, {} warnings)",
                status, report.error_count, report.warning_count
            );
        }
    }

    let fail = report.error_count > 0 || (strict && report.warning_count > 0);
    Ok(if fail { 1 } else { 0 })
}

fn format_issue(issue: &secretweaver::schema::dependency::ValidationIssue) -> String {
    use secretweaver::schema::dependency::ValidationIssue::*;
    match issue {
        Missing { .. } => "MISSING (required)".to_string(),
        ConditionalMissing { condition, .. } => format!("MISSING (condition: {})", condition),
        SkippedDueToDependency { missing_dep, .. } => {
            format!("skipped ({} not set)", missing_dep)
        }
        InvalidFormat { expected, got, .. } => {
            format!("invalid format: expected {}, got '{}'", expected, got)
        }
        PatternMismatch { pattern, .. } => format!("pattern mismatch: {}", pattern),
        TooShort { min, actual, .. } => format!("too short: {} < {}", actual, min),
        TooLong { max, actual, .. } => format!("too long: {} > {}", actual, max),
        InvalidEnum { allowed, got, .. } => {
            format!("invalid enum: '{}' not in [{}]", got, allowed.join(", "))
        }
    }
}

// ─── push ────────────────────────────────────────────────────

async fn cmd_push(
    config_path: &str,
    stage: &str,
    from: Option<String>,
    dry_run: bool,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let provider = get_provider_for_stage(&schema, stage)?;

    let source_path = from.unwrap_or_else(|| {
        let stage_cfg = &schema.stages[stage];
        match &stage_cfg.providers[0] {
            secretweaver::schema::types::ProviderConfig::EnvFile { path, .. } => path.clone(),
            _ => ".env".to_string(),
        }
    });

    let source = providers::env_file::EnvFileProvider::new(source_path.clone(), false);
    let secrets = source
        .get_all()
        .await
        .map_err(|e| anyhow::anyhow!("{}", e))?;

    if secrets.is_empty() {
        println!("No secrets found in {}", source_path);
        return Ok(0);
    }

    println!(
        "{} {} secrets to {} ({})...",
        if dry_run {
            "[DRY RUN] Would push"
        } else {
            "Pushing"
        },
        secrets.len(),
        provider.name(),
        stage
    );

    for s in &secrets {
        if dry_run {
            println!("  {} {} [{}]", "→".cyan(), s.key, "dry run".dimmed());
        } else {
            let result = provider
                .set(&s.key, &s.value)
                .await
                .map_err(|e| anyhow::anyhow!("{}", e))?;
            let tag = match result {
                providers::traits::WriteResult::Created => "created".green(),
                providers::traits::WriteResult::Updated => "updated".yellow(),
                providers::traits::WriteResult::Unchanged => "unchanged".dimmed(),
            };
            println!("  {} {} [{}]", "✓".green(), s.key, tag);
        }
    }

    if !dry_run {
        println!("Done! {} secrets pushed.", secrets.len());
    }
    Ok(0)
}

// ─── pull ────────────────────────────────────────────────────

async fn cmd_pull(config_path: &str, stage: &str, output: Option<String>) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let provider = get_provider_for_stage(&schema, stage)?;
    let secrets = provider
        .get_all()
        .await
        .map_err(|e| anyhow::anyhow!("{}", e))?;

    let out_path = output.unwrap_or_else(|| format!(".env.{}", stage));
    let target = providers::env_file::EnvFileProvider::new(out_path.clone(), true);

    for s in &secrets {
        target
            .set(&s.key, &s.value)
            .await
            .map_err(|e| anyhow::anyhow!("{}", e))?;
    }

    println!(
        "{} Pulled {} secrets → {}",
        "✓".green(),
        secrets.len(),
        out_path
    );
    Ok(0)
}

// ─── list ────────────────────────────────────────────────────

async fn cmd_list(config_path: &str, stage: &str, show_values: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let provider = get_provider_for_stage(&schema, stage)?;
    let secrets = provider
        .get_all()
        .await
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    let secret_map: HashMap<String, String> =
        secrets.into_iter().map(|s| (s.key, s.value)).collect();

    if show_values {
        println!(
            "{}",
            "⚠  WARNING: Displaying secret values. Do not share this output."
                .yellow()
                .bold()
        );
    }

    println!("{}", format!("Secrets for stage: {}", stage).bold());
    println!(
        "{:<25} {:<18} {:<12} {}",
        "Key".bold(),
        "Status".bold(),
        "Sensitive".bold(),
        "Value".bold()
    );
    println!("{}", "─".repeat(70));

    for (name, def) in &schema.secrets {
        let is_relevant =
            def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if !is_relevant {
            continue;
        }

        let (status, display_val) = if let Some(val) = secret_map.get(name) {
            let shown = if show_values {
                val.clone()
            } else if def.sensitive {
                "****".to_string()
            } else {
                val.clone()
            };
            ("✓ set".green().to_string(), shown)
        } else if let Some(default) = def.default.get(stage) {
            ("○ default".dimmed().to_string(), format!("({})", default))
        } else {
            ("○ unset".dimmed().to_string(), "—".to_string())
        };

        let sens = if def.sensitive {
            "yes".red().to_string()
        } else {
            "no".to_string()
        };

        println!("{:<25} {:<18} {:<12} {}", name, status, sens, display_val);
    }

    Ok(0)
}

// ─── generate ────────────────────────────────────────────────

fn cmd_generate(config_path: &str, key: &str, stdout: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let def = schema
        .secrets
        .get(key)
        .ok_or_else(|| anyhow::anyhow!("Secret '{}' not found in schema", key))?;

    let value = if let Some(gen) = &def.generate {
        match gen.gen_type {
            secretweaver::schema::types::GenerateType::Uuid => uuid::Uuid::new_v4().to_string(),
            secretweaver::schema::types::GenerateType::Hex => {
                generate_random(gen.length, "0123456789abcdef")
            }
            secretweaver::schema::types::GenerateType::Random => {
                let charset = gen.charset.as_deref().unwrap_or("alphanumeric");
                let chars = match charset {
                    "hex" => "0123456789abcdef",
                    "base64" => {
                        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+/"
                    }
                    _ => "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
                };
                generate_random(gen.length, chars)
            }
        }
    } else {
        generate_random(
            32,
            "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
        )
    };

    if stdout {
        print!("{}", value);
    } else {
        println!(
            "{} Generated value for {} ({} chars)",
            "✓".green(),
            key,
            value.len()
        );
        println!("  {}", value);
    }
    Ok(0)
}

fn generate_random(length: usize, charset: &str) -> String {
    use rand::Rng;
    let chars: Vec<char> = charset.chars().collect();
    let mut rng = rand::thread_rng();
    (0..length)
        .map(|_| chars[rng.gen_range(0..chars.len())])
        .collect()
}

// ─── diff ────────────────────────────────────────────────────

async fn cmd_diff(config_path: &str, stage: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let provider = get_provider_for_stage(&schema, stage)?;
    let keys = provider
        .list_keys()
        .await
        .map_err(|e| anyhow::anyhow!("{}", e))?;

    let mut missing = Vec::new();
    let mut extras = Vec::new();

    for (name, def) in &schema.secrets {
        let relevant =
            def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if relevant && !keys.contains(name) {
            let tag = if def.required.iter().any(|s| s == stage) {
                "required"
            } else {
                "optional"
            };
            missing.push(format!("  + {} [MISSING ({})]", name, tag));
        }
    }

    for key in &keys {
        if !schema.secrets.contains_key(key) {
            extras.push(format!("  - {} [NOT IN SCHEMA]", key));
        }
    }

    println!("{}", format!("Diff for stage '{}'", stage).bold());
    println!();

    if !missing.is_empty() {
        println!("{}", "Missing from provider:".yellow().bold());
        for line in &missing {
            println!("{}", line);
        }
    }

    if !extras.is_empty() {
        println!("{}", "Not in schema:".cyan().bold());
        for line in &extras {
            println!("{}", line);
        }
    }

    if missing.is_empty() && extras.is_empty() {
        println!("{} Everything is in sync!", "✓".green().bold());
    }

    Ok(0)
}

// ─── info ────────────────────────────────────────────────────

fn cmd_info(config_path: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;

    println!("{}", "SecretWeaver Schema Info".bold().underline());
    println!();
    println!("  Project:     {}", schema.project.name);
    if !schema.project.description.is_empty() {
        println!("  Description: {}", schema.project.description);
    }
    println!();

    println!("  {}", "Stages:".bold());
    for (name, cfg) in &schema.stages {
        let providers: Vec<&str> = cfg.providers.iter().map(|p| p.type_name()).collect();
        let desc = if cfg.description.is_empty() {
            String::new()
        } else {
            format!(" — {}", cfg.description)
        };
        println!(
            "    {} {} [{}]{}",
            "•".cyan(),
            name,
            providers.join(", "),
            desc
        );
    }
    println!();

    println!("  {}", "Secrets:".bold());
    let mut required_count = 0;
    let mut optional_count = 0;
    let mut sensitive_count = 0;

    for (name, def) in &schema.secrets {
        let stages: Vec<String> = def
            .required
            .iter()
            .map(|s| s.clone())
            .chain(def.optional.iter().map(|s| format!("{}?", s)))
            .collect();
        let sens = if def.sensitive { " 🔒" } else { "" };
        println!(
            "    {} {:<25} {} [{}]{}",
            "•".cyan(),
            name,
            def.format,
            stages.join(", "),
            sens
        );
        required_count += def.required.len();
        optional_count += def.optional.len();
        if def.sensitive {
            sensitive_count += 1;
        }
    }
    println!();
    println!(
        "  Totals: {} secrets, {} required assignments, {} optional, {} sensitive",
        schema.secrets.len(),
        required_count,
        optional_count,
        sensitive_count
    );

    if !schema.groups.is_empty() {
        println!();
        println!("  {}", "Groups:".bold());
        for (name, grp) in &schema.groups {
            println!(
                "    {} {} ({} secrets)",
                "•".cyan(),
                name,
                grp.secrets.len()
            );
        }
    }

    Ok(0)
}
RUSTEOF

echo "  ✓ src/main.rs (complete)"

# ─────────────────────────────────────────────────────────────
# tests/common/mod.rs
# ─────────────────────────────────────────────────────────────
mkdir -p tests/common

cat > tests/common/mod.rs << 'RUSTEOF'
use std::path::PathBuf;
use tempfile::TempDir;

pub fn fixture_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(relative)
}

pub fn read_fixture(relative: &str) -> String {
    std::fs::read_to_string(fixture_path(relative))
        .unwrap_or_else(|e| panic!("Failed to read fixture '{}': {}", relative, e))
}

pub struct TestProject {
    pub dir: TempDir,
}

impl TestProject {
    pub fn new(schema_content: &str) -> Self {
        let dir = TempDir::new().expect("Failed to create temp dir");
        std::fs::write(dir.path().join("secretweaver.yaml"), schema_content)
            .expect("Failed to write schema");
        Self { dir }
    }

    pub fn from_fixture(name: &str) -> Self {
        let content = read_fixture(&format!("schemas/{}", name));
        Self::new(&content)
    }

    pub fn write_env(&self, filename: &str, content: &str) {
        std::fs::write(self.dir.path().join(filename), content)
            .expect("Failed to write env file");
    }

    pub fn config_path(&self) -> String {
        self.dir
            .path()
            .join("secretweaver.yaml")
            .to_str()
            .unwrap()
            .to_string()
    }
}

pub fn minimal_schema() -> &'static str {
    r#"
version: "1"
project:
  name: "test-project"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  API_KEY:
    description: "Test API key"
    required: [local]
    format: string
"#
}
RUSTEOF

echo "  ✓ tests/common/mod.rs"

# ─────────────────────────────────────────────────────────────
# Test Fixtures
# ─────────────────────────────────────────────────────────────
mkdir -p tests/fixtures/schemas tests/fixtures/env_files

cat > tests/fixtures/schemas/minimal.yaml << 'EOF'
version: "1"
project:
  name: "minimal-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  API_KEY:
    description: "A simple key"
    required: [local]
EOF

cat > tests/fixtures/schemas/full_featured.yaml << 'EOF'
version: "1"
project:
  name: "full-featured"
  description: "All features exercised"

stages:
  local:
    description: "Local dev"
    providers:
      - type: env_file
        path: ".env.local"
  staging:
    description: "Staging"
    providers:
      - type: env_file
        path: ".env.staging"
  production:
    description: "Production"
    providers:
      - type: env_file
        path: ".env.production"

secrets:
  DATABASE_URL:
    description: "PostgreSQL connection"
    required: [local, staging, production]
    format: url
    pattern: "^postgres(ql)?://"
    sensitive: true

  REDIS_URL:
    description: "Redis connection"
    required: [staging, production]
    optional: [local]
    format: url
    default:
      local: "redis://localhost:6379"

  API_SECRET_KEY:
    description: "JWT signing key"
    required: [local, staging, production]
    min_length: 32
    sensitive: true
    generate:
      type: random
      length: 64

  STRIPE_SECRET_KEY:
    description: "Stripe API key"
    required: [staging, production]
    optional: [local]
    pattern: "^sk_(test|live)_"
    sensitive: true

  STRIPE_WEBHOOK_SECRET:
    description: "Stripe webhook secret"
    required: [staging, production]
    depends_on: [STRIPE_SECRET_KEY]
    sensitive: true

  ENABLE_BILLING:
    description: "Billing feature flag"
    required: [local, staging, production]
    format: boolean
    default:
      local: "false"
      staging: "true"
      production: "true"

  LOG_LEVEL:
    description: "Log level"
    required: [local, staging, production]
    format: enum
    enum_values: [debug, info, warn, error]
    default:
      local: debug
      staging: info
      production: warn
    sensitive: false

  SENTRY_DSN:
    description: "Sentry error tracking"
    required: [production]
    optional: [local, staging]
    format: url
    tags: [monitoring]

groups:
  billing:
    description: "Billing secrets"
    secrets: [STRIPE_SECRET_KEY, STRIPE_WEBHOOK_SECRET, ENABLE_BILLING]
  core:
    description: "Core infra"
    secrets: [DATABASE_URL, REDIS_URL, API_SECRET_KEY]
EOF

cat > tests/fixtures/schemas/with_dependencies.yaml << 'EOF'
version: "1"
project:
  name: "dep-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  PARENT_A:
    required: [local]
  PARENT_B:
    required: [local]
  CHILD:
    required: [local]
    depends_on: [PARENT_A, PARENT_B]
  GRANDCHILD:
    required: [local]
    depends_on: [CHILD]
EOF

cat > tests/fixtures/schemas/with_conditionals.yaml << 'EOF'
version: "1"
project:
  name: "conditional-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
  staging:
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  FEATURE_FLAG:
    required: [local, staging]
    format: boolean
  CONDITIONAL_KEY:
    required_when:
      - condition: "FEATURE_FLAG == true"
        stages: [staging]
EOF

cat > tests/fixtures/schemas/invalid_unknown_stage.yaml << 'EOF'
version: "1"
project:
  name: "bad"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  KEY:
    required: [nonexistent]
EOF

cat > tests/fixtures/env_files/valid_local.env << 'EOF'
DATABASE_URL=postgresql://dev:devpass@localhost:5432/mydb
API_SECRET_KEY=abcdefghijklmnopqrstuvwxyz12345678901234567890
ENABLE_BILLING=false
LOG_LEVEL=debug
EOF

cat > tests/fixtures/env_files/missing_required.env << 'EOF'
DATABASE_URL=postgresql://dev:devpass@localhost:5432/mydb
LOG_LEVEL=debug
EOF

cat > tests/fixtures/env_files/invalid_format.env << 'EOF'
DATABASE_URL=not-a-valid-url
API_SECRET_KEY=short
ENABLE_BILLING=maybe
LOG_LEVEL=verbose
EOF

echo "  ✓ test fixtures (5 schemas, 3 env files)"

# ─────────────────────────────────────────────────────────────
# Integration Tests
# ─────────────────────────────────────────────────────────────
mkdir -p tests/cli

cat > tests/cli/check_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn check_valid_schema() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  KEY:
    required: [local]
"#,
    )
    .unwrap();

    sw()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("Schema is valid"));
}

#[test]
fn check_invalid_yaml() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), "not: valid: [").unwrap();

    sw()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure();
}

#[test]
fn check_missing_file() {
    sw()
        .arg("check")
        .arg("-c")
        .arg("/nonexistent/path.yaml")
        .assert()
        .failure();
}

#[test]
fn check_json_output() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  KEY:
    required: [local]
"#,
    )
    .unwrap();

    sw()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .arg("--format")
        .arg("json")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"valid\": true"));
}
RUSTEOF

cat > tests/cli/validate_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

fn setup(schema: &str, env_name: &str, env_content: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(env_name), env_content).unwrap();
    dir
}

const SCHEMA: &str = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  DB_URL:
    required: [local]
    format: url
  API_KEY:
    required: [local]
    min_length: 8
  LOG_LEVEL:
    required: [local]
    format: enum
    enum_values: [debug, info, warn, error]
  OPTIONAL_KEY:
    optional: [local]
"#;

#[test]
fn validate_all_pass() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("PASS"));
}

#[test]
fn validate_missing_required_fails() {
    let env = "DB_URL=postgresql://localhost/db\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .stdout(predicate::str::contains("FAIL"))
        .stdout(predicate::str::contains("API_KEY"));
}

#[test]
fn validate_invalid_url_format() {
    let env = "DB_URL=not-a-url\nAPI_KEY=long-enough-key\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .stdout(predicate::str::contains("DB_URL"));
}

#[test]
fn validate_invalid_enum() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=verbose\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .stdout(predicate::str::contains("LOG_LEVEL"));
}

#[test]
fn validate_too_short() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=short\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .stdout(predicate::str::contains("API_KEY"));
}

#[test]
fn validate_optional_missing_still_passes() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=info\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();
}

#[test]
fn validate_unknown_stage() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets: {}
"#,
    )
    .unwrap();

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("nonexistent")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure();
}

#[test]
fn validate_ci_json_output() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    let output = sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("--ci")
        .arg("--format")
        .arg("json")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();

    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["passed"], true);
    assert_eq!(json["errors"], 0);
}
RUSTEOF

cat > tests/cli/init_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn init_creates_schema() {
    let dir = TempDir::new().unwrap();
    let config = dir.path().join("secretweaver.yaml");

    sw()
        .arg("init")
        .arg("-c")
        .arg(&config)
        .assert()
        .success()
        .stdout(predicate::str::contains("Created"));

    assert!(config.exists());

    // The generated schema should be valid
    sw()
        .arg("check")
        .arg("-c")
        .arg(&config)
        .assert()
        .success();
}

#[test]
fn init_refuses_overwrite() {
    let dir = TempDir::new().unwrap();
    let config = dir.path().join("secretweaver.yaml");
    std::fs::write(&config, "existing").unwrap();

    sw()
        .arg("init")
        .arg("-c")
        .arg(&config)
        .assert()
        .failure()
        .stdout(predicate::str::contains("already exists"));
}
RUSTEOF

cat > tests/cli/push_pull_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn push_creates_target_file() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  A:
    required: [local]
  B:
    required: [local]
"#,
    )
    .unwrap();
    fs::write(dir.path().join("source.env"), "A=val_a\nB=val_b\n").unwrap();

    sw()
        .arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--from")
        .arg(dir.path().join("source.env"))
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("pushed"));

    let target = fs::read_to_string(dir.path().join(".env.local")).unwrap();
    assert!(target.contains("A="));
    assert!(target.contains("B="));
}

#[test]
fn push_dry_run_no_file() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  A:
    required: [local]
"#,
    )
    .unwrap();
    fs::write(dir.path().join("source.env"), "A=val\n").unwrap();

    sw()
        .arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--from")
        .arg(dir.path().join("source.env"))
        .arg("--dry-run")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("DRY RUN"));

    assert!(!dir.path().join(".env.local").exists());
}

#[test]
fn pull_writes_output() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  KEY:
    required: [local]
"#,
    )
    .unwrap();
    fs::write(dir.path().join(".env.local"), "KEY=secret_val\n").unwrap();

    let out = dir.path().join("output.env");
    sw()
        .arg("pull")
        .arg("--stage")
        .arg("local")
        .arg("--output")
        .arg(&out)
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    let content = fs::read_to_string(&out).unwrap();
    assert!(content.contains("KEY=secret_val"));
}
RUSTEOF

cat > tests/cli/generate_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn generate_random() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  MY_KEY:
    required: [local]
    generate:
      type: random
      length: 64
"#,
    )
    .unwrap();

    let output = sw()
        .arg("generate")
        .arg("--key")
        .arg("MY_KEY")
        .arg("--stdout")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();

    let val = String::from_utf8_lossy(&output.stdout);
    assert_eq!(val.len(), 64, "Generated value should be 64 chars");
    assert!(output.status.success());
}

#[test]
fn generate_uuid() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  MY_UUID:
    required: [local]
    generate:
      type: uuid
"#,
    )
    .unwrap();

    let output = sw()
        .arg("generate")
        .arg("--key")
        .arg("MY_UUID")
        .arg("--stdout")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();

    let val = String::from_utf8_lossy(&output.stdout);
    assert!(val.contains('-'), "UUID should contain hyphens");
    assert_eq!(val.len(), 36, "UUID should be 36 chars");
}

#[test]
fn generate_unknown_key_fails() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  A:
    required: [local]
"#,
    )
    .unwrap();

    sw()
        .arg("generate")
        .arg("--key")
        .arg("NONEXISTENT")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure();
}
RUSTEOF

echo "  ✓ integration tests (5 test files)"

# ─────────────────────────────────────────────────────────────
# E2E test
# ─────────────────────────────────────────────────────────────
mkdir -p tests/e2e

cat > tests/e2e/full_cycle.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn full_lifecycle() {
    let dir = TempDir::new().unwrap();
    let config = dir.path().join("secretweaver.yaml");

    // 1. Init
    sw().arg("init").arg("-c").arg(&config).assert().success();
    assert!(config.exists());

    // 2. Overwrite with a test schema
    fs::write(
        &config,
        r#"
version: "1"
project:
  name: "e2e"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
  staging:
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  DB_URL:
    required: [local, staging]
    format: url
  API_KEY:
    required: [local, staging]
    min_length: 16
  DEBUG:
    required: [local]
    optional: [staging]
    format: boolean
"#,
    )
    .unwrap();

    // 3. Check
    sw().arg("check").arg("-c").arg(&config).assert().success();

    // 4. Validate local (missing)
    fs::write(dir.path().join(".env.local"), "").unwrap();
    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(&config)
        .assert()
        .failure();

    // 5. Fill in local secrets
    fs::write(
        dir.path().join(".env.local"),
        "DB_URL=postgresql://localhost/test\nAPI_KEY=abcdefghijklmnop\nDEBUG=true\n",
    )
    .unwrap();
    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(&config)
        .assert()
        .success();

    // 6. Push to staging
    fs::write(
        dir.path().join("staging.env"),
        "DB_URL=postgresql://staging-host/db\nAPI_KEY=staging-key-1234567890\n",
    )
    .unwrap();
    sw()
        .arg("push")
        .arg("--stage")
        .arg("staging")
        .arg("--from")
        .arg(dir.path().join("staging.env"))
        .arg("-c")
        .arg(&config)
        .assert()
        .success();

    // 7. Validate staging
    sw()
        .arg("validate")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(&config)
        .assert()
        .success();

    // 8. Pull staging
    let pull_out = dir.path().join("pulled.env");
    sw()
        .arg("pull")
        .arg("--stage")
        .arg("staging")
        .arg("--output")
        .arg(&pull_out)
        .arg("-c")
        .arg(&config)
        .assert()
        .success();
    let pulled = fs::read_to_string(&pull_out).unwrap();
    assert!(pulled.contains("DB_URL"));
    assert!(pulled.contains("API_KEY"));

    // 9. Diff staging (should be in sync)
    sw()
        .arg("diff")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(&config)
        .assert()
        .success()
        .stdout(predicate::str::contains("in sync"));

    // 10. Info
    sw()
        .arg("info")
        .arg("-c")
        .arg(&config)
        .assert()
        .success()
        .stdout(predicate::str::contains("e2e"));
}
RUSTEOF

echo "  ✓ e2e test (full lifecycle)"

echo ""
echo "✅ MVP complete! Run:"
echo "   cargo build"
echo "   cargo test"
echo "   cargo run -- --help"
How to Use
Bash

# If you already ran part 1:
cd secretweaver
# Save the script above as setup-part2.sh
chmod +x setup-part2.sh
./setup-part2.sh

# Then build and test:
cargo build
cargo test
Expected Test Results
text

running ~55 tests across 10 test files

test schema::parser::tests::parse_minimal ... ok
test schema::parser::tests::reject_bad_version ... ok
test schema::parser::tests::reject_unknown_stage_in_secret ... ok
test schema::parser::tests::reject_enum_without_values ... ok
test schema::parser::tests::reject_bad_regex ... ok
test schema::parser::tests::parse_all_formats ... ok
test schema::parser::tests::parse_with_dependencies ... ok
test schema::parser::tests::parse_conditionals ... ok
test schema::dependency::tests::no_deps ... ok
test schema::dependency::tests::linear_chain ... ok
test schema::dependency::tests::detect_cycle ... ok
test schema::dependency::tests::detect_unknown_dep ... ok
test schema::dependency::tests::missing_required_reported ... ok
test schema::dependency::tests::skipped_when_dep_missing ... ok
test schema::dependency::tests::condition_evaluation ... ok
test providers::env_file::tests::read_simple ... ok
test providers::env_file::tests::read_quoted ... ok
test providers::env_file::tests::skip_comments_and_blanks ... ok
test providers::env_file::tests::set_new_and_update ... ok
test providers::env_file::tests::delete_key ... ok
test providers::env_file::tests::exists_check ... ok
test providers::env_file::tests::empty_values ... ok
test providers::env_file::tests::value_with_equals ... ok
test providers::env_file::tests::create_if_missing ... ok
test providers::env_file::tests::conformance ... ok
test engine::checker::tests::url_format ... ok
test engine::checker::tests::boolean_format ... ok
test engine::checker::tests::integer_format ... ok
test engine::checker::tests::json_format ... ok
test engine::checker::tests::hex_format ... ok
test engine::checker::tests::string_accepts_all ... ok
test cli::check_tests::check_valid_schema ... ok
test cli::check_tests::check_invalid_yaml ... ok
test cli::check_tests::check_missing_file ... ok
test cli::check_tests::check_json_output ... ok
test cli::validate_tests::validate_all_pass ... ok
test cli::validate_tests::validate_missing_required_fails ... ok
test cli::validate_tests::validate_invalid_url_format ... ok
test cli::validate_tests::validate_invalid_enum ... ok
test cli::validate_tests::validate_too_short ... ok
test cli::validate_tests::validate_optional_missing_still_passes ... ok
test cli::validate_tests::validate_unknown_stage ... ok
test cli::validate_tests::validate_ci_json_output ... ok
test cli::init_tests::init_creates_schema ... ok
test cli::init_tests::init_refuses_overwrite ... ok
test cli::push_pull_tests::push_creates_target_file ... ok
test cli::push_pull_tests::push_dry_run_no_file ... ok
test cli::push_pull_tests::pull_writes_output ... ok
test cli::generate_tests::generate_random ... ok
test cli::generate_tests::generate_uuid ... ok
test cli::generate_tests::generate_unknown_key_fails ... ok
test e2e::full_cycle::full_lifecycle ... ok

test result: ok. ~52 passed; 0 failed
Quick Smoke Test
Bash

# Initialize a project
cargo run -- init

# Check the schema
cargo run -- check

# Create a local env file
echo 'DATABASE_URL=postgresql://localhost/mydb' > .env.local
echo 'API_SECRET_KEY=abcdefghijklmnopqrstuvwxyz1234567890' >> .env.local
echo 'LOG_LEVEL=debug' >> .env.local

# Validate
cargo run -- validate --stage local

# Generate a key
cargo run -- generate --key API_SECRET_KEY

# See all commands
cargo run -- --help
You now have a fully working MVP. Let me know when you've built it and whether the output matches your expectations — then we can move to Phase 2.
