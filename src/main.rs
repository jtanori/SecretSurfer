//! `secretweaver` — CLI for schema-driven development secrets management.
//!
//! Exit codes (the machine-facing contract used by CI/CD):
//! - `0` — success / validation passed
//! - `1` — generic failure / validation failed

use anyhow::{Context, Result};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;
use colored::*;
use std::collections::HashMap;
use std::io;
use std::os::darwin::fs::MetadataExt;
use std::path::{Path, PathBuf};

use secretweaver::engine::checker;
use secretweaver::engine::orchestrator::Orchestrator;
use secretweaver::providers;
use secretweaver::providers::traits::SecretProvider;
use secretweaver::schema::dependency::{DependencyGraph, ValidationIssue};
use secretweaver::schema::parser;
use secretweaver::schema::types::{ProviderConfig, SecretDefinition, SecretWeaverSchema};
use secretweaver::stage::resolver::{self, SecretRequirement};

// ─── CLI Definition ──────────────────────────────────────────

#[derive(Parser)]
#[command(
    name = "secretweaver",
    version,
    about = "Schema-driven development secrets management",
    long_about = "SecretWeaver manages your development secrets across stages, platforms \
                  and environments using a declarative schema (secretweaver.yaml)."
)]
struct Cli {
    /// Path to the schema file.
    #[arg(short = 'c', long, default_value = "secretweaver.yaml", global = true)]
    config: String,

    /// Output format.
    #[arg(short, long, default_value = "human", global = true)]
    format: OutputFormat,

    /// Accepted for compatibility; the CLI is always non-interactive (currently no effect).
    #[arg(long, env = "CI", global = true)]
    ci: bool,

    /// Verbose output.
    #[arg(short, long, global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum OutputFormat {
    Human,
    Json,
    /// GitHub Actions workflow commands (::error, ::warning).
    GithubActions,
}

/// Behavior when the example file already exists.
#[derive(Copy, Clone, Debug, ValueEnum, PartialEq, Eq)]
#[value(rename_all = "kebab-case")]
enum ExampleExistsMode {
    /// Keep the existing file unchanged.
    Keep,
    /// Merge new keys, preserving existing ones.
    Merge,
    /// Replace the file entirely.
    Overwrite,
}

/// Behavior when import finds conflicting keys.
#[derive(Copy, Clone, Debug, ValueEnum, PartialEq, Eq)]
#[value(rename_all = "kebab-case")]
enum ImportConflictMode {
    /// Keep existing values (default).
    Keep,
    /// Overwrite only the keys specified via --overwrite-keys.
    OverwriteSelected,
    /// Abort the import.
    Cancel,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a new secretweaver.yaml schema file.
    Init,
    /// Validate the schema file itself.
    Check,
    /// Validate the secrets of a stage against the schema.
    Validate {
        /// Stage to validate.
        #[arg(short, long)]
        stage: String,
        /// Also fail on warnings.
        #[arg(long)]
        strict: bool,
    },
    /// Push secrets from a .env file (or the stage's env file) to the stage provider.
    Push {
        /// Stage to push to.
        #[arg(short, long)]
        stage: String,
        /// Source .env file. Defaults to the stage's configured env file.
        #[arg(long)]
        from: Option<String>,
        /// Show what would be pushed without changing anything.
        #[arg(long)]
        dry_run: bool,
        /// Push source keys that are not declared in the schema (default: refused)
        #[arg(long)]
        allow_undeclared: bool,
    },
    /// Pull secrets from the stage provider into a .env file.
    Pull {
        /// Stage to pull from.
        #[arg(short, long)]
        stage: String,
        /// Output file (defaults to .env.<stage> next to the schema).
        #[arg(short, long)]
        output: Option<String>,
    },
    /// List the secrets relevant to a stage (values masked unless --show-values).
    List {
        /// Stage to list.
        #[arg(short, long)]
        stage: String,
        /// Show actual values (dangerous).
        #[arg(long)]
        show_values: bool,
    },
    /// Generate a secret value according to the schema's `generate` block.
    Generate {
        /// Secret name from the schema.
        #[arg(short, long)]
        key: String,
        /// Print only the raw value (for scripting).
        #[arg(long)]
        stdout: bool,
    },
    /// Show differences between the schema and the stage provider.
    Diff {
        /// Stage to diff.
        #[arg(short, long)]
        stage: String,
    },
    /// Show schema metadata (project, stages, secrets, groups).
    Info,
    /// Create or update a .env.example file with safe placeholders for all secrets.
    Example {
        /// Output file path (defaults to .env.example next to the schema).
        #[arg(long)]
        output: Option<String>,
        /// Preview the proposed .env.example without writing.
        #[arg(long)]
        preview: bool,
        /// If file exists: keep (default), merge, or overwrite.
        #[arg(long, value_enum, default_value = "keep")]
        if_exists: ExampleExistsMode,
    },
    /// Import secrets from a .env file or stdin, previewing keys and conflicts.
    ImportEnv {
        /// Source .env file (or stdin if omitted).
        #[arg(short = 'i', long)]
        from: Option<String>,
        /// Preview keys and conflicts without writing.
        #[arg(long)]
        preview: bool,
        /// Keep existing values (default), overwrite selected keys, or cancel.
        #[arg(long, value_enum, default_value = "keep")]
        on_conflict: ImportConflictMode,
        /// Keys to overwrite when on_conflict=overwrite-selected (comma-separated).
        #[arg(long)]
        overwrite_keys: Option<String>,
        /// Skip confirmation prompt (use with --preview to script).
        #[arg(long)]
        no_confirm: bool,
    },
    /// Print a shell completion script to stdout (bash, zsh, fish, powershell, elvish).
    Completions {
        /// Target shell.
        #[arg(value_enum)]
        shell: Shell,
    },
}

// ─── Main ────────────────────────────────────────────────────

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let code = match run(cli).await {
        Ok(c) => c,
        Err(e) => {
            eprintln!(
                "{} {}",
                "Error:".red().bold(),
                sanitize_display(&e.to_string())
            );
            1
        }
    };
    std::process::exit(code);
}

async fn run(cli: Cli) -> Result<i32> {
    if cli.verbose {
        eprintln!(
            "verbose: config={} format={:?} ci={}",
            sanitize_display(&cli.config),
            cli.format,
            cli.ci
        );
    }

    match cli.command {
        Commands::Init => cmd_init(&cli.config),
        Commands::Check => cmd_check(&cli.config, &cli.format),
        Commands::Validate { stage, strict } => {
            cmd_validate(&cli.config, &stage, strict, &cli.format).await
        }
        Commands::Push {
            stage,
            from,
            dry_run,
            allow_undeclared,
        } => cmd_push(&cli.config, &stage, from, dry_run, allow_undeclared).await,
        Commands::Pull { stage, output } => cmd_pull(&cli.config, &stage, output).await,
        Commands::List { stage, show_values } => cmd_list(&cli.config, &stage, show_values).await,
        Commands::Generate { key, stdout } => cmd_generate(&cli.config, &key, stdout),
        Commands::Diff { stage } => cmd_diff(&cli.config, &stage).await,
        Commands::Info => cmd_info(&cli.config),
        Commands::Example {
            output,
            preview,
            if_exists,
        } => cmd_example(&cli.config, output, preview, if_exists).await,
        Commands::ImportEnv {
            from,
            preview,
            on_conflict,
            overwrite_keys,
            no_confirm,
        } => {
            cmd_import_env(
                &cli.config,
                from,
                preview,
                on_conflict,
                overwrite_keys,
                no_confirm,
            )
            .await
        }
        Commands::Completions { shell } => cmd_completions(shell),
    }
}

