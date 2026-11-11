# Phase 3 — Part 2: Audit Logging + Rotation Tracking + Pre-commit Hooks

This part adds observability and git integration. The audit log records every operation for compliance, rotation tracking warns about stale secrets, and the pre-commit hook blocks accidental leaks before they reach git.

---

## Architectural Notes

### Audit Log Design
- **Append-only JSONL** at `.secretweaver/audit.log`
- Each entry has a `prev_hash` field forming a **hash chain** (tamper-evident)
- Entries never contain secret values — only keys, stages, providers, operation type
- Pluggable sinks in Phase 4 (file is default; could add S3/Loki/Datadog later)

### Rotation Tracking
- Stored in `.secretweaver/rotation.json` (not git-committed by default)
- Tracks `last_rotated` timestamp per `(secret_key, stage)` pair
- Advisory in Phase 3: warns on `validate`, exits non-zero on `rotate --check-stale`
- `rotate` command: marks timestamp + optionally pushes new generated value

### Pre-commit Hook
- Written as a tiny bash shim that invokes `secretweaver scan` and `secretweaver policy check`
- Installed to `.git/hooks/pre-commit` by `secretweaver hook install`
- Respects `.gitignore` and only scans staged files for speed

---

## Part 2 Script

```bash
#!/bin/bash
set -euo pipefail

echo "🔐 SecretWeaver Phase 3 — Part 2/4"
echo "   Adding: Audit log, Rotation tracking, Pre-commit hooks"
echo ""

mkdir -p src/audit src/hooks

# ─────────────────────────────────────────────────────────────
# src/lib.rs — add audit + hooks modules
# ─────────────────────────────────────────────────────────────
cat > src/lib.rs << 'EOF'
pub mod schema;
pub mod providers;
pub mod engine;
pub mod stage;
pub mod security;
pub mod audit;
pub mod hooks;
EOF
echo "  ✓ src/lib.rs"

# ─────────────────────────────────────────────────────────────
# src/audit/mod.rs
# ─────────────────────────────────────────────────────────────
cat > src/audit/mod.rs << 'RUSTEOF'
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AuditOperation {
    Push,
    Pull,
    Delete,
    Rotate,
    Validate,
    PolicyCheck,
    Scan,
    HookInstall,
}

impl std::fmt::Display for AuditOperation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::Push => "push",
            Self::Pull => "pull",
            Self::Delete => "delete",
            Self::Rotate => "rotate",
            Self::Validate => "validate",
            Self::PolicyCheck => "policy_check",
            Self::Scan => "scan",
            Self::HookInstall => "hook_install",
        };
        write!(f, "{}", s)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub timestamp: DateTime<Utc>,
    pub operation: AuditOperation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Hash of the previous entry — forms a chain for tamper evidence.
    #[serde(default)]
    pub prev_hash: String,
    /// Hash of this entry's content (excluding this field itself).
    #[serde(default)]
    pub entry_hash: String,
}

impl AuditEntry {
    pub fn new(op: AuditOperation) -> Self {
        Self {
            timestamp: Utc::now(),
            operation: op,
            stage: None,
            provider: None,
            keys: Vec::new(),
            actor: Self::detect_actor(),
            success: true,
            error: None,
            prev_hash: String::new(),
            entry_hash: String::new(),
        }
    }

    pub fn with_stage(mut self, stage: impl Into<String>) -> Self {
        self.stage = Some(stage.into());
        self
    }

    pub fn with_provider(mut self, provider: impl Into<String>) -> Self {
        self.provider = Some(provider.into());
        self
    }

    pub fn with_keys(mut self, keys: Vec<String>) -> Self {
        self.keys = keys;
        self
    }

    pub fn with_error(mut self, err: impl Into<String>) -> Self {
        self.success = false;
        self.error = Some(err.into());
        self
    }

    fn detect_actor() -> Option<String> {
        // Prefer CI identity, fall back to local user
        std::env::var("GITHUB_ACTOR")
            .or_else(|_| std::env::var("GITLAB_USER_LOGIN"))
            .or_else(|_| std::env::var("USER"))
            .or_else(|_| std::env::var("USERNAME"))
            .ok()
    }

    /// Hash the entry content (excluding entry_hash itself, including prev_hash).
    fn compute_hash(&self) -> String {
        let mut clone = self.clone();
        clone.entry_hash = String::new();
        let serialized = serde_json::to_string(&clone).unwrap_or_default();
        let digest = Sha256::digest(serialized.as_bytes());
        hex::encode(digest)
    }
}

pub struct AuditLog {
    path: PathBuf,
}

impl AuditLog {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_path() -> PathBuf {
        PathBuf::from(".secretweaver/audit.log")
    }

    pub fn open_default() -> Self {
        Self::new(Self::default_path())
    }

    fn ensure_dir(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            if !parent.exists() {
                std::fs::create_dir_all(parent)?;
            }
        }
        Ok(())
    }

    /// Append an entry, computing its hash and linking it to the previous entry.
    pub fn append(&self, mut entry: AuditEntry) -> anyhow::Result<()> {
        self.ensure_dir()?;

        entry.prev_hash = self.last_hash().unwrap_or_default();
        entry.entry_hash = entry.compute_hash();

        let line = serde_json::to_string(&entry)?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{}", line)?;
        Ok(())
    }

    pub fn last_hash(&self) -> Option<String> {
        if !self.path.exists() {
            return None;
        }
        let file = std::fs::File::open(&self.path).ok()?;
        let reader = BufReader::new(file);
        let last_line = reader.lines().filter_map(|l| l.ok()).last()?;
        let entry: AuditEntry = serde_json::from_str(&last_line).ok()?;
        Some(entry.entry_hash)
    }

    pub fn read_all(&self) -> anyhow::Result<Vec<AuditEntry>> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let file = std::fs::File::open(&self.path)?;
        let reader = BufReader::new(file);
        let mut out = Vec::new();
        for line in reader.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<AuditEntry>(&line) {
                Ok(e) => out.push(e),
                Err(_) => continue, // Tolerate malformed lines
            }
        }
        Ok(out)
    }

    /// Verify the hash chain. Returns the indices of any broken links.
    pub fn verify(&self) -> anyhow::Result<Vec<usize>> {
        let entries = self.read_all()?;
        let mut broken = Vec::new();
        let mut prev = String::new();

        for (i, entry) in entries.iter().enumerate() {
            if entry.prev_hash != prev {
                broken.push(i);
            }
            let expected = entry.compute_hash();
            if entry.entry_hash != expected {
                if !broken.contains(&i) {
                    broken.push(i);
                }
            }
            prev = entry.entry_hash.clone();
        }

        Ok(broken)
    }
}

/// Convenience helper for commands — never fails hard if audit write errors.
pub fn log_safely(entry: AuditEntry) {
    let log = AuditLog::open_default();
    if let Err(e) = log.append(entry) {
        eprintln!("  ⚠ audit log write failed: {}", e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_and_read() {
        let dir = tempfile::TempDir::new().unwrap();
        let log = AuditLog::new(dir.path().join("audit.log"));

        log.append(
            AuditEntry::new(AuditOperation::Push)
                .with_stage("local")
                .with_keys(vec!["API_KEY".into()]),
        )
        .unwrap();

        log.append(
            AuditEntry::new(AuditOperation::Pull)
                .with_stage("local"),
        )
        .unwrap();

        let entries = log.read_all().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].operation, AuditOperation::Push);
        assert_eq!(entries[1].operation, AuditOperation::Pull);
    }

    #[test]
    fn hash_chain_links() {
        let dir = tempfile::TempDir::new().unwrap();
        let log = AuditLog::new(dir.path().join("audit.log"));

        log.append(AuditEntry::new(AuditOperation::Push)).unwrap();
        log.append(AuditEntry::new(AuditOperation::Pull)).unwrap();
        log.append(AuditEntry::new(AuditOperation::Validate)).unwrap();

        let entries = log.read_all().unwrap();
        assert_eq!(entries[0].prev_hash, "");
        assert_eq!(entries[1].prev_hash, entries[0].entry_hash);
        assert_eq!(entries[2].prev_hash, entries[1].entry_hash);

        let broken = log.verify().unwrap();
        assert!(broken.is_empty(), "Hash chain should verify cleanly");
    }

    #[test]
    fn tampering_detected() {
        let dir = tempfile::TempDir::new().unwrap();
        let log_path = dir.path().join("audit.log");
        let log = AuditLog::new(log_path.clone());

        log.append(AuditEntry::new(AuditOperation::Push)).unwrap();
        log.append(AuditEntry::new(AuditOperation::Pull)).unwrap();

        // Tamper with the first line
        let content = std::fs::read_to_string(&log_path).unwrap();
        let tampered = content.replace("\"push\"", "\"delete\"");
        std::fs::write(&log_path, tampered).unwrap();

        let broken = log.verify().unwrap();
        assert!(!broken.is_empty(), "Tampering should be detected");
    }

    #[test]
    fn entries_never_contain_values() {
        let entry = AuditEntry::new(AuditOperation::Push)
            .with_keys(vec!["SECRET_KEY".into(), "API_TOKEN".into()]);
        let json = serde_json::to_string(&entry).unwrap();
        // Keys appear, but we should never serialize values
        assert!(json.contains("SECRET_KEY"));
        assert!(!json.contains("value"));
    }
}
RUSTEOF
echo "  ✓ src/audit/mod.rs"

# ─────────────────────────────────────────────────────────────
# src/security/rotation.rs — rotation tracking
# ─────────────────────────────────────────────────────────────
cat > src/security/rotation.rs << 'RUSTEOF'
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RotationRecord {
    pub key: String,
    pub stage: String,
    pub last_rotated: DateTime<Utc>,
    #[serde(default)]
    pub rotated_by: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RotationTracker {
    /// Key format: "stage::secret_key"
    #[serde(default)]
    pub records: HashMap<String, RotationRecord>,
}

impl RotationTracker {
    pub fn default_path() -> PathBuf {
        PathBuf::from(".secretweaver/rotation.json")
    }

    pub fn load(path: &Path) -> anyhow::Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(path)?;
        let tracker: Self = serde_json::from_str(&content).unwrap_or_default();
        Ok(tracker)
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }

    pub fn record_key(stage: &str, key: &str) -> String {
        format!("{}::{}", stage, key)
    }

    pub fn mark_rotated(&mut self, stage: &str, key: &str, actor: Option<String>) {
        let record = RotationRecord {
            key: key.to_string(),
            stage: stage.to_string(),
            last_rotated: Utc::now(),
            rotated_by: actor,
        };
        self.records.insert(Self::record_key(stage, key), record);
    }

    pub fn get(&self, stage: &str, key: &str) -> Option<&RotationRecord> {
        self.records.get(&Self::record_key(stage, key))
    }

    pub fn age_days(&self, stage: &str, key: &str) -> Option<i64> {
        self.get(stage, key).map(|r| {
            Utc::now().signed_duration_since(r.last_rotated).num_days()
        })
    }

    /// Returns (key, stage, age_days) for all secrets that exceed the threshold.
    pub fn stale_secrets(&self, max_age_days: i64) -> Vec<(String, String, i64)> {
        let now = Utc::now();
        let threshold = Duration::days(max_age_days);

        self.records
            .values()
            .filter_map(|r| {
                let age = now.signed_duration_since(r.last_rotated);
                if age > threshold {
                    Some((r.key.clone(), r.stage.clone(), age.num_days()))
                } else {
                    None
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_and_retrieve() {
        let mut t = RotationTracker::default();
        t.mark_rotated("prod", "API_KEY", Some("alice".into()));

        let rec = t.get("prod", "API_KEY").unwrap();
        assert_eq!(rec.key, "API_KEY");
        assert_eq!(rec.stage, "prod");
        assert_eq!(rec.rotated_by.as_deref(), Some("alice"));
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("rotation.json");

        let mut t = RotationTracker::default();
        t.mark_rotated("prod", "DB_PASSWORD", None);
        t.save(&path).unwrap();

        let loaded = RotationTracker::load(&path).unwrap();
        assert!(loaded.get("prod", "DB_PASSWORD").is_some());
    }

    #[test]
    fn stale_detection() {
        let mut t = RotationTracker::default();
        t.mark_rotated("prod", "FRESH", None);

        // Inject a stale record manually
        t.records.insert(
            "prod::STALE".to_string(),
            RotationRecord {
                key: "STALE".into(),
                stage: "prod".into(),
                last_rotated: Utc::now() - Duration::days(100),
                rotated_by: None,
            },
        );

        let stale = t.stale_secrets(90);
        assert_eq!(stale.len(), 1);
        assert_eq!(stale[0].0, "STALE");
    }
}
RUSTEOF
echo "  ✓ src/security/rotation.rs"

# ─────────────────────────────────────────────────────────────
# src/security/mod.rs — add rotation submodule
# ─────────────────────────────────────────────────────────────
cat > src/security/mod.rs << 'EOF'
pub mod scanner;
pub mod policy;
pub mod rotation;
EOF
echo "  ✓ src/security/mod.rs"

# ─────────────────────────────────────────────────────────────
# src/hooks/mod.rs + src/hooks/precommit.rs
# ─────────────────────────────────────────────────────────────
cat > src/hooks/mod.rs << 'EOF'
pub mod precommit;
EOF

cat > src/hooks/precommit.rs << 'RUSTEOF'
use std::path::{Path, PathBuf};

const HOOK_SCRIPT: &str = r#"#!/bin/sh
# SecretWeaver pre-commit hook — auto-installed, do not edit by hand.
# To uninstall: secretweaver hook uninstall

set -e

# Only run if secretweaver is on PATH
if ! command -v secretweaver >/dev/null 2>&1; then
    echo "⚠  secretweaver not found on PATH — skipping pre-commit scan"
    exit 0
fi

# Only run if a schema exists
if [ ! -f "secretweaver.yaml" ]; then
    exit 0
fi

echo "🔍 SecretWeaver pre-commit scan..."

# Scan only staged files (fast path)
STAGED=$(git diff --cached --name-only --diff-filter=ACM 2>/dev/null || true)
if [ -z "$STAGED" ]; then
    exit 0
fi

# Create a temp staging area with just the staged files
TMPDIR=$(mktemp -d)
trap "rm -rf $TMPDIR" EXIT

echo "$STAGED" | while IFS= read -r file; do
    if [ -f "$file" ]; then
        mkdir -p "$TMPDIR/$(dirname "$file")"
        cp "$file" "$TMPDIR/$file"
    fi
done

cp secretweaver.yaml "$TMPDIR/" 2>/dev/null || true

# Run the scanner
if ! secretweaver --config "$TMPDIR/secretweaver.yaml" scan --path "$TMPDIR"; then
    echo ""
    echo "❌ Commit blocked: secrets detected in staged changes."
    echo "   Run 'secretweaver scan' for details, or use --no-verify to override."
    exit 1
fi

# Run policy check if a policy exists
if [ -f "secretweaver.policy.yaml" ]; then
    if ! secretweaver policy check; then
        echo ""
        echo "❌ Commit blocked: policy violations detected."
        exit 1
    fi
fi

echo "✅ SecretWeaver pre-commit checks passed"
exit 0
"#;

pub fn install(force: bool) -> anyhow::Result<PathBuf> {
    let git_dir = find_git_dir()?;
    let hooks_dir = git_dir.join("hooks");
    std::fs::create_dir_all(&hooks_dir)?;

    let hook_path = hooks_dir.join("pre-commit");

    if hook_path.exists() && !force {
        anyhow::bail!(
            "Hook already exists at {}. Use --force to overwrite.",
            hook_path.display()
        );
    }

    std::fs::write(&hook_path, HOOK_SCRIPT)?;

    // Make executable on Unix
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&hook_path)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&hook_path, perms)?;
    }

    Ok(hook_path)
}

pub fn uninstall() -> anyhow::Result<bool> {
    let git_dir = find_git_dir()?;
    let hook_path = git_dir.join("hooks").join("pre-commit");

    if !hook_path.exists() {
        return Ok(false);
    }

    let content = std::fs::read_to_string(&hook_path).unwrap_or_default();
    if !content.contains("SecretWeaver pre-commit hook") {
        anyhow::bail!(
            "Hook at {} is not a SecretWeaver hook — refusing to delete",
            hook_path.display()
        );
    }

    std::fs::remove_file(&hook_path)?;
    Ok(true)
}

pub fn status() -> anyhow::Result<HookStatus> {
    let git_dir = match find_git_dir() {
        Ok(d) => d,
        Err(_) => return Ok(HookStatus::NotAGitRepo),
    };

    let hook_path = git_dir.join("hooks").join("pre-commit");

    if !hook_path.exists() {
        return Ok(HookStatus::NotInstalled);
    }

    let content = std::fs::read_to_string(&hook_path).unwrap_or_default();
    if content.contains("SecretWeaver pre-commit hook") {
        Ok(HookStatus::Installed(hook_path))
    } else {
        Ok(HookStatus::ForeignHook(hook_path))
    }
}

#[derive(Debug)]
pub enum HookStatus {
    NotAGitRepo,
    NotInstalled,
    Installed(PathBuf),
    ForeignHook(PathBuf),
}

fn find_git_dir() -> anyhow::Result<PathBuf> {
    let mut current = std::env::current_dir()?;
    loop {
        let candidate = current.join(".git");
        if candidate.is_dir() {
            return Ok(candidate);
        }
        if candidate.is_file() {
            // Handle git worktrees: .git is a file pointing to gitdir
            let content = std::fs::read_to_string(&candidate)?;
            if let Some(rest) = content.strip_prefix("gitdir: ") {
                return Ok(PathBuf::from(rest.trim()));
            }
        }
        if !current.pop() {
            anyhow::bail!("Not inside a git repository");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_creates_hook() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();

        let original_cwd = std::env::current_dir().unwrap();
        std::env::set_current_dir(dir.path()).unwrap();

        let result = install(false);

        std::env::set_current_dir(original_cwd).unwrap();

        let hook_path = result.unwrap();
        assert!(hook_path.exists());
        let content = std::fs::read_to_string(&hook_path).unwrap();
        assert!(content.contains("SecretWeaver"));
    }

    #[test]
    fn uninstall_refuses_foreign_hook() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join(".git/hooks")).unwrap();
        std::fs::write(
            dir.path().join(".git/hooks/pre-commit"),
            "#!/bin/sh\necho 'not ours'",
        )
        .unwrap();

        let original_cwd = std::env::current_dir().unwrap();
        std::env::set_current_dir(dir.path()).unwrap();

        let result = uninstall();

        std::env::set_current_dir(original_cwd).unwrap();

        assert!(result.is_err());
    }
}
RUSTEOF
echo "  ✓ src/hooks/precommit.rs"

# ─────────────────────────────────────────────────────────────
# src/main.rs — add rotate, audit, hook commands + wire audit into existing commands
# ─────────────────────────────────────────────────────────────
cat > src/main.rs << 'RUSTEOF'
use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use colored::*;
use std::collections::HashMap;
use std::path::PathBuf;

use secretweaver::audit::{self, AuditEntry, AuditOperation};
use secretweaver::engine::{checker, orchestrator::Orchestrator};
use secretweaver::hooks::precommit;
use secretweaver::providers;
use secretweaver::schema::parser;
use secretweaver::security::{policy, rotation, scanner};
use secretweaver::stage::resolver;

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
enum OutputFormat { Human, Json, GithubActions }

#[derive(Subcommand)]
enum Commands {
    Init,
    Check,
    Validate {
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        strict: bool,
    },
    Push {
        #[arg(short, long)]
        stage: String,
        #[arg(short = 'f', long)]
        from: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    Pull {
        #[arg(short, long)]
        stage: String,
        #[arg(short, long)]
        output: Option<String>,
    },
    List {
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        show_values: bool,
    },
    Generate {
        #[arg(short, long)]
        key: String,
        #[arg(long)]
        stdout: bool,
    },
    Diff {
        #[arg(short, long)]
        stage: String,
    },
    Info,
    Scan {
        #[arg(short, long, default_value = ".")]
        path: String,
        #[arg(long)]
        include_known: bool,
        #[arg(short, long)]
        stage: Option<String>,
    },
    Policy {
        #[command(subcommand)]
        action: PolicyAction,
    },
    /// Mark a secret as rotated (optionally generate + push a new value)
    Rotate {
        #[arg(short, long)]
        stage: String,
        #[arg(short, long)]
        key: String,
        #[arg(long)]
        push_new: bool,
        #[arg(long)]
        check_stale: bool,
        #[arg(long, default_value_t = 90)]
        max_age_days: i64,
    },
    /// View or verify the audit log
    Audit {
        #[command(subcommand)]
        action: AuditAction,
    },
    /// Install or manage git pre-commit hooks
    Hook {
        #[command(subcommand)]
        action: HookAction,
    },
}

#[derive(Subcommand)]
enum PolicyAction {
    Check {
        #[arg(short, long, default_value = "secretweaver.policy.yaml")]
        file: String,
    },
    Init {
        #[arg(short, long, default_value = "secretweaver.policy.yaml")]
        file: String,
    },
}

#[derive(Subcommand)]
enum AuditAction {
    /// Show recent audit log entries
    List {
        #[arg(short, long, default_value_t = 20)]
        limit: usize,
    },
    /// Verify the hash chain for tampering
    Verify,
}

#[derive(Subcommand)]
enum HookAction {
    Install {
        #[arg(long)]
        force: bool,
    },
    Uninstall,
    Status,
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
        Commands::Pull { stage, output } => cmd_pull(&cli.config, &stage, output).await,
        Commands::List { stage, show_values } => cmd_list(&cli.config, &stage, show_values).await,
        Commands::Generate { key, stdout } => cmd_generate(&cli.config, &key, stdout),
        Commands::Diff { stage } => cmd_diff(&cli.config, &stage).await,
        Commands::Info => cmd_info(&cli.config),
        Commands::Scan { path, include_known, stage } => {
            cmd_scan(&cli.config, &path, include_known, stage, &cli.format).await
        }
        Commands::Policy { action } => match action {
            PolicyAction::Check { file } => cmd_policy_check(&cli.config, &file, &cli.format),
            PolicyAction::Init { file } => cmd_policy_init(&file),
        },
        Commands::Rotate { stage, key, push_new, check_stale, max_age_days } => {
            cmd_rotate(&cli.config, &stage, &key, push_new, check_stale, max_age_days).await
        }
        Commands::Audit { action } => match action {
            AuditAction::List { limit } => cmd_audit_list(limit),
            AuditAction::Verify => cmd_audit_verify(),
        },
        Commands::Hook { action } => match action {
            HookAction::Install { force } => cmd_hook_install(force),
            HookAction::Uninstall => cmd_hook_uninstall(),
            HookAction::Status => cmd_hook_status(),
        },
    }
}

fn load_schema(path: &str) -> Result<secretweaver::schema::types::SecretWeaverSchema> {
    parser::load_schema(&PathBuf::from(path))
}

fn build_orchestrator(
    schema: &secretweaver::schema::types::SecretWeaverSchema,
    stage: &str,
) -> Result<Orchestrator> {
    let configs = resolver::effective_providers(schema, stage)?;
    let mut provs: Vec<Box<dyn providers::traits::SecretProvider>> = Vec::new();
    for cfg in &configs {
        match providers::create_provider(cfg) {
            Ok(p) => provs.push(p),
            Err(e) => {
                eprintln!(
                    "  {} Provider {} skipped: {}",
                    "⚠".yellow(),
                    cfg.display_name(),
                    e
                );
            }
        }
    }
    if provs.is_empty() {
        anyhow::bail!("No usable providers for stage '{}'", stage);
    }
    Ok(Orchestrator::new(provs))
}

// ─── init / check / validate / push / pull / list / generate / diff / info ───

fn cmd_init(config_path: &str) -> Result<i32> {
    if std::path::Path::new(config_path).exists() {
        println!("{} {} already exists", "⚠".yellow(), config_path);
        return Ok(1);
    }
    let template = r#"version: "1"

project:
  name: "my-project"

stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
  staging:
    providers:
      - type: env_file
        path: ".env.staging"
  production:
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
"#;
    std::fs::write(config_path, template)?;
    println!("{} Created {}", "✓".green(), config_path);
    Ok(0)
}

fn cmd_check(config_path: &str, format: &OutputFormat) -> Result<i32> {
    match load_schema(config_path) {
        Ok(schema) => match format {
            OutputFormat::Json => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "valid": true,
                        "project": schema.project.name,
                        "stages": schema.stages.keys().collect::<Vec<_>>(),
                        "secrets_count": schema.secrets.len(),
                    }))?
                );
            }
            _ => {
                println!("{} Schema is valid", "✓".green().bold());
                println!("  Project:  {}", schema.project.name);
                println!(
                    "  Stages:   {}",
                    schema.stages.keys().cloned().collect::<Vec<_>>().join(", ")
                );
                println!("  Secrets:  {} defined", schema.secrets.len());
            }
        },
        Err(e) => {
            println!("{} {}", "✗".red().bold(), e);
            return Ok(1);
        }
    }
    Ok(0)
}

async fn cmd_validate(
    config_path: &str,
    stage: &str,
    strict: bool,
    format: &OutputFormat,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let provider = orch
        .first_readable()
        .or_else(|| orch.first())
        .ok_or_else(|| anyhow::anyhow!("No providers for stage '{}'", stage))?;
    let report = checker::validate_stage(&schema, stage, provider).await?;

    audit::log_safely(
        AuditEntry::new(AuditOperation::Validate)
            .with_stage(stage),
    );

    match format {
        OutputFormat::Json => {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "stage": report.stage,
                    "passed": report.passed,
                    "errors": report.error_count,
                    "warnings": report.warning_count,
                }))?
            );
        }
        _ => {
            println!("{}", format!("Validation: {}", stage).bold().underline());
            for (name, def) in &schema.secrets {
                let req = def.required.iter().any(|s| s == stage);
                let opt = def.optional.iter().any(|s| s == stage);
                if !req && !opt { continue; }
                match report.issues.iter().find(|i| i.secret_name() == name) {
                    Some(i) if i.is_error() => {
                        println!("  {} {:<25} {}", "✗".red(), name, format_issue(i));
                    }
                    Some(i) => {
                        println!("  {} {:<25} {}", "○".yellow(), name, format_issue(i));
                    }
                    None => {
                        let t = if req { "required" } else { "optional" };
                        println!("  {} {:<25} present ({})", "✓".green(), name, t);
                    }
                }
            }
            let st = if report.passed { "PASS".green().bold() } else { "FAIL".red().bold() };
            println!("\nResult: {}  ({} errors, {} warnings)", st, report.error_count, report.warning_count);
        }
    }

    let fail = report.error_count > 0 || (strict && report.warning_count > 0);
    Ok(if fail { 1 } else { 0 })
}

fn format_issue(i: &secretweaver::schema::dependency::ValidationIssue) -> String {
    use secretweaver::schema::dependency::ValidationIssue::*;
    match i {
        Missing { .. } => "MISSING (required)".into(),
        ConditionalMissing { condition, .. } => format!("MISSING ({})", condition),
        SkippedDueToDependency { missing_dep, .. } => format!("skipped ({} not set)", missing_dep),
        InvalidFormat { expected, got, .. } => format!("expected {}, got '{}'", expected, got),
        PatternMismatch { pattern, .. } => format!("pattern: {}", pattern),
        TooShort { min, actual, .. } => format!("too short: {} < {}", actual, min),
        TooLong { max, actual, .. } => format!("too long: {} > {}", actual, max),
        InvalidEnum { allowed, got, .. } => format!("'{}' not in [{}]", got, allowed.join(", ")),
    }
}

async fn cmd_push(config_path: &str, stage: &str, from: Option<String>, dry_run: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let source_path = from.unwrap_or_else(|| ".env".to_string());
    let source = providers::env_file::EnvFileProvider::new(source_path.clone(), false);
    let secrets = source.get_all().await.map_err(|e| anyhow::anyhow!("{}", e))?;

    println!(
        "{} {} secrets to {} provider(s) for '{}'...",
        if dry_run { "[DRY RUN]" } else { "Pushing" },
        secrets.len(),
        orch.provider_count(),
        stage,
    );

    let keys: Vec<String> = secrets.iter().map(|s| s.key.clone()).collect();

    for s in &secrets {
        if dry_run {
            println!("  {} {} → {}", "→".cyan(), s.key, orch.provider_names().join(", "));
        } else {
            let results = orch.push_all(&s.key, &s.value).await;
            for (pname, res) in results {
                match res {
                    Ok(_) => println!("  {} {} → {}", "✓".green(), s.key, pname),
                    Err(e) => println!("  {} {} → {} [{}]", "✗".red(), s.key, pname, e),
                }
            }
        }
    }

    if !dry_run {
        audit::log_safely(
            AuditEntry::new(AuditOperation::Push)
                .with_stage(stage)
                .with_keys(keys),
        );
    }
    Ok(0)
}

async fn cmd_pull(config_path: &str, stage: &str, output: Option<String>) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let secrets = orch.get_all_merged().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    let out_path = output.unwrap_or_else(|| format!(".env.{}", stage));
    let target = providers::env_file::EnvFileProvider::new(out_path.clone(), true);

    let keys: Vec<String> = secrets.iter().map(|s| s.key.clone()).collect();

    for s in &secrets {
        if s.value != "***" {
            target.set(&s.key, &s.value).await.map_err(|e| anyhow::anyhow!("{}", e))?;
        }
    }

    audit::log_safely(
        AuditEntry::new(AuditOperation::Pull)
            .with_stage(stage)
            .with_keys(keys),
    );

    println!("{} Pulled {} secrets → {}", "✓".green(), secrets.len(), out_path);
    Ok(0)
}

async fn cmd_list(config_path: &str, stage: &str, show_values: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let secrets = orch.get_all_merged().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    let smap: HashMap<String, String> = secrets.into_iter().map(|s| (s.key, s.value)).collect();

    println!("{}", format!("Secrets: {}", stage).bold());
    for (name, def) in &schema.secrets {
        let rel = def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if !rel { continue; }
        let (status, val) = if let Some(v) = smap.get(name) {
            let shown = if show_values { v.clone() } else if def.sensitive { "****".into() } else { v.clone() };
            ("✓ set".green().to_string(), shown)
        } else {
            ("○ unset".dimmed().to_string(), "—".into())
        };
        println!("  {:<25} {} {}", name, status, val);
    }
    Ok(0)
}

fn cmd_generate(config_path: &str, key: &str, stdout: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let def = schema.secrets.get(key)
        .ok_or_else(|| anyhow::anyhow!("Secret '{}' not in schema", key))?;
    let value = generate_value(def);
    if stdout { print!("{}", value); }
    else { println!("{} {} ({} chars)\n  {}", "✓".green(), key, value.len(), value); }
    Ok(0)
}

fn generate_value(def: &secretweaver::schema::types::SecretDefinition) -> String {
    if let Some(gen) = &def.generate {
        match gen.gen_type {
            secretweaver::schema::types::GenerateType::Uuid => uuid::Uuid::new_v4().to_string(),
            secretweaver::schema::types::GenerateType::Hex => gen_random(gen.length, "0123456789abcdef"),
            secretweaver::schema::types::GenerateType::Random => {
                let cs = match gen.charset.as_deref().unwrap_or("alphanumeric") {
                    "hex" => "0123456789abcdef",
                    _ => "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
                };
                gen_random(gen.length, cs)
            }
        }
    } else {
        gen_random(32, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")
    }
}

fn gen_random(len: usize, charset: &str) -> String {
    use rand::Rng;
    let chars: Vec<char> = charset.chars().collect();
    let mut rng = rand::thread_rng();
    (0..len).map(|_| chars[rng.gen_range(0..chars.len())]).collect()
}

async fn cmd_diff(config_path: &str, stage: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let keys = orch.list_all_keys().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    println!("{}", format!("Diff: {}", stage).bold());
    for (name, def) in &schema.secrets {
        let rel = def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if rel && !keys.contains(name) {
            println!("  + {} [MISSING]", name);
        }
    }
    for k in &keys {
        if !schema.secrets.contains_key(k) {
            println!("  - {} [NOT IN SCHEMA]", k);
        }
    }
    Ok(0)
}

fn cmd_info(config_path: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;
    println!("{}", "SecretWeaver Schema".bold().underline());
    println!("\n  Project: {}", schema.project.name);
    println!("\n  {}", "Stages:".bold());
    for (name, cfg) in &schema.stages {
        let provs: Vec<String> = cfg.providers.iter().map(|p| p.display_name()).collect();
        let inh = cfg.inherits_from.as_deref().map(|p| format!(" ← {}", p)).unwrap_or_default();
        println!("    {} {} [{}]{}", "•".cyan(), name, provs.join(", "), inh.dimmed());
    }
    println!("\n  {}", "Secrets:".bold());
    for (name, def) in &schema.secrets {
        let lock = if def.sensitive { " 🔒" } else { "" };
        println!("    {} {:<25} {}{}", "•".cyan(), name, def.format, lock);
    }
    Ok(0)
}

async fn cmd_scan(
    config_path: &str,
    path: &str,
    include_known: bool,
    stage: Option<String>,
    format: &OutputFormat,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let mut scanner_inst = scanner::Scanner::new(&schema);

    if include_known {
        if let Some(stage_name) = &stage {
            if let Ok(orch) = build_orchestrator(&schema, stage_name) {
                if let Ok(secrets) = orch.get_all_merged().await {
                    let values: Vec<String> = secrets
                        .iter()
                        .filter(|s| s.value != "***")
                        .map(|s| s.value.clone())
                        .collect();
                    scanner_inst = scanner_inst.with_known_values(values);
                }
            }
        }
    }

    let report = scanner_inst.scan_path(std::path::Path::new(path));

    audit::log_safely(
        AuditEntry::new(AuditOperation::Scan)
            .with_stage(stage.unwrap_or_default()),
    );

    match format {
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                "files_scanned": report.files_scanned,
                "finding_count": report.findings.len(),
                "has_critical": report.has_critical(),
            }))?);
        }
        _ => {
            println!("\n{}", "Scan Results".bold().underline());
            println!("  Files scanned: {}", report.files_scanned);
            println!("  Findings:      {}\n", report.findings.len());
            if report.findings.is_empty() {
                println!("{} No leaks detected", "✓".green().bold());
            } else {
                for f in &report.findings {
                    println!("  [{}] {}:{} → {}", f.severity, f.file.display(), f.line, f.matched_text);
                }
            }
        }
    }
    Ok(if report.has_critical() { 1 } else { 0 })
}

fn cmd_policy_init(file: &str) -> Result<i32> {
    if std::path::Path::new(file).exists() {
        println!("{} {} already exists", "⚠".yellow(), file);
        return Ok(1);
    }
    let template = r#"min_length:
  sensitive_secrets: 32
required_fields:
  description: true
provider_rules:
  production_forbidden:
    - env_file
    - shell
naming:
  require_uppercase: true
"#;
    std::fs::write(file, template)?;
    println!("{} Created {}", "✓".green(), file);
    Ok(0)
}

fn cmd_policy_check(config_path: &str, policy_path: &str, format: &OutputFormat) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let p = policy::load_policy(std::path::Path::new(policy_path))?;
    let violations = policy::check_policy(&schema, &p);

    audit::log_safely(AuditEntry::new(AuditOperation::PolicyCheck));

    match format {
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                "violation_count": violations.len(),
            }))?);
        }
        _ => {
            println!("{}", "Policy Check".bold().underline());
            if violations.is_empty() {
                println!("{} No policy violations", "✓".green().bold());
            } else {
                for v in &violations {
                    println!("  {} {}", "✗".red(), v);
                }
            }
        }
    }
    Ok(if violations.is_empty() { 0 } else { 1 })
}

// ─── NEW: rotate ─────────────────────────────────────────────

async fn cmd_rotate(
    config_path: &str,
    stage: &str,
    key: &str,
    push_new: bool,
    check_stale: bool,
    max_age_days: i64,
) -> Result<i32> {
    let tracker_path = rotation::RotationTracker::default_path();
    let mut tracker = rotation::RotationTracker::load(&tracker_path)?;

    if check_stale {
        let stale = tracker.stale_secrets(max_age_days);
        if stale.is_empty() {
            println!("{} No stale secrets (threshold: {} days)", "✓".green(), max_age_days);
            return Ok(0);
        }
        println!("{}", "Stale secrets:".yellow().bold());
        for (k, s, age) in &stale {
            println!("  {} {:<25} stage={:<15} age={} days", "⚠".yellow(), k, s, age);
        }
        return Ok(1);
    }

    let schema = load_schema(config_path)?;
    let def = schema.secrets.get(key)
        .ok_or_else(|| anyhow::anyhow!("Secret '{}' not in schema", key))?;

    if push_new {
        let new_value = generate_value(def);
        let orch = build_orchestrator(&schema, stage)?;
        println!("{} Pushing new value for {} → {} provider(s)...", "→".cyan(), key, orch.provider_count());
        let results = orch.push_all(key, &new_value).await;
        for (pname, res) in results {
            match res {
                Ok(_) => println!("  {} {}", "✓".green(), pname),
                Err(e) => println!("  {} {} [{}]", "✗".red(), pname, e),
            }
        }
    }

    let actor = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).ok();
    tracker.mark_rotated(stage, key, actor);
    tracker.save(&tracker_path)?;

    audit::log_safely(
        AuditEntry::new(AuditOperation::Rotate)
            .with_stage(stage)
            .with_keys(vec![key.to_string()]),
    );

    println!("{} Marked '{}' as rotated in stage '{}'", "✓".green(), key, stage);
    Ok(0)
}

// ─── NEW: audit ──────────────────────────────────────────────

fn cmd_audit_list(limit: usize) -> Result<i32> {
    let log = audit::AuditLog::open_default();
    let entries = log.read_all()?;

    if entries.is_empty() {
        println!("Audit log is empty");
        return Ok(0);
    }

    println!("{}", "Audit Log".bold().underline());
    let start = entries.len().saturating_sub(limit);
    for entry in &entries[start..] {
        let status = if entry.success { "✓".green() } else { "✗".red() };
        let actor = entry.actor.as_deref().unwrap_or("?");
        let stage = entry.stage.as_deref().unwrap_or("-");
        let ts = entry.timestamp.format("%Y-%m-%d %H:%M:%S");
        print!("  {} {} {:<12} stage={:<12} actor={}", status, ts, entry.operation, stage, actor);
        if !entry.keys.is_empty() {
            print!(" keys=[{}]", entry.keys.join(","));
        }
        println!();
    }
    println!("\nShowing {} of {} entries", (entries.len() - start), entries.len());
    Ok(0)
}

fn cmd_audit_verify() -> Result<i32> {
    let log = audit::AuditLog::open_default();
    let broken = log.verify()?;
    if broken.is_empty() {
        println!("{} Audit log hash chain verified", "✓".green().bold());
        Ok(0)
    } else {
        println!("{} Tampering detected at entries: {:?}", "✗".red().bold(), broken);
        Ok(1)
    }
}

// ─── NEW: hook ──────────────────────────────────────────────

fn cmd_hook_install(force: bool) -> Result<i32> {
    match precommit::install(force) {
        Ok(path) => {
            audit::log_safely(AuditEntry::new(AuditOperation::HookInstall));
            println!("{} Pre-commit hook installed at {}", "✓".green(), path.display());
            Ok(0)
        }
        Err(e) => {
            println!("{} {}", "✗".red(), e);
            Ok(1)
        }
    }
}

fn cmd_hook_uninstall() -> Result<i32> {
    match precommit::uninstall() {
        Ok(true) => {
            println!("{} Pre-commit hook removed", "✓".green());
            Ok(0)
        }
        Ok(false) => {
            println!("No hook installed");
            Ok(0)
        }
        Err(e) => {
            println!("{} {}", "✗".red(), e);
            Ok(1)
        }
    }
}

fn cmd_hook_status() -> Result<i32> {
    match precommit::status()? {
        precommit::HookStatus::NotAGitRepo => {
            println!("{} Not a git repository", "⚠".yellow());
            Ok(1)
        }
        precommit::HookStatus::NotInstalled => {
            println!("{} No pre-commit hook installed", "○".dimmed());
            println!("  Run: secretweaver hook install");
            Ok(0)
        }
        precommit::HookStatus::Installed(path) => {
            println!("{} SecretWeaver hook active at {}", "✓".green(), path.display());
            Ok(0)
        }
        precommit::HookStatus::ForeignHook(path) => {
            println!("{} Non-SecretWeaver hook found at {}", "⚠".yellow(), path.display());
            println!("  Use --force to overwrite with: secretweaver hook install --force");
            Ok(1)
        }
    }
}
RUSTEOF
echo "  ✓ src/main.rs (added rotate, audit, hook commands)"

# ─────────────────────────────────────────────────────────────
# Integration tests
# ─────────────────────────────────────────────────────────────
cat > tests/cli/audit_rotation_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

fn setup_project(dir: &std::path::Path) {
    let schema = r#"version: "1"
project:
  name: "audit-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  TEST_KEY:
    description: "A test secret"
    required: [local]
    min_length: 16
    generate:
      type: random
      length: 32
"#;
    fs::write(dir.join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.join(".env.local"), "TEST_KEY=initial_value_abcdefghij\n").unwrap();
}

#[test]
fn audit_log_created_on_validate() {
    let dir = TempDir::new().unwrap();
    setup_project(dir.path());

    sw()
        .args(["validate", "--stage", "local"])
        .current_dir(dir.path())
        .assert();

    let log_path = dir.path().join(".secretweaver/audit.log");
    assert!(log_path.exists(), "Audit log should be created");

    let content = fs::read_to_string(&log_path).unwrap();
    assert!(content.contains("validate"));
}

#[test]
fn audit_list_shows_entries() {
    let dir = TempDir::new().unwrap();
    setup_project(dir.path());

    sw()
        .args(["validate", "--stage", "local"])
        .current_dir(dir.path())
        .assert();

    sw()
        .args(["audit", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("validate"));
}

#[test]
fn audit_verify_passes_on_fresh_log() {
    let dir = TempDir::new().unwrap();
    setup_project(dir.path());

    for _ in 0..3 {
        sw()
            .args(["validate", "--stage", "local"])
            .current_dir(dir.path())
            .assert();
    }

    sw()
        .args(["audit", "verify"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("verified"));
}

#[test]
fn rotate_marks_timestamp() {
    let dir = TempDir::new().unwrap();
    setup_project(dir.path());

    sw()
        .args(["rotate", "--stage", "local", "--key", "TEST_KEY"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("Marked"));

    let rotation_path = dir.path().join(".secretweaver/rotation.json");
    assert!(rotation_path.exists());

    let content = fs::read_to_string(&rotation_path).unwrap();
    assert!(content.contains("TEST_KEY"));
    assert!(content.contains("local"));
}

#[test]
fn rotate_check_stale_empty() {
    let dir = TempDir::new().unwrap();
    setup_project(dir.path());

    sw()
        .args(["rotate", "--stage", "local", "--key", "TEST_KEY", "--check-stale"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("No stale secrets"));
}

#[test]
fn hook_install_and_status() {
    let dir = TempDir::new().unwrap();
    fs::create_dir(dir.path().join(".git")).unwrap();
    fs::create_dir(dir.path().join(".git/hooks")).unwrap();
    setup_project(dir.path());

    sw()
        .args(["hook", "install"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("installed"));

    let hook = dir.path().join(".git/hooks/pre-commit");
    assert!(hook.exists());

    sw()
        .args(["hook", "status"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("active"));
}

#[test]
fn hook_uninstall_removes_hook() {
    let dir = TempDir::new().unwrap();
    fs::create_dir(dir.path().join(".git")).unwrap();
    fs::create_dir(dir.path().join(".git/hooks")).unwrap();
    setup_project(dir.path());

    sw()
        .args(["hook", "install"])
        .current_dir(dir.path())
        .assert()
        .success();

    sw()
        .args(["hook", "uninstall"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("removed"));

    assert!(!dir.path().join(".git/hooks/pre-commit").exists());
}
RUSTEOF
echo "  ✓ tests/cli/audit_rotation_tests.rs"

# ─────────────────────────────────────────────────────────────
# .gitignore recommendation
# ─────────────────────────────────────────────────────────────
cat >> .gitignore << 'EOF'

# SecretWeaver local state
.secretweaver/
EOF
echo "  ✓ .gitignore (added .secretweaver/)"

echo ""
echo "🔨 Building..."
cargo build 2>&1 | tail -10

echo ""
echo "🧪 Running Phase 3 Part 2 tests..."
cargo test audit_rotation 2>&1 | tail -15

echo ""
echo "✅ Phase 3 Part 2 complete!"
echo ""
echo "New commands:"
echo "  secretweaver rotate --stage prod --key API_KEY --push-new"
echo "  secretweaver rotate --stage prod --key API_KEY --check-stale --max-age-days 60"
echo "  secretweaver audit list --limit 50"
echo "  secretweaver audit verify"
echo "  secretweaver hook install"
echo "  secretweaver hook status"
```

---

## Summary of Part 2

| Addition | Purpose |
|---|---|
| `src/audit/mod.rs` | Tamper-evident append-only log with SHA-256 hash chain |
| `src/security/rotation.rs` | Per-secret rotation timestamp tracking + stale detection |
| `src/hooks/precommit.rs` | Git pre-commit hook installer + uninstaller + status |
| `cmd_rotate` | Mark rotations, optionally push new values, check staleness |
| `cmd_audit` | List and verify audit entries |
| `cmd_hook` | Install, uninstall, status for git hooks |
| **Automatic audit logging** wired into `validate`, `push`, `pull`, `scan`, `policy check`, `rotate`, `hook install` | Every meaningful operation is now logged |

The audit log is **safe to commit or not** — it contains only keys, stages, providers, and timestamps. Never values. The hash chain means any post-hoc tampering is immediately detectable.

---

**Say "next" when ready for Part 3** (git-crypt integration + schema splitting + AWS provider).
