//! Early, local-only onboarding helpers. None of these commands contacts a provider.

use std::io::{BufRead, Read, Write};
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
fn open_verified_file(path: &Path, create: bool) -> Result<std::fs::File> {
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
    let flags = if create {
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL
    } else {
        libc::O_RDONLY | libc::O_NONBLOCK
    };
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            leaf.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let file = unsafe { std::fs::File::from_raw_fd(fd) };
    if !create && !file.metadata()?.is_file() {
        bail!("Selected input is not a regular file");
    }
    Ok(file)
}

#[cfg(unix)]
fn create_new_file(path: &Path) -> Result<std::fs::File> {
    open_verified_file(path, true)
}

#[cfg(unix)]
fn open_input_file(path: &Path) -> Result<std::fs::File> {
    open_verified_file(path, false)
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

#[cfg(not(unix))]
fn open_input_file(path: &Path) -> Result<std::fs::File> {
    let mut probe = PathBuf::new();
    for component in path.components() {
        if matches!(component, std::path::Component::ParentDir) {
            bail!("Input must not contain '..'; use a direct path");
        }
        probe.push(component.as_os_str());
        if std::fs::symlink_metadata(&probe)?.file_type().is_symlink() {
            bail!("Symbolic link in input path");
        }
    }
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        bail!("Selected input is not a regular file");
    }
    Ok(file)
}

fn prompt(input: &mut impl BufRead, output: &mut impl Write, question: &str) -> Result<String> {
    write!(output, "{question}")?;
    output.flush()?;
    let mut answer = String::new();
    if input.read_line(&mut answer)? == 0 {
        bail!("Setup cancelled: no terminal input");
    }
    let answer = answer.trim().to_string();
    if answer.chars().any(char::is_control) {
        bail!("Control characters are not allowed in setup answers");
    }
    Ok(answer)
}

fn yes(answer: &str) -> bool {
    answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes")
}