// ─── Helpers ─────────────────────────────────────────────────

/// Effective requirements for a stage, including inherited stages
/// (`inherits_from`, resolved base-first). Unknown stages yield an empty map
/// — the provider lookup for the stage will surface the error.
fn effective_for(schema: &SecretWeaverSchema, stage: &str) -> HashMap<String, SecretRequirement> {
    resolver::effective_requirements(schema, stage).unwrap_or_default()
}

/// Effective `default:` for a secret on `stage`: child-stage defaults win,
/// then parents base-first. Returns None when no default applies anywhere
/// in the chain.
fn effective_default<'m>(def: &'m SecretDefinition, chain: &[String]) -> Option<&'m String> {
    for chain_stage in chain.iter().rev() {
        if let Some(value) = def.default.get(chain_stage) {
            return Some(value);
        }
    }
    None
}

/// The effective requirement (required/optional) of `def` for `stage`.
fn requirement_for<'a>(
    effective: &'a HashMap<String, SecretRequirement>,
    name: &str,
) -> Option<&'a SecretRequirement> {
    effective.get(name)
}

fn config_path(path: &str) -> &Path {
    Path::new(path)
}

fn schema_dir(path: &str) -> PathBuf {
    providers::schema_dir_of(config_path(path))
}

fn load_schema(path: &str) -> Result<SecretWeaverSchema> {
    parser::load_schema(config_path(path))
}

/// Build the multi-provider orchestrator for a stage (FR-PRV-7): every
/// provider of the stage's effective chain (base first), each skipped with
/// a named ⚠ warning when construction fails (missing credentials,
/// invalid configuration, ...). An error when no provider is usable.
///
/// Returns the resolved configs alongside the orchestrator, aligned with
/// its provider order (the push plan prints per-provider targets).
fn schema_uses_explicit_destinations(schema: &SecretWeaverSchema) -> bool {
    schema
        .secrets
        .values()
        .any(|secret| secret.destinations.is_some())
}

fn build_orchestrator(
    schema: &SecretWeaverSchema,
    schema_dir: &Path,
    stage: &str,
) -> Result<(Orchestrator, Vec<ProviderConfig>, Vec<String>)> {
    if schema_uses_explicit_destinations(schema) {
        anyhow::bail!(
            "this schema contains explicit provider destinations, but routed provider operations are not enabled in this milestone; no provider was contacted"
        );
    }
    let mut usable: Vec<Box<dyn SecretProvider>> = Vec::new();
    let mut configs: Vec<ProviderConfig> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    for cfg in resolver::effective_providers(schema, stage)? {
        let display_name = cfg.display_name();
        let resolved = providers::resolve_against_schema_dir(schema_dir, &cfg);
        match providers::create_provider(&resolved, &schema.secrets) {
            Ok(p) => {
                usable.push(p);
                configs.push(resolved);
            }
            Err(e) => {
                eprintln!(
                    "⚠ Provider {} skipped: {}",
                    sanitize_display(&display_name),
                    sanitize_display(&e.to_string())
                );
                skipped.push(display_name);
            }
        }
    }
    if usable.is_empty() {
        anyhow::bail!("No usable providers for stage '{}'", stage);
    }
    Ok((Orchestrator::new(usable), configs, skipped))
}

/// A read command that silently skipped a provider produces an incomplete
/// report. For `validate`/`diff` silence would read as success, so the run is
/// failed with a message naming every skipped provider (FR-PRV-7).
fn fail_if_skipped(stage: &str, skipped: &[String]) -> Result<()> {
    if skipped.is_empty() {
        return Ok(());
    }
    anyhow::bail!(
        "stage '{}': {} provider(s) could not be used and were skipped ({}), so this report is \
         incomplete. Fix the provider configuration or credentials above and re-run.",
        stage,
        skipped.len(),
        skipped.join(", ")
    )
}

// ─── init ────────────────────────────────────────────────────

