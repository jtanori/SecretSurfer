//! Early, local-only onboarding helpers. None of these commands contacts a provider.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use secretweaver::providers;
use secretweaver::schema::{dependency::DependencyGraph, parser, types::ProviderConfig};
use secretweaver::stage::resolver;

use crate::{sanitize_display, OutputFormat};

fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Canonicalize the parent, not the destination, which must not exist.
fn intended_path(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().context("Destination must name a file")?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(std::fs::canonicalize(parent)
        .context("Destination parent directory must exist")?
        .join(name))
}

// Pin each directory and refuse symlink components, including if a component
// is exchanged while the write is in progress. O_EXCL refuses existing leaves.
#[cfg(unix)]
fn create_new_file(path: &Path) -> Result<std::fs::File> {
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Component;

    let mut components: Vec<_> = path.components().collect();
    let leaf = match components.pop() {
        Some(Component::Normal(name)) => CString::new(name.as_bytes())?,
        _ => bail!("Destination must name a file"),
    };
    let root = if path.is_absolute() { c"/" } else { c"." };
    let root_fd = unsafe {
        libc::open(
            root.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    if root_fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let mut dir = unsafe { OwnedFd::from_raw_fd(root_fd) };
    for component in components {
        let name = match component {
            Component::RootDir | Component::CurDir => continue,
            Component::ParentDir => bail!("Destination must not contain '..'; use a direct path"),
            Component::Normal(name) => CString::new(name.as_bytes())?,
            _ => bail!("Unsupported destination path"),
        };
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        dir = unsafe { OwnedFd::from_raw_fd(fd) };
    }
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            leaf.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

// Non-Unix: reject visible symlink components, then exclusively create the
// leaf. As with the env-file provider, an ancestor-swap race remains here.
#[cfg(not(unix))]
fn create_new_file(path: &Path) -> Result<std::fs::File> {
    let mut probe = PathBuf::new();
    for component in path.components() {
        if matches!(component, std::path::Component::ParentDir) {
            bail!("Destination must not contain '..'; use a direct path");
        }
        probe.push(component.as_os_str());
        if let Ok(metadata) = std::fs::symlink_metadata(&probe) {
            if metadata.file_type().is_symlink() {
                bail!("Symbolic link in destination path");
            }
        }
    }
    Ok(std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?)
}

pub(crate) fn example(config: &str, stage: &str, output: &Path, write: bool) -> Result<i32> {
    let schema = parser::load_schema(Path::new(config)).map_err(|_| {
        anyhow::anyhow!(
            "Cannot read or validate the schema; check the file before generating an example"
        )
    })?;
    let chain = resolver::inheritance_chain(&schema, stage)?;
    let effective = resolver::effective_requirements(&schema, stage)?;
    let mut content = String::new();
    for (name, def) in &schema.secrets {
        let applies = effective.contains_key(name)
            || def
                .required_when
                .iter()
                .any(|rule| rule.stages.iter().any(|s| chain.contains(s)));
        if !applies {
            continue;
        }
        if !valid_env_name(name) {
            bail!(
                "Cannot generate a dotenv example: a secret name is not a valid dotenv identifier"
            );
        }
        // Never use defaults, examples, descriptions, conditions or provider values.
        content.push_str(name);
        content.push_str("=\n");
    }

    if !write {
        print!("{}", content);
        eprintln!(
            "Preview only; pass --write to create {} (existing files are never overwritten).",
            sanitize_display(&output.display().to_string())
        );
        return Ok(0);
    }

    let destination = intended_path(output)?;
    // A non-existent configured secret file must not be accidentally created as
    // an example, even though create_new would otherwise permit it.
    let schema_dir = providers::schema_dir_of(Path::new(config));
    for stage_config in schema.stages.values() {
        for provider in &stage_config.providers {
            if let ProviderConfig::EnvFile { path, .. } =
                providers::resolve_against_schema_dir(&schema_dir, provider)
            {
                let path = Path::new(&path);
                if let Ok(candidate) = intended_path(path) {
                    if candidate == destination {
                        bail!("Example destination is a configured secret file; choose a different path");
                    }
                }
            }
        }
    }

    let mut file = create_new_file(output)
        .context("Cannot create example (existing paths are never overwritten)")?;
    file.write_all(content.as_bytes())
        .context("Could not write the complete example; the new file may be incomplete")?;
    println!(
        "Created {} with empty values.",
        sanitize_display(&output.display().to_string())
    );
    Ok(0)
}

pub(crate) fn doctor(config: &str, stage: &str, format: &OutputFormat) -> Result<i32> {
    if matches!(format, OutputFormat::GithubActions) {
        bail!("doctor supports human and json output");
    }
    // Deliberately use static messages: malformed schemas and provider errors
    // may contain literal values or credentials, which must not be echoed.
    let mut checks: Vec<(&str, &str, &str)> = Vec::new();
    let mut failed = false;
    match parser::load_schema(Path::new(config)) {
        Err(_) => {
            checks.push((
                "schema",
                "fail",
                "Cannot read or validate the schema; check the file and run secretweaver check.",
            ));
            failed = true;
        }
        Ok(schema) => {
            checks.push(("schema", "pass", "Schema is readable and valid."));
            if DependencyGraph::build(&schema).is_err() {
                checks.push((
                    "dependencies",
                    "fail",
                    "Secret dependencies are invalid; run secretweaver check.",
                ));
                failed = true;
            } else {
                checks.push(("dependencies", "pass", "Secret dependency graph is valid."));
            }
            match resolver::effective_providers(&schema, stage) {
                Err(_) => {
                    checks.push(("stage", "fail", "Stage is unknown or has no usable provider configuration; check the stage name."));
                    failed = true;
                }
                Ok(configs) => {
                    checks.push((
                        "stage",
                        "pass",
                        "Stage and its provider configuration exist.",
                    ));
                    let schema_dir = providers::schema_dir_of(Path::new(config));
                    for cfg in configs {
                        match providers::resolve_against_schema_dir(&schema_dir, &cfg) {
                            ProviderConfig::EnvFile { path, create_if_missing } => {
                                match std::fs::symlink_metadata(&path) {
                                    Ok(metadata) if metadata.file_type().is_file() =>
                                        checks.push(("local file", "pass", "A configured dotenv file exists; values were not read.")),
                                    Err(e) if e.kind() == std::io::ErrorKind::NotFound && create_if_missing =>
                                        checks.push(("local file", "warning", "A configured dotenv file does not exist yet; add it when values are available.")),
                                    _ => {
                                        checks.push(("local file", "fail", "A configured dotenv file is missing, inaccessible, or not a regular file; inspect its path."));
                                        failed = true;
                                    }
                                }
                            }
                            ProviderConfig::Shell { .. } => checks.push(("shell provider", "unknown", "Not executed: shell adapters can run arbitrary commands.")),
                            ProviderConfig::GitHubActions { .. } => checks.push(("GitHub Actions", "unknown", "Not contacted. GitHub exposes secret names but not values.")),
                            ProviderConfig::Vercel { .. } => checks.push(("Vercel", "unknown", "Not contacted. Some Vercel secret values may be withheld.")),
                            _ => checks.push(("provider", "unknown", "This provider is not implemented in this build.")),
                        }
                    }
                }
            }
        }
    }
    if matches!(format, OutputFormat::Json) {
        let rows: Vec<_> = checks.iter().map(|(name, status, detail)| serde_json::json!({"check":name,"status":status,"detail":detail})).collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({"passed":!failed,"checks":rows}))?
        );
    } else {
        println!("Local setup diagnostics (no remote checks):");
        for (name, status, detail) in checks {
            println!("[{status}] {name}: {detail}");
        }
        println!(
            "Remote availability, permissions, value equality and write access were not checked."
        );
    }
    Ok(if failed { 1 } else { 0 })
}