fn split_names(answer: &str) -> Vec<String> {
    answer
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Initial local-only wizard. It never contacts a remote or copies values.
pub(crate) fn guided_init(
    config: &str,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<i32> {
    if std::fs::symlink_metadata(config).is_ok() {
        bail!("Schema already exists; guided setup does not overwrite it");
    }
    writeln!(output, "Local setup: choose stages and dotenv files. Values stay in their files; no remote is contacted.")?;
    let name = prompt(input, output, "Project name [my-project]: ")?;
    let name = if name.is_empty() { "my-project" } else { &name };
    let stages_input = prompt(input, output, "Stages, comma-separated [local]: ")?;
    let stages = if stages_input.is_empty() {
        vec!["local".to_string()]
    } else {
        split_names(&stages_input)
    };
    if stages.is_empty()
        || stages.iter().any(|s| {
            s.len() > 80
                || !s
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
    {
        bail!("Stage names must contain only letters, numbers, underscores or hyphens");
    }
    let mut seen = std::collections::HashSet::new();
    if stages.iter().any(|s| !seen.insert(s)) {
        bail!("Stage names must be unique");
    }
    let mut stage_map = serde_json::Map::new();
    let mut discovered: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let schema_dir = providers::schema_dir_of(Path::new(config));
    for stage in &stages {
        let default = format!(".env.{stage}");
        let answer = prompt(
            input,
            output,
            &format!(
                "Local dotenv path for {} [{default}] (relative to schema): ",
                sanitize_display(stage)
            ),
        )?;
        let path = if answer.is_empty() { default } else { answer };
        let resolved = if Path::new(&path).is_absolute() {
            PathBuf::from(&path)
        } else {
            schema_dir.join(&path)
        };
        if yes(&prompt(
            input,
            output,
            &format!(
                "Inspect {} for secret names? [y/N]: ",
                sanitize_display(&resolved.display().to_string())
            ),
        )?) {
            let file = open_input_file(&resolved).map_err(|_| {
                anyhow::anyhow!(
                    "Cannot safely read the selected dotenv file; inspect its path and permissions"
                )
            })?;
            let mut bytes = Vec::new();
            file.take(1_048_577).read_to_end(&mut bytes)?;
            if bytes.len() > 1_048_576 {
                bail!("Selected dotenv file exceeds 1 MiB");
            }
            let text = String::from_utf8(bytes)
                .map_err(|_| anyhow::anyhow!("Selected dotenv file is not UTF-8"))?;
            let names = providers::env_file::inspect_dotenv_names(&text).map_err(|_| {
                anyhow::anyhow!(
                    "Selected dotenv file is invalid or ambiguous; no schema was written"
                )
            })?;
            for key in names {
                discovered.entry(key).or_default().push(stage.clone());
            }
        }
        stage_map.insert(
            stage.clone(),
            serde_json::json!({"providers":[{"type":"env_file","path":path}]}),
        );
    }
    let extra = prompt(
        input,
        output,
        "Additional secret names, comma-separated (or Enter for none): ",
    )?;
    for key in split_names(&extra) {
        if !valid_env_name(&key) {
            bail!("Secret names must be dotenv identifiers");
        }
        discovered.entry(key).or_insert_with(|| stages.clone());
    }
    let mut secrets = serde_json::Map::new();
    for (key, suggested_stages) in discovered {
        let prompt_text = format!(
            "Include {key} (seen/suggested for {})? [Y/n]: ",
            suggested_stages.join(", ")
        );
        let answer = prompt(input, output, &prompt_text)?;
        if !answer.is_empty() && !yes(&answer) {
            continue;
        }
        let required_input = prompt(
            input,
            output,
            &format!("Stages where {key} is required, comma-separated (Enter = optional): "),
        )?;
        let required = split_names(&required_input);
        if required.iter().any(|s| !stages.contains(s)) {
            bail!("A required stage was not selected; no schema was written");
        }
        let mut unique = std::collections::HashSet::new();
        if required.iter().any(|s| !unique.insert(s)) {
            bail!("Required stages must be unique");
        }
        let optional: Vec<_> = suggested_stages
            .iter()
            .filter(|s| !required.contains(s))
            .cloned()
            .collect();
        secrets.insert(
            key,
            serde_json::json!({"required":required,"optional":optional}),
        );
    }
    let document = serde_json::json!({"version":"1", "project":{"name":name}, "stages":stage_map, "secrets":secrets});
    let yaml = serde_yaml::to_string(&document)?;
    parser::parse_schema(&yaml).map_err(|_| {
        anyhow::anyhow!("The proposed schema could not be validated; no schema was written")
    })?;
    writeln!(
        output,
        "\nProposed schema (names and metadata only):\n{yaml}"
    )?;
    writeln!(
        output,
        "Remote setup is not yet available in this wizard. No remote has been read or changed."
    )?;
    if !yes(&prompt(
        input,
        output,
        &format!("Create {}? [y/N]: ", sanitize_display(config)),
    )?) {
        writeln!(output, "Cancelled; no schema was written.")?;
        return Ok(1);
    }
    let mut file = create_new_file(Path::new(config))
        .context("Cannot create schema; existing files and symlink paths are refused")?;
    file.write_all(yaml.as_bytes())
        .context("Schema creation failed; a partial new file may remain")?;
    writeln!(output, "Created {}. Next: run secretweaver doctor --stage {}, or preview secretweaver example --stage {}.", sanitize_display(config), stages[0], stages[0])?;
    Ok(0)
}

const MAX_DOTENV_BYTES: u64 = 1_048_576;

fn read_bounded(reader: impl Read) -> Result<String> {
    let mut bytes = Vec::new();
    reader.take(MAX_DOTENV_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_DOTENV_BYTES {
        bail!("Dotenv input exceeds 1 MiB");
    }
    String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("Dotenv input is not UTF-8"))
}

/// Import is local-only. `--write` is the explicit confirmation; stdin is never
/// also used for prompts, and neither provider access nor schema edits occur.
pub(crate) fn import_env(
    config: &str,
    from: &str,
    output: &Path,
    overwrite: bool,
    overwrite_keys: &[String],
    write: bool,
) -> Result<i32> {
    let source = if from == "-" {
        read_bounded(std::io::stdin().lock())?
    } else {
        let f = open_input_file(Path::new(from))
            .map_err(|_| anyhow::anyhow!("Cannot safely open the selected input file"))?;
        read_bounded(f)?
    };
    let dest_path = intended_path(output)?;
    if let Ok(schema_path) = intended_path(Path::new(config)) {
        if dest_path == schema_path {
            bail!("The destination is the schema file; choose a dotenv file instead");
        }
    }
    let existed = match std::fs::symlink_metadata(output) {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => bail!("Cannot inspect the destination path"),
    };
    let original = if existed {
        read_bounded(
            open_input_file(output)
                .map_err(|_| anyhow::anyhow!("Cannot safely open the destination file"))?,
        )?
    } else {
        String::new()
    };
    let plan =
        providers::env_file::plan_dotenv_import(&source, &original, overwrite, overwrite_keys).map_err(|_| {
            anyhow::anyhow!(
                "Invalid or ambiguous dotenv content, or an overwrite key is absent from the source; nothing was written"
            )
        })?;
    println!(
        "Import preview for {} (no values shown):",
        sanitize_display(&output.display().to_string())
    );
    for action in &plan.actions {
        println!("  {}: {}", sanitize_display(&action.name), action.action);
    }
    eprintln!("This destination contains secrets. Verify it is ignored by Git and not already tracked; SecretWeaver will not change .gitignore.");
    if !write {
        println!("Preview only; pass --write to apply this plan.");
        return Ok(0);
    }
    if !plan.changed {
        println!("No changes needed.");
        return Ok(0);
    }
    if existed {
        // Guard stale previews; a non-cooperating writer can still race this
        // check, so this is not advertised as a compare-and-swap transaction.
        let current = read_bounded(open_input_file(output).map_err(|_| {
            anyhow::anyhow!("Destination changed or became inaccessible; refusing to write")
        })?)?;
        if current != original {
            bail!("Destination changed since preview; retry the import");
        }
        providers::env_file::replace_existing_dotenv(output, &plan.content)
            .map_err(|_| anyhow::anyhow!("Could not replace destination; it may have changed, or durability may be uncertain"))?;
    } else {
        let mut file = create_new_file(output)
            .context("Cannot create destination; an existing path is never overwritten")?;
        file.write_all(plan.content.as_bytes())
            .context("Destination creation failed; a partial new file may remain")?;
    }
    println!(
        "Import applied to {}.",
        sanitize_display(&output.display().to_string())
    );
    Ok(0)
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

#[cfg(test)]
mod guided_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn local_setup_reads_only_selected_files_and_never_copies_values() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("secretweaver.yaml");
        std::fs::write(
            dir.path().join(".env.local"),
            "API_KEY=the-real-value\nexport FLAG=ok\n",
        )
        .unwrap();
        // Project, stages, path, inspect, extras, per-key include/required, confirmation.
        let mut input = Cursor::new("demo\nlocal\n\ny\n\n\nlocal\n\n\ny\n");
        let mut output = Vec::new();
        assert_eq!(
            guided_init(config.to_str().unwrap(), &mut input, &mut output).unwrap(),
            0
        );
        let yaml = std::fs::read_to_string(&config).unwrap();
        let schema = parser::parse_schema(&yaml).unwrap();
        assert!(schema.secrets.contains_key("API_KEY"));
        assert!(schema.secrets.contains_key("FLAG"));
        assert_eq!(schema.secrets["API_KEY"].required, vec!["local"]);
        assert_eq!(schema.secrets["FLAG"].optional, vec!["local"]);
        assert!(!yaml.contains("the-real-value"));
        assert!(!String::from_utf8(output)
            .unwrap()
            .contains("the-real-value"));
    }

    #[test]
    fn unselected_dotenv_is_not_inspected_and_empty_setup_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("secretweaver.yaml");
        std::fs::write(dir.path().join(".env.local"), "not dotenv data\n").unwrap();
        let mut input = Cursor::new("\n\n\n\n\ny\n");
        let mut output = Vec::new();
        assert_eq!(
            guided_init(config.to_str().unwrap(), &mut input, &mut output).unwrap(),
            0
        );
        let schema = parser::load_schema(&config).unwrap();
        assert!(schema.secrets.is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.path().join(".env.local")).unwrap(),
            "not dotenv data\n"
        );
    }

    #[test]
    fn empty_local_setup_can_be_cancelled_without_files() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("secretweaver.yaml");
        let mut input = Cursor::new("\n\n\n\n\n\n");
        let mut output = Vec::new();
        assert_eq!(
            guided_init(config.to_str().unwrap(), &mut input, &mut output).unwrap(),
            1
        );
        assert!(!config.exists());
        assert!(!dir.path().join(".env.local").exists());
    }

    #[test]
    fn selected_bad_dotenv_is_refused_without_echoing_values() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("secretweaver.yaml");
        std::fs::write(
            dir.path().join(".env.local"),
            "KEY=secret-value\ncommand progress...\n",
        )
        .unwrap();
        let mut input = Cursor::new("\n\n\ny\n");
        let mut output = Vec::new();
        let error = guided_init(config.to_str().unwrap(), &mut input, &mut output).unwrap_err();
        assert!(!error.to_string().contains("secret-value"));
        assert!(!String::from_utf8(output).unwrap().contains("secret-value"));
        assert!(!config.exists());
    }

    #[cfg(unix)]
    #[test]
    fn selected_symlink_is_refused_without_reading_target() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("secretweaver.yaml");
        std::fs::write(dir.path().join("actual"), "LEAK=never-display\n").unwrap();
        symlink("actual", dir.path().join(".env.local")).unwrap();
        let mut input = Cursor::new("\n\n\ny\n");
        let mut output = Vec::new();
        assert!(guided_init(config.to_str().unwrap(), &mut input, &mut output).is_err());
        assert!(!config.exists());
        assert!(!String::from_utf8(output).unwrap().contains("never-display"));
    }

    #[test]
    fn dotenv_inspection_rejects_unterminated_duplicates_and_garbage() {
        use providers::env_file::inspect_dotenv_names as names;
        assert_eq!(
            names("A=\"line one\nline two\" # note\nexport B='ok'\n").unwrap(),
            vec!["A", "B"]
        );
        for text in [
            "A=\"unterminated",
            "A=1\nA=2\n",
            "A=1\nprogress info\n",
            "A='ok' garbage\n",
            "INVALID-NAME=1\n",
        ] {
            assert!(names(text).is_err());
        }
    }
}