fn cmd_init(config: &str) -> Result<i32> {
    if Path::new(config).exists() {
        println!(
            "{} {} already exists",
            "⚠".yellow(),
            sanitize_display(config)
        );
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

    std::fs::write(config, template)?;
    println!("{} Created {}", "✓".green(), sanitize_display(config));
    println!();
    println!("Next steps:");
    println!(
        "  1. Edit {} to define your secrets",
        sanitize_display(config)
    );
    println!("  2. Create your .env.local with actual values");
    println!("  3. Run: secretweaver validate --stage local");
    Ok(0)
}

// ─── check ───────────────────────────────────────────────────

fn cmd_check(config: &str, format: &OutputFormat) -> Result<i32> {
    match load_schema(config) {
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
                OutputFormat::GithubActions => {
                    // SW-11 bullet (implemented in PR-A): errors and
                    // warnings become workflow annotations; a clean
                    // schema emits nothing and the exit code (0) carries
                    // the status. Exit-code semantics are unchanged.
                    if let Err(e) = DependencyGraph::build(&schema) {
                        println!(
                            "::warning title=SecretWeaver::check: {}",
                            escape_workflow_command(&sanitize_display(&e.to_string()))
                        );
                    }
                }
                _ => {
                    println!("{} Schema is valid", "✓".green().bold());
                    println!("  Project:  {}", sanitize_display(&schema.project.name));
                    println!(
                        "  Stages:   {}",
                        sanitize_display(
                            &schema.stages.keys().cloned().collect::<Vec<_>>().join(", ")
                        )
                    );
                    println!("  Secrets:  {} defined", schema.secrets.len());
                    println!("  Groups:   {} defined", schema.groups.len());
                    let routed_secrets = schema
                        .secrets
                        .values()
                        .filter(|secret| secret.destinations.is_some())
                        .count();
                    if routed_secrets > 0 {
                        println!(
                            "  Routing:  {} secret(s) use explicit destinations",
                            routed_secrets
                        );
                    }

                    match DependencyGraph::build(&schema) {
                        Ok(g) => {
                            println!(
                                "  Deps:     {} nodes, no cycles",
                                g.topological_sort().len()
                            );
                        }
                        Err(e) => {
                            println!(
                                "  Deps:     {} {}",
                                "⚠".yellow(),
                                sanitize_display(&e.to_string())
                            );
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
                OutputFormat::GithubActions => {
                    println!(
                        "::error title=SecretWeaver::check: {}",
                        escape_workflow_command(&sanitize_display(&e.to_string()))
                    );
                }
                _ => {
                    println!("{} Schema validation failed", "✗".red().bold());
                    // Review F1: SchemaErrors carries one message per
                    // problem — sanitize each on its own line (SW-03 stays
                    // intact per message) so the separator never degrades
                    // into a literal `?`.
                    match e.downcast_ref::<parser::SchemaErrors>() {
                        Some(errs) => {
                            for msg in &errs.0 {
                                println!("  {}", sanitize_display(msg));
                            }
                        }
                        None => println!("  {}", sanitize_display(&e.to_string())),
                    }
                }
            }
            Ok(1)
        }
    }
}

// ─── validate ────────────────────────────────────────────────

async fn cmd_validate(
    config: &str,
    stage: &str,
    strict: bool,
    format: &OutputFormat,
) -> Result<i32> {
    let schema = load_schema(config)?;
    let (orch, _, skipped) = build_orchestrator(&schema, &schema_dir(config), stage)?;
    fail_if_skipped(stage, &skipped)?;
    // Decision D2 (plans/phase-2-completion.md): `validate` reads the
    // merged view across the stage's providers — later providers override
    // earlier ones — with write-only keys masked.
    let secrets = orch
        .get_all_merged()
        .await
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    let masked: std::collections::HashSet<String> = secrets
        .iter()
        .filter(|s| {
            s.metadata
                .get("write_only")
                .map(|v| v == "true")
                .unwrap_or(false)
        })
        .map(|s| s.key.clone())
        .collect();
    let present: HashMap<String, String> = secrets.into_iter().map(|s| (s.key, s.value)).collect();
    // #117: the human renderer needs the presence set; `validate_present`
    // takes ownership of the value map, so snapshot the keys first.
    let present_keys: std::collections::HashSet<String> = present.keys().cloned().collect();
    let report = checker::validate_present(&schema, stage, present, &masked)?;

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
                    escape_workflow_property(&sanitize_display(issue.secret_name())),
                    escape_workflow_command(&sanitize_display(&format_issue(issue)))
                );
            }
        }
        OutputFormat::Human => {
            let effective = effective_for(&schema, stage);
            // Review F2: the presence listing and `effective_requirements`
            // must share one inheritance chain — the checker resolves
            // `required_when` through the chain as well, so a predicate on
            // the requested stage alone loses inherited conditional keys.
            let chain = resolver::inheritance_chain(&schema, stage)
                .unwrap_or_else(|_| vec![stage.to_string()]);

            println!(
                "{}",
                format!("Validation Report: {}", sanitize_display(stage))
                    .bold()
                    .underline()
            );
            println!();

            for (name, def) in &schema.secrets {
                let is_required = requirement_for(&effective, name)
                    .map(|r| r.is_required())
                    .unwrap_or(false);
                let is_optional =
                    requirement_for(&effective, name) == Some(&SecretRequirement::Optional);
                // #117: a `required_when` secret that applies to this stage
                // belongs in the presence listing too; previously it was
                // skipped whenever it had produced no issue. Review F2:
                // applicability is chain-based, like `effective_for` and the
                // checker, not a match on the requested stage alone.
                let is_conditional = def
                    .required_when
                    .iter()
                    .any(|rw| rw.stages.iter().any(|s| chain.iter().any(|c| c == s)));

                let issues: Vec<&ValidationIssue> = report
                    .issues
                    .iter()
                    .filter(|i| i.secret_name() == name.as_str())
                    .collect();
                if !is_required && !is_optional && !is_conditional && issues.is_empty() {
                    continue;
                }
                // Review F3: render every issue of the secret, one line
                // each, so the header's error count matches the ✗ lines and
                // no second unmet condition is silently dropped.
                for i in &issues {
                    if i.is_error() {
                        println!(
                            "  {} {:<25} {}",
                            "✗".red(),
                            sanitize_display(name),
                            sanitize_display(&format_issue(i))
                        );
                    } else {
                        println!(
                            "  {} {:<25} {}",
                            "○".yellow(),
                            sanitize_display(name),
                            sanitize_display(&format_issue(i))
                        );
                    }
                }
                if issues.is_empty() {
                    let tag = if is_required {
                        "required"
                    } else if is_optional {
                        "optional"
                    } else {
                        "conditional"
                    };
                    // #117: presence is read from the merged provider
                    // view (`present`), not inferred from the absence of
                    // an issue. `○` marks an absent key so an optional
                    // secret that is not configured never reads as
                    // "present".
                    if present_keys.contains(name.as_str()) {
                        println!(
                            "  {} {:<25} present ({})",
                            "✓".green(),
                            sanitize_display(name),
                            tag
                        );
                    } else {
                        println!(
                            "  {} {:<25} absent ({})",
                            "○".yellow(),
                            sanitize_display(name),
                            tag
                        );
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

fn format_issue(issue: &ValidationIssue) -> String {
    match issue {
        ValidationIssue::Missing { .. } => "MISSING (required)".to_string(),
        ValidationIssue::ConditionalMissing { condition, .. } => {
            format!("MISSING (condition: {})", condition)
        }
        ValidationIssue::SkippedDueToDependency { missing_dep, .. } => {
            format!("skipped ({} not set)", missing_dep)
        }
        ValidationIssue::InvalidFormat {
            expected, got_len, ..
        } => {
            format!(
                "invalid format: expected {} (value redacted: len={})",
                expected, got_len
            )
        }
        ValidationIssue::PatternMismatch { pattern, .. } => {
            format!("pattern mismatch: {}", pattern)
        }
        ValidationIssue::TooShort { min, actual, .. } => {
            format!("too short: {} < {}", actual, min)
        }
        ValidationIssue::TooLong { max, actual, .. } => {
            format!("too long: {} > {}", actual, max)
        }
        ValidationIssue::InvalidEnum {
            allowed, got_len, ..
        } => {
            format!(
                "invalid enum: value not in [{}] (value redacted: len={})",
                allowed.join(", "),
                got_len
            )
        }
    }
}

// ─── output safety (SW-03, #104) ─────────────────────────────
//
// One safe-display boundary: every sink that renders user-controlled
// strings passes them through `sanitize_display`, and the GitHub
// workflow emitter layers command/property encoding on top (encoding
// alone leaves ESC and other controls untouched).

/// Replace every C0 control (U+0000–U+001F, incl. ESC), DEL and C1
/// (U+0080–U+009F) with `?`. Runs first, on every user-controlled string.
fn sanitize_display(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// Workflow-command **message** encoding: `%` first, then CR and LF.
fn escape_workflow_command(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Workflow **annotation-property** encoding (title): `%` first, then CR,
/// LF, `:` and `,` (property lists parse on `:` and `,`; without these a
/// hostile key can forge or split properties).
fn escape_workflow_property(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
        .replace(':', "%3A")
        .replace(',', "%2C")
}

// ─── push ────────────────────────────────────────────────────

async fn cmd_push(
    config: &str,
    stage: &str,
    from: Option<String>,
    dry_run: bool,
    allow_undeclared: bool,
) -> Result<i32> {
    let schema = load_schema(config)?;
    if schema_uses_explicit_destinations(&schema) {
        anyhow::bail!(
            "this schema contains explicit provider destinations, but routed push is not enabled in this milestone; no provider was contacted"
        );
    }
    let schema_dir = schema_dir(config);
    // Dry-run never touches providers (FR-PRV-7): the plan is built from
    // provider *configs* so it prints without credentials. Real pushes fan
    // out through the orchestrator (one write per provider).
    let plan_cfgs: Vec<ProviderConfig> = resolver::effective_providers(&schema, stage)?
        .into_iter()
        .map(|c| providers::resolve_against_schema_dir(&schema_dir, &c))
        .collect();
    let push_setup = if dry_run {
        None
    } else {
        Some(build_orchestrator(&schema, &schema_dir, stage)?)
    };

    // `--from` is resolved against the caller's CWD; the schema's own
    // provider path is resolved against the schema directory. The default
    // source is the nearest configured env-file path: searched from the
    // requested stage toward its ancestors (review 6947314774 — base-first
    // order would hand an ancestor's file the win) and at any position
    // within a stage's provider list (review 6946832606 — a write-only
    // provider listed first must not send the search to ./.env). `.env` is
    // the fallback only when no stage in the chain configures an env_file
    // provider. (A stage with no providers at all errors above, when the
    // plan configs are resolved.)
    let source_path = match from {
        Some(path) => path,
        None => resolver::inheritance_chain(&schema, stage)?
            .iter()
            .rev()
            .find_map(|s| {
                schema.stages[s].providers.iter().find_map(|c| match c {
                    ProviderConfig::EnvFile { path, .. } => {
                        let p = PathBuf::from(path);
                        Some(if p.is_absolute() {
                            path.clone()
                        } else {
                            schema_dir.join(p).to_string_lossy().into_owned()
                        })
                    }
                    _ => None,
                })
            })
            .unwrap_or_else(|| ".env".to_string()),
    };

    let source = providers::env_file::EnvFileProvider::new(source_path.clone(), false);
    let secrets = source
        .get_all()
        .await
        .map_err(|e| anyhow::anyhow!("{}", e))?;

    // SW-05 part 2 (#106): refuse-by-default across providers — source
    // keys absent from the schema fail the push unless --allow-undeclared
    // deliberately opts out of schema enforcement.
    if !allow_undeclared {
        let mut undeclared: Vec<String> = secrets
            .iter()
            .filter(|s| !schema.secrets.contains_key(&s.key))
            .map(|s| s.key.clone())
            .collect();
        undeclared.sort();
        undeclared.dedup();
        if !undeclared.is_empty() {
            return Err(anyhow::anyhow!(
                "secret(s) not declared in the schema: {}; declare them in secretweaver.yaml or pass --allow-undeclared",
                undeclared.join(", ")
            ));
        }
    }

    // Never write a value that is not a real secret (the single predicate
    // behind reviews 5933483080/6940896610/6941819310/6945186505/6945786332):
    // placeholder text (G4) and empty values (I1), padded or not (J1/J2),
    // are stub shapes the tool's own warnings invite, and writing any of
    // them destroys the provider's copy. The guard fires no matter how
    // the value got into the file (a stale pre-fix pull, a hand edit, a
    // fixture). Mask text is refused everywhere; the empty half applies
    // only where a value is being protected (review 6946064618, L2):
    // `env_file` supports empty values (pull writes KEY="") and a file
    // never held a secret to destroy, so an env_file-only stage writes
    // them — any stage with a non-env_file provider keeps the strict rule.
    let empty_is_unwritable = plan_cfgs
        .iter()
        .any(|c| !matches!(c, ProviderConfig::EnvFile { .. }));
    let skip_reason = |value: &str| -> Option<&'static str> {
        match providers::unwritable_value_reason(value) {
            Some("empty") if !empty_is_unwritable => None,
            other => other,
        }
    };
    let (secrets, skipped): (Vec<_>, Vec<_>) = secrets
        .into_iter()
        .partition(|s| skip_reason(&s.value).is_none());
    let skipped_names: Vec<String> = skipped
        .iter()
        .map(|s| {
            let reason = skip_reason(&s.value).unwrap_or("?");
            format!(
                "{} ({})",
                sanitize_display(&s.key),
                sanitize_display(reason)
            )
        })
        .collect();
    if !skipped.is_empty() && !secrets.is_empty() {
        println!(
            "{} {} secret(s) skipped — the value is not a real secret: {}",
            "⚠".yellow(),
            skipped.len(),
            skipped_names.join(", ")
        );
    }

    if secrets.is_empty() {
        if !skipped.is_empty() {
            // A source with no real secret is a broken source, not an
            // empty one (H2, extended to empty values by I1): exiting 0
            // would let CI go green having written nothing. The wording
            // of this error is a stable interface — wrappers match on it.
            anyhow::bail!(
                "every value in {} is not a real secret: {}",
                source_path,
                skipped_names.join(", ")
            );
        }
        println!("No secrets found in {}", sanitize_display(&source_path));
        return Ok(0);
    }

    let multi = plan_cfgs.len() > 1;
    let provider_label = if multi {
        format!("{} providers", plan_cfgs.len())
    } else {
        plan_cfgs
            .first()
            .map(|c| c.type_name().to_string())
            .unwrap_or_else(|| "provider".to_string())
    };
    println!(
        "{} {} secrets to {} ({})...",
        if dry_run {
            "[DRY RUN] Would push"
        } else {
            "Pushing"
        },
        secrets.len(),
        provider_label,
        sanitize_display(stage)
    );

    // Per-provider plan target (scope + key_name) for each secret, for a
    // truthful dry-run plan and for the push lines. Resolved from the
    // provider config — never from a constructed provider (review nits on
    // #88/#90).
    let plan_target = |cfg: &ProviderConfig, key: &str| -> Option<String> {
        let def = schema.secrets.get(key);
        match cfg {
            ProviderConfig::GitHubActions { environment, .. } => {
                let opts = def.and_then(|d| d.provider_options.get("github_actions"));
                let scope = match (
                    opts.and_then(|o| o.scope.as_deref()),
                    environment.as_deref(),
                ) {
                    (Some("repository"), _) => "repository".to_string(),
                    (Some("environment"), Some(env)) => format!("environment '{env}'"),
                    (Some("environment"), None) => {
                        "environment (unconfigured — will fail)".to_string()
                    }
                    (_, Some(env)) => format!("environment '{env}'"),
                    (_, None) => "repository".to_string(),
                };
                let key_name = opts
                    .and_then(|o| o.key_name.clone())
                    .unwrap_or_else(|| key.to_string());
                Some(format!("{scope} · {key_name}"))
            }
            _ => None,
        }
    };

    let mut failed: usize = 0;
    for s in &secrets {
        if dry_run {
            for cfg in &plan_cfgs {
                let tail = match (multi, plan_target(cfg, &s.key)) {
                    (false, Some(target)) => format!("→ {}", sanitize_display(&target)),
                    (false, None) => String::new(),
                    (true, Some(target)) => {
                        format!("→ {}: {}", cfg.type_name(), sanitize_display(&target))
                    }
                    (true, None) => format!("→ {}", cfg.type_name()),
                };
                if tail.is_empty() {
                    println!(
                        "  {} {} [{}]",
                        "→".cyan(),
                        sanitize_display(&s.key),
                        "dry run".dimmed()
                    );
                } else {
                    println!(
                        "  {} {} {} [{}]",
                        "→".cyan(),
                        sanitize_display(&s.key),
                        tail.dimmed(),
                        "dry run".dimmed()
                    );
                }
            }
            continue;
        }
        let (orch, usable_cfgs, _) = push_setup.as_ref().expect("setup built for non-dry-run");
        for (i, (pname, result)) in orch
            .push_all(&s.key, &s.value)
            .await
            .into_iter()
            .enumerate()
        {
            let tail = match (multi, plan_target(&usable_cfgs[i], &s.key)) {
                (false, Some(target)) => format!("→ {}", sanitize_display(&target)),
                (false, None) => String::new(),
                (true, Some(target)) => format!(
                    "→ {}: {}",
                    sanitize_display(&pname),
                    sanitize_display(&target)
                ),
                (true, None) => format!("→ {}", sanitize_display(&pname)),
            };
            match result {
                Ok(res) => {
                    let tag = match res {
                        providers::traits::WriteResult::Created => "created".green(),
                        providers::traits::WriteResult::Updated => "updated".yellow(),
                        providers::traits::WriteResult::Unchanged => "unchanged".dimmed(),
                    };
                    if tail.is_empty() {
                        println!("  {} {} [{}]", "✓".green(), sanitize_display(&s.key), tag);
                    } else {
                        println!(
                            "  {} {} {} [{}]",
                            "✓".green(),
                            sanitize_display(&s.key),
                            tail.dimmed(),
                            tag
                        );
                    }
                }
                Err(e) => {
                    // A provider that fails is reported by name; the
                    // command exits 1 after all providers were attempted
                    // (FR-PRV-7).
                    failed += 1;
                    let err = sanitize_display(&e.to_string()).red();
                    if tail.is_empty() {
                        println!("  {} {} [{}]", "✗".red(), sanitize_display(&s.key), err);
                    } else {
                        println!(
                            "  {} {} {} [{}]",
                            "✗".red(),
                            sanitize_display(&s.key),
                            tail.dimmed(),
                            err
                        );
                    }
                }
            }
        }
    }

    if !dry_run {
        let skipped = &push_setup.as_ref().expect("setup built for non-dry-run").2;
        if failed > 0 {
            anyhow::bail!(
                "push failed for {} secret/provider pair(s); every provider was attempted",
                failed
            );
        }
        if !skipped.is_empty() {
            anyhow::bail!(
                "push incomplete: {} provider(s) were skipped ({}) and did not receive the \
                 secrets. Fix the warnings above and re-run.",
                skipped.len(),
                skipped.join(", ")
            );
        }
        println!("Done! {} secrets pushed.", secrets.len());
    }
    Ok(0)
}

// ─── pull ────────────────────────────────────────────────────

async fn cmd_pull(config: &str, stage: &str, output: Option<String>) -> Result<i32> {
    let schema = load_schema(config)?;
    let schema_dir = schema_dir(config);
    let (orch, _, skipped) = build_orchestrator(&schema, &schema_dir, stage)?;
    // A skipped provider means the pulled file would be missing keys it holds.
    fail_if_skipped(stage, &skipped)?;
    // Never read values from a write-only provider (FR-PRV-9): `pull`
    // merges the readable providers only.
    if orch.first_readable().is_none() {
        anyhow::bail!(
            "pull is not supported for the '{}' provider: secret values are write-only and can \
             never be read back. Seed local files from your team's `.env.<stage>` instead — e.g. \
             `secretweaver push --from .env.{} --stage {}`.",
            orch.provider_names().join(", "),
            stage,
            stage
        );
    }
    let (secrets, withheld) = orch
        .get_all_merged_readable_and_withheld()
        .await
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    if !withheld.is_empty() {
        let names: Vec<String> = withheld
            .iter()
            .map(|s| {
                let provider = s
                    .metadata
                    .get("provider")
                    .map(String::as_str)
                    .unwrap_or("?");
                format!(
                    "{} ({})",
                    sanitize_display(&s.key),
                    sanitize_display(provider)
                )
            })
            .collect();
        println!(
            "{} {} secret(s) not pulled — the provider will not return their values: {}",
            "⚠".yellow(),
            withheld.len(),
            names.join(", ")
        );
    }

    let out_path = output.unwrap_or_else(|| {
        schema_dir
            .join(format!(".env.{}", stage))
            .to_string_lossy()
            .into_owned()
    });
    let target = providers::env_file::EnvFileProvider::new(out_path.clone(), true);

    // A withheld key must not survive in the output file as a stale
    // *placeholder* (review 6940896610, G1): a `****` line would be pushed
    // back over the real secret by the next `push`. But the local file may
    // hold a real value a human typed for a key the provider won't return
    // — the normal workaround for a withheld key — and `pull` cannot
    // replace it, so deleting it destroys a human-entered secret (review
    // 6941819310, H1). Delete placeholder text only; leave anything else.
    for s in &withheld {
        if let Some(existing) = target
            .get(&s.key)
            .await
            .map_err(|e| anyhow::anyhow!("{}", e))?
        {
            if providers::is_mask_placeholder(&existing.value) {
                target
                    .delete(&s.key)
                    .await
                    .map_err(|e| anyhow::anyhow!("{}", e))?;
            }
        }
    }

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
        sanitize_display(&out_path)
    );
    Ok(0)
}

// ─── list ────────────────────────────────────────────────────

async fn cmd_list(config: &str, stage: &str, show_values: bool) -> Result<i32> {
    let schema = load_schema(config)?;
    let schema_dir = schema_dir(config);
    let (orch, _, skipped) = build_orchestrator(&schema, &schema_dir, stage)?;
    for name in &skipped {
        eprintln!(
            "⚠ Report is incomplete: provider {} was skipped and its keys are not shown.",
            sanitize_display(name)
        );
    }
    // Merged view across the stage's providers; write-only providers
    // contribute masked placeholders (FR-PRV-7).
    let secrets = orch
        .get_all_merged()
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

    println!(
        "{}",
        format!("Secrets for stage: {}", sanitize_display(stage)).bold()
    );
    println!(
        "{:<25} {:<18} {:<12} {}",
        "Key".bold(),
        "Status".bold(),
        "Sensitive".bold(),
        "Value".bold()
    );
    println!("{}", "─".repeat(70));

    let effective = effective_for(&schema, stage);
    let chain =
        resolver::inheritance_chain(&schema, stage).unwrap_or_else(|_| vec![stage.to_string()]);

    for (name, def) in &schema.secrets {
        let is_relevant = effective.contains_key(name);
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
        } else if let Some(default) = effective_default(def, &chain) {
            // SW-02 (#103): the default branch mirrors the value branch —
            // a sensitive default is masked unless --show-values.
            let shown = if def.sensitive && !show_values {
                "****".to_string()
            } else {
                format!("({})", default)
            };
            ("○ default".dimmed().to_string(), shown)
        } else {
            ("○ unset".dimmed().to_string(), "—".to_string())
        };

        let sens = if def.sensitive {
            "yes".red().to_string()
        } else {
            "no".to_string()
        };

        println!(
            "{:<25} {:<18} {:<12} {}",
            sanitize_display(name),
            status,
            sens,
            sanitize_display(&display_val)
        );
    }

    Ok(0)
}

// ─── generate ────────────────────────────────────────────────

fn cmd_generate(config: &str, key: &str, stdout: bool) -> Result<i32> {
    let schema = load_schema(config)?;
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
                    "base64" => "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+/",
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
            sanitize_display(key),
            value.len()
        );
        println!("  {}", value);
    }
    Ok(0)
}

fn generate_random(length: usize, charset: &str) -> String {
    use rand::RngExt;
    let chars: Vec<char> = charset.chars().collect();
    let mut rng = rand::rng();
    (0..length)
        .map(|_| chars[rng.random_range(0..chars.len())])
        .collect()
}

// ─── diff ────────────────────────────────────────────────────

async fn cmd_diff(config: &str, stage: &str) -> Result<i32> {
    let schema = load_schema(config)?;
    let schema_dir = schema_dir(config);
    let (orch, _, skipped) = build_orchestrator(&schema, &schema_dir, stage)?;
    fail_if_skipped(stage, &skipped)?;
    // Union of the keys across the stage's providers (FR-PRV-7).
    let keys = orch
        .list_all_keys()
        .await
        .map_err(|e| anyhow::anyhow!("{}", e))?;

    let mut missing = Vec::new();
    let mut extras = Vec::new();

    let effective = effective_for(&schema, stage);

    for name in schema.secrets.keys() {
        if !effective.contains_key(name) {
            continue;
        }
        if keys.contains(name) {
            continue;
        }
        let tag = if effective
            .get(name)
            .map(|r| r.is_required())
            .unwrap_or(false)
        {
            "required"
        } else {
            "optional"
        };
        missing.push(format!(
            "  + {} [MISSING ({})]",
            sanitize_display(name),
            sanitize_display(tag)
        ));
    }

    for key in &keys {
        if !schema.secrets.contains_key(key) {
            extras.push(format!("  - {} [NOT IN SCHEMA]", sanitize_display(key)));
        }
    }

    println!(
        "{}",
        format!("Diff for stage '{}'", sanitize_display(stage)).bold()
    );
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

fn cmd_info(config: &str) -> Result<i32> {
    let schema = load_schema(config)?;

    println!("{}", "SecretWeaver Schema Info".bold().underline());
    println!();
    println!("  Project:     {}", sanitize_display(&schema.project.name));
    if !schema.project.description.is_empty() {
        println!(
            "  Description: {}",
            sanitize_display(&schema.project.description)
        );
    }
    println!();

    println!("  {}", "Stages:".bold());
    for (name, cfg) in &schema.stages {
        // FR-SCH-7: when the stage omits `providers`, show what the chain
        // supplies — every effective provider (base first, child last),
        // each marked `(inherited)` — never an empty `[]`.
        let provider_names: Vec<String> = if cfg.providers.is_empty() {
            resolver::effective_providers(&schema, name)?
                .iter()
                .map(|p| format!("{} (inherited)", p.display_name()))
                .collect()
        } else {
            cfg.providers.iter().map(|p| p.display_name()).collect()
        };
        let inherited = cfg
            .inherits_from
            .as_deref()
            .map(|p| format!(" ← {}", sanitize_display(p)))
            .unwrap_or_default();
        let desc = if cfg.description.is_empty() {
            String::new()
        } else {
            format!(" — {}", sanitize_display(&cfg.description))
        };
        println!(
            "    {} {} [{}]{}{}",
            "•".cyan(),
            sanitize_display(name),
            sanitize_display(&provider_names.join(", ")),
            inherited.dimmed(),
            sanitize_display(&desc)
        );
    }
    println!();
    println!("  {}", "Secrets:".bold());
    let mut required_count = 0;
    let mut optional_count = 0;
    let mut sensitive_count = 0;

    for (name, def) in &schema.secrets {
        let mut stages: Vec<String> = def
            .required
            .iter()
            .cloned()
            .chain(def.optional.iter().map(|s| format!("{}?", s)))
            .collect();
        // #119: a conditional-only secret must not render as `[]` (which
        // reads as "belongs to no stage"). A single rule reads inline
        // (`stage when condition`); multiple rules summarize as
        // `conditional: N rules`, with the detail left to `check`/`validate`.
        // Review F4: a mixed secret appends `+N conditional` instead of
        // hiding the rules behind a complete-looking stage list.
        if !def.required_when.is_empty() {
            if stages.is_empty() {
                if let [rule] = def.required_when.as_slice() {
                    stages.push(format!(
                        "{} when {}",
                        rule.stages.join(", "),
                        rule.condition
                    ));
                } else {
                    stages.push(format!("conditional: {} rules", def.required_when.len()));
                }
            } else {
                stages.push(format!("+{} conditional", def.required_when.len()));
            }
        }
        let sens = if def.sensitive { " 🔒" } else { "" };
        println!(
            "    {} {:<25} {} [{}]{}",
            "•".cyan(),
            sanitize_display(name),
            def.format,
            sanitize_display(&stages.join(", ")),
            sens
        );
        let mut provider_opts: Vec<_> = def.provider_options.iter().collect();
        provider_opts.sort_by(|a, b| a.0.cmp(b.0));
        if let Some(destinations) = &def.destinations {
            for (stage_name, provider_id) in destinations {
                println!(
                    "      {} destination: {} → {}",
                    "↳".dimmed(),
                    sanitize_display(stage_name),
                    sanitize_display(provider_id)
                );
            }
        }
        for (provider, opts) in provider_opts {
            let mut subopts: Vec<String> = Vec::new();
            if let Some(key_name) = &opts.key_name {
                subopts.push(format!("key={}", sanitize_display(key_name)));
            }
            if let Some(scope) = &opts.scope {
                subopts.push(format!("scope={}", sanitize_display(scope)));
            }
            if !subopts.is_empty() {
                println!(
                    "      {} provider_options: {}",
                    "↳".dimmed(),
                    format!("{}({})", sanitize_display(provider), subopts.join(", ")).dimmed()
                );
            }
        }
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
                sanitize_display(name),
                grp.secrets.len()
            );
        }
    }

    Ok(0)
}

// ─── completions ─────────────────────────────────────────────

/// Write the completion script for `shell` to stdout.
///
/// The script is generated at runtime from the same `clap` definition that
/// parses the CLI, so completions can never drift from the real commands and
/// flags. Nothing but the script goes to stdout — diagnostics belong on stderr.
fn cmd_completions(shell: Shell) -> Result<i32> {
    let mut cmd = Cli::command();
    let bin_name = cmd.get_name().to_string();
    let mut out = io::stdout().lock();
    clap_complete::generate(shell, &mut cmd, bin_name, &mut out);
    Ok(0)
}

/// Create or update a .env.example file with safe placeholders for all secrets.
async fn cmd_example(
    config: &str,
    output: Option<String>,
    preview: bool,
    if_exists: ExampleExistsMode,
) -> Result<i32> {
    use secretweaver::schema::types::SecretFormat;
    use std::fs;
    use std::path::{Path, PathBuf};

    let config_dir = Path::new(config).parent().unwrap_or(Path::new("."));
    let schema = parser::load_schema(config_path(config))?;

    // Determine output path
    let out_path = output
        .map(PathBuf::from)
        .unwrap_or_else(|| config_dir.join(".env.example"));

    // Generate the .env.example content
    let mut content = String::new();
    content.push_str("# Generated by secretweaver example\n");
    content.push_str("# All values are placeholders — replace with real values\n\n");

    for (name, def) in &schema.secrets {
        let placeholder = if def.sensitive {
            "<redacted>"
        } else {
            match def.example.as_deref() {
                Some(ex) if !ex.is_empty() && !ex.contains('\n') => ex,
                _ => match def.format {
                    SecretFormat::Url => "https://example.com",
                    SecretFormat::Base64 => "YmFzZTY0LWVuY29kZWQ=",
                    SecretFormat::Hex => "6865782d656e636f646564",
                    SecretFormat::Json => "{}",
                    SecretFormat::Enum => {
                        if !def.enum_values.is_empty() {
                            // Use first enum value, ensure it's single-line
                            let val = &def.enum_values[0];
                            if val.contains('\n') {
                                "placeholder-value"
                            } else {
                                val
                            }
                        } else {
                            "value"
                        }
                    }
                    SecretFormat::Pem => {
                        "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----"
                    }
                    _ => "placeholder-value",
                },
            }
        };
        content.push_str(&format!("{}={}\n", name, placeholder));
    }

    // Handle existing file
    if out_path.exists() {
        match if_exists {
            ExampleExistsMode::Keep => {
                println!("File exists, keeping unchanged: {}", out_path.display());
                return Ok(0);
            }
            // Merge is not implemented; defer to follow-up per CodeRabbit review
            ExampleExistsMode::Merge => {
                return Err(anyhow::anyhow!(
                    "merge mode is not yet implemented; use --if-exists=keep or --if-exists=overwrite"
                ));
            }
            ExampleExistsMode::Overwrite => {}
        }
    }

    if preview {
        println!("--- Preview of {} ---", out_path.display());
        println!("{}", content);
        println!("--- End preview ---");
        return Ok(0);
    }

    // Write the file using safe replacement (atomic, no symlink following)
    // This mirrors the amendment module's safe replacement approach
    let parent = out_path.parent().unwrap_or(Path::new("."));
    let file_name = out_path.file_name().unwrap();

    // Open parent directory with O_NOFOLLOW to prevent symlink traversal
    #[cfg(unix)]
    {
        use std::fs::OpenOptions;
        use std::os::unix::fs::OpenOptionsExt;

        let _parent_fd = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(parent)
            .context(format!(
                "Failed to open parent directory {}",
                parent.display()
            ))?;

        // Verify the target is not a symlink and get its metadata if it exists
        let target_path = parent.join(file_name);
        let mut existing_mode = None;
        let target_exists = target_path.exists();
        if target_exists {
            let meta = fs::metadata(&target_path)?;
            if meta.file_type().is_symlink() {
                return Err(anyhow::anyhow!(
                    "Destination {} is a symlink; refusing to overwrite for safety",
                    out_path.display()
                ));
            }
            #[cfg(target_os = "macos")]
            {
                existing_mode = Some(meta.st_mode() & 0o777);
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                existing_mode = Some(meta.mode() & 0o777);
            }
        }

        // Create temporary file in the same directory with O_EXCL for atomic creation
        let temp_path = target_path.with_extension("tmp.example");
        {
            use std::io::Write;
            let mut temp_file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp_path)
                .context(format!(
                    "Failed to create temporary file {}",
                    temp_path.display()
                ))?;
            temp_file.write_all(content.as_bytes())?;
            temp_file.flush()?;
            temp_file.sync_all()?;
        }

        // Preserve original mode if file existed
        if let Some(mode) = existing_mode {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&temp_path)?.permissions();
            perms.set_mode(mode);
            fs::set_permissions(&temp_path, perms)?;
        }

        // Atomic rename
        fs::rename(&temp_path, &target_path).context(format!(
            "Failed to rename {} to {}",
            temp_path.display(),
            target_path.display()
        ))?;

        // Sync parent directory for durability
        let parent_file = fs::File::open(parent)?;
        parent_file.sync_all()?;
    }

    #[cfg(not(unix))]
    {
        // Non-Unix fallback: use standard atomic write with basic checks
        if out_path.exists() {
            let meta = fs::metadata(&out_path)?;
            if meta.file_type().is_symlink() {
                return Err(anyhow::anyhow!(
                    "Destination {} is a symlink; refusing to overwrite for safety",
                    out_path.display()
                ));
            }
        }
        let temp_path = out_path.with_extension("tmp.example");
        fs::write(&temp_path, &content)?;
        fs::rename(&temp_path, &out_path)?;
    }

    println!("Created .env.example: {}", out_path.display());
    Ok(0)
}

/// Import secrets from a .env file or stdin, previewing keys and conflicts.
async fn cmd_import_env(
    config: &str,
    from: Option<String>,
    preview: bool,
    on_conflict: ImportConflictMode,
    overwrite_keys: Option<String>,
    no_confirm: bool,
) -> Result<i32> {
    use secretweaver::providers::env_file::parse_entries;
    use std::fs;
    use std::io::{stdin, BufReader, Read};
    use std::path::Path;

    let schema = parser::load_schema(config_path(config))?;

    // Read source
    let source_content = if let Some(ref from_path) = from {
        fs::read_to_string(from_path)?
    } else {
        // Read from stdin
        let mut buf = String::new();
        let mut reader = BufReader::new(stdin().lock());
        reader.read_to_string(&mut buf)?;
        buf
    };

    // Parse source entries using the proper dotenv parser (handles multiline, quotes, etc.)
    let source_entries = parse_entries(&source_content, Path::new("source"))
        .map_err(|e| anyhow::anyhow!("Failed to parse source: {}", e))?;

    // Analyze conflicts
    let mut conflicting_keys = Vec::new();
    let mut new_keys = Vec::new();
    let mut unknown_keys = Vec::new();

    for entry in &source_entries {
        let key = &entry.key;
        if schema.secrets.contains_key(key) {
            // Check if value would change (we don't know current value without reading target)
            conflicting_keys.push(key.clone());
        } else {
            // Key not in schema - potential new key
            new_keys.push(key.clone());
            if key.to_uppercase().as_str() == key.as_str() {
                // Only consider UPPER_SNAKE_CASE as potential secret keys
                unknown_keys.push(key.clone());
            }
        }
    }

    // Filter unknown keys that aren't in schema
    let schema_keys: std::collections::HashSet<_> = schema.secrets.keys().collect();
    let unknown_keys: Vec<_> = unknown_keys
        .into_iter()
        .filter(|k| !schema_keys.contains(k))
        .collect();

    // Parse overwrite keys
    let overwrite_keys: std::collections::HashSet<_> = overwrite_keys
        .map(|s| s.split(',').map(|s| s.trim().to_string()).collect())
        .unwrap_or_default();

    // Preview
    if preview || !no_confirm {
        println!("Import preview:");
        println!("  Source: {}", from.as_deref().unwrap_or("stdin"));
        println!("  New keys: {}", new_keys.len());
        println!("  Conflicting keys: {}", conflicting_keys.len());
        println!("  Unknown keys (not in schema): {}", unknown_keys.len());

        if !conflicting_keys.is_empty() {
            println!("  Conflicts: {}", conflicting_keys.join(", "));
        }
        if !unknown_keys.is_empty() {
            println!("  Unknown: {}", unknown_keys.join(", "));
        }

        if preview {
            println!("\nRun without --preview to apply.");
            return Ok(0);
        }

        // Confirm
        if !no_confirm {
            use std::io::{self, Write};
            print!("Proceed with import? [y/N] ");
            io::stdout().flush()?;
            let mut input = String::new();
            io::stdin().read_line(&mut input)?;
            if !input.trim().eq_ignore_ascii_case("y") {
                println!("Cancelled.");
                return Ok(0);
            }
        }
    }

    // Handle conflict mode
    match on_conflict {
        ImportConflictMode::Keep => {
            println!("Keeping existing values (no changes).");
            return Ok(0);
        }
        ImportConflictMode::OverwriteSelected => {
            // Only overwrite specified keys
            if overwrite_keys.is_empty() {
                return Err(anyhow::anyhow!(
                    "--overwrite-keys required when --on-conflict=overwrite-selected"
                ));
            }
        }
        ImportConflictMode::Cancel => {
            println!("Cancelled.");
            return Ok(0);
        }
    }

    // Determine target .env file path
    let config_dir = Path::new(config).parent().unwrap_or(Path::new("."));
    let target_path = config_dir.join(".env");

    // Read existing entries from target file using the same parser
    let existing_entries = if target_path.exists() {
        let existing_content = fs::read_to_string(&target_path)?;
        parse_entries(&existing_content, &target_path)
            .map_err(|e| anyhow::anyhow!("Failed to parse existing .env: {}", e))?
    } else {
        Vec::new()
    };

    // Apply conflict resolution
    let mut entries_to_write = existing_entries.clone();
    let mut updated_count = 0;
    let mut added_count = 0;

    for source_entry in &source_entries {
        let key = &source_entry.key;
        let should_write = match on_conflict {
            ImportConflictMode::OverwriteSelected => overwrite_keys.contains(key),
            ImportConflictMode::Keep => false,
            ImportConflictMode::Cancel => false, // Already handled above
        };

        if should_write || !schema.secrets.contains_key(key) {
            // Find existing entry index
            let existing_idx = entries_to_write.iter().position(|e| e.key == *key);
            if let Some(idx) = existing_idx {
                // Update existing entry
                entries_to_write[idx] = source_entry.clone();
                updated_count += 1;
            } else {
                // Add new entry
                entries_to_write.push(source_entry.clone());
                added_count += 1;
            }
        }
    }

    // Prepare content for writing
    let mut content = String::new();
    if existing_entries.is_empty() && added_count > 0 {
        content.push_str("# Managed by SecretWeaver\n\n");
    }
    for entry in &entries_to_write {
        // Format the entry preserving export prefix and value quoting
        let mut line = String::new();
        if entry.exported {
            line.push_str("export ");
        }
        line.push_str(&entry.key);
        line.push('=');
        // Always double-quote values that need it (contain spaces, newlines, quotes, #, etc.)
        let needs_quotes =
            entry.value.contains([' ', '\t', '\n', '"', '#', '=']) || entry.value.is_empty();
        if needs_quotes {
            let escaped = entry
                .value
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\t', "\\t")
                .replace('\r', "\\r");
            line.push('"');
            line.push_str(&escaped);
            line.push('"');
        } else {
            line.push_str(&entry.value);
        }
        if entry.exported && entry.value.starts_with("export ") {
            // Already handled
        }
        content.push_str(&line);
        content.push('\n');
    }

    // Write using safe atomic replacement (same pattern as example command)
    let parent = target_path.parent().unwrap_or(Path::new("."));
    let file_name = target_path.file_name().unwrap();

    #[cfg(unix)]
    {
        use libc;
        use std::fs::OpenOptions;
        use std::os::unix::fs::OpenOptionsExt;

        let _parent_fd = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(parent)
            .context(format!(
                "Failed to open parent directory {}",
                parent.display()
            ))?;

        let target_path_full = parent.join(file_name);
        let mut existing_mode = None;
        let target_exists = target_path_full.exists();
        if target_exists {
            let meta = fs::metadata(&target_path_full)?;
            if meta.file_type().is_symlink() {
                return Err(anyhow::anyhow!(
                    "Destination {} is a symlink; refusing to overwrite for safety",
                    target_path_full.display()
                ));
            }
            #[cfg(target_os = "macos")]
            {
                existing_mode = Some(meta.st_mode() & 0o777);
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                existing_mode = Some(meta.mode() & 0o777);
            }
        }

        let temp_path = target_path_full.with_extension("tmp.import");
        {
            use std::io::Write;
            let mut temp_file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp_path)
                .context(format!(
                    "Failed to create temporary file {}",
                    temp_path.display()
                ))?;
            temp_file.write_all(content.as_bytes())?;
            temp_file.flush()?;
            temp_file.sync_all()?;
        }

        if let Some(mode) = existing_mode {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&temp_path)?.permissions();
            perms.set_mode(mode);
            fs::set_permissions(&temp_path, perms)?;
        }

        fs::rename(&temp_path, &target_path_full).context(format!(
            "Failed to rename {} to {}",
            temp_path.display(),
            target_path_full.display()
        ))?;

        let parent_file = fs::File::open(parent)?;
        parent_file.sync_all()?;
    }

    #[cfg(not(unix))]
    {
        if target_path.exists() {
            let meta = fs::metadata(&target_path)?;
            if meta.file_type().is_symlink() {
                return Err(anyhow::anyhow!(
                    "Destination {} is a symlink; refusing to overwrite for safety",
                    target_path.display()
                ));
            }
        }
        let temp_path = target_path.with_extension("tmp.import");
        fs::write(&temp_path, &content)?;
        fs::rename(&temp_path, &target_path)?;
    }

    println!(
        "Import complete: {} added, {} updated in {}",
        added_count,
        updated_count,
        target_path.display()
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_workflow_command_encodes_percent_cr_lf() {
        assert_eq!(escape_workflow_command("a%b\r\nc"), "a%25b%0D%0Ac");
    }

    #[test]
    fn escape_workflow_property_encodes_colon_and_comma() {
        assert_eq!(
            escape_workflow_property("a:b,c%d\r\ne"),
            "a%3Ab%2Cc%25d%0D%0Ae"
        );
    }

    #[test]
    fn sanitize_display_strips_c0_c1_and_esc() {
        assert_eq!(
            sanitize_display("A\u{1b}B\u{7f}C\u{80}D\u{9f}E\nF"),
            "A?B?C?D?E?F"
        );
        assert_eq!(
            sanitize_display("plain text \u{2713}"),
            "plain text \u{2713}"
        );
    }
}
