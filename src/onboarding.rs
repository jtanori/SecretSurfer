//! Onboarding helpers. Remote diagnostics are explicitly opt-in.

use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use secretweaver::providers;
use secretweaver::schema::{dependency::DependencyGraph, parser, types::ProviderConfig};
use secretweaver::stage::resolver;

use crate::{sanitize_display, ExampleExisting, OutputFormat};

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

// Compare intended names and, where available, existing file identities.
// This is a preflight check, not protection against a concurrent path swap.
fn same_destination(output: &Path, intended: &Path, other: &Path) -> bool {
    if intended_path(other).is_ok_and(|candidate| candidate == intended) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(a), Ok(b)) = (std::fs::metadata(output), std::fs::metadata(other)) {
            return a.dev() == b.dev() && a.ino() == b.ino();
        }
    }
    #[cfg(not(unix))]
    {
        if let (Ok(a), Ok(b)) = (std::fs::canonicalize(output), std::fs::canonicalize(other)) {
            return a == b;
        }
    }
    false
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
    const MAX_ANSWER_BYTES: u64 = 8_192;
    let mut answer = String::new();
    let read = (&mut *input)
        .take(MAX_ANSWER_BYTES + 1)
        .read_line(&mut answer)?;
    if read == 0 {
        bail!("Setup cancelled: no terminal input");
    }
    if read as u64 > MAX_ANSWER_BYTES {
        bail!("Interactive answer exceeds 8 KiB");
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
    if stages.len() > 128 {
        bail!("Setup supports at most 128 stages");
    }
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
                if key.len() > 256 {
                    bail!("Selected dotenv contains a secret name over 256 bytes");
                }
                discovered.entry(key).or_default().push(stage.clone());
                if discovered.len() > 4_096 {
                    bail!("Setup supports at most 4096 secret names");
                }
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
        if key.len() > 256 || !valid_env_name(&key) {
            bail!("Secret names must be dotenv identifiers of at most 256 bytes");
        }
        discovered.entry(key).or_insert_with(|| stages.clone());
        if discovered.len() > 4_096 {
            bail!("Setup supports at most 4096 secret names");
        }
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
            &format!("Stages where {key} is required, comma-separated (Enter = none): "),
        )?;
        let required = split_names(&required_input);
        if !required_input.is_empty() && required.is_empty() {
            bail!("Enter selected required stages or leave the answer blank");
        }
        if required.iter().any(|s| !stages.contains(s)) {
            bail!("A required stage was not selected; no schema was written");
        }
        let mut unique = std::collections::HashSet::new();
        if required.iter().any(|s| !unique.insert(s)) {
            bail!("Required stages must be unique");
        }
        let suggested_optional: Vec<_> = suggested_stages
            .iter()
            .filter(|s| !required.contains(s))
            .cloned()
            .collect();
        let suggestion = if suggested_optional.is_empty() {
            "none".to_string()
        } else {
            suggested_optional.join(", ")
        };
        let optional_input = prompt(
            input,
            output,
            &format!("Optional stages for {key} [{suggestion}] (Enter = suggested, - = none): "),
        )?;
        let optional = if optional_input.is_empty() {
            suggested_optional
        } else if optional_input == "-" {
            Vec::new()
        } else {
            let selected = split_names(&optional_input);
            if selected.is_empty() {
                bail!("Enter selected optional stages or '-' for none");
            }
            selected
        };
        let mut unique = std::collections::HashSet::new();
        if optional.iter().any(|s| !stages.contains(s)) {
            bail!("An optional stage was not selected; no schema was written");
        }
        if optional
            .iter()
            .any(|s| required.contains(s) || !unique.insert(s))
        {
            bail!("Optional stages must be unique and not also required");
        }
        let format = prompt(
            input,
            output,
            &format!(
            "Format hint for {key} [string] (string, url, boolean, integer, json, base64, hex): "
        ),
        )?;
        let format = if format.is_empty() {
            "string"
        } else {
            format.as_str()
        };
        if !matches!(
            format,
            "string" | "url" | "boolean" | "integer" | "json" | "base64" | "hex"
        ) {
            bail!("Unsupported format hint; no schema was written");
        }
        secrets.insert(
            key,
            serde_json::json!({"required":required,"optional":optional,"format":format}),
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
    // The schema may be selected through an existing hard link, not just its
    // pathname. This preflight is not a defense against concurrent swaps.
    if same_destination(output, &dest_path, Path::new(config)) {
        bail!("The destination is the schema file; choose a dotenv file instead");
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
        // The non-Unix replacement fallback writes through the existing inode;
        // it cannot reliably detect hard links to the schema or other files.
        // Permit preview/no-op, but do not modify an existing file there.
        #[cfg(not(unix))]
        bail!("Existing-file import is preview-only on this platform; use a new destination");

        // Guard stale previews; a non-cooperating writer can still race this
        // check, so this is not advertised as a compare-and-swap transaction.
        #[cfg(unix)]
        {
            let current = read_bounded(open_input_file(output).map_err(|_| {
                anyhow::anyhow!("Destination changed or became inaccessible; refusing to write")
            })?)?;
            if current != original {
                bail!("Destination changed since preview; retry the import");
            }
            providers::env_file::replace_existing_dotenv(output, &plan.content)
            .map_err(|_| anyhow::anyhow!("Could not replace destination; it may have changed, or durability may be uncertain"))?;
        }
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

pub(crate) fn example(
    config: &str,
    stage: &str,
    output: &Path,
    existing: ExampleExisting,
    write: bool,
) -> Result<i32> {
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

    if !write && existing == ExampleExisting::Refuse {
        print!("{}", content);
        eprintln!(
            "Preview only; pass --write to create {} (existing files are never overwritten by default).",
            sanitize_display(&output.display().to_string())
        );
        return Ok(0);
    }

    let destination = intended_path(output)?;
    // Protect both configured secret files and the schema, including existing
    // hard links on Unix. The normal write helpers still reject symlink paths.
    if same_destination(output, &destination, Path::new(config)) {
        bail!("Example destination is the schema file; choose a different path");
    }
    let schema_dir = providers::schema_dir_of(Path::new(config));
    for stage_config in schema.stages.values() {
        for provider in &stage_config.providers {
            if let ProviderConfig::EnvFile { path, .. } =
                providers::resolve_against_schema_dir(&schema_dir, provider)
            {
                if same_destination(output, &destination, Path::new(&path)) {
                    bail!(
                        "Example destination is a configured secret file; choose a different path"
                    );
                }
            }
        }
    }

    let exists = match std::fs::symlink_metadata(output) {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => bail!("Cannot inspect the example destination"),
    };
    if !exists {
        if !write {
            print!("{}", content);
            eprintln!("Preview only; pass --write to create the example.");
            return Ok(0);
        }
        let mut file = create_new_file(output)
            .context("Cannot create example (existing paths are never overwritten)")?;
        file.write_all(content.as_bytes())
            .context("Could not write the complete example; the new file may be incomplete")?;
        println!(
            "Created {} with empty values.",
            sanitize_display(&output.display().to_string())
        );
        return Ok(0);
    }
    if existing == ExampleExisting::Refuse {
        bail!("Cannot create example (existing paths are never overwritten by default)");
    }
    // Check even a no-op keep, so a symlink or special file is not presented
    // as a supported example destination. Never display existing contents.
    let original = read_bounded(
        open_input_file(output)
            .map_err(|_| anyhow::anyhow!("Cannot safely open the existing example"))?,
    )
    .map_err(|_| anyhow::anyhow!("Cannot safely read the existing example"))?;
    if existing == ExampleExisting::Keep {
        println!("Existing example kept; no changes made.");
        return Ok(0);
    }
    let old_names = providers::env_file::inspect_empty_example(&original).map_err(|_| {
        anyhow::anyhow!("Existing example is invalid, ambiguous, or contains a non-empty value; no changes made")
    })?;
    let new_names = providers::env_file::inspect_empty_example(&content)
        .map_err(|_| anyhow::anyhow!("Generated example is invalid"))?;
    let old_set: std::collections::HashSet<_> = old_names.iter().collect();
    let new_set: std::collections::HashSet<_> = new_names.iter().collect();
    let mut proposed = if existing == ExampleExisting::Merge {
        original.clone()
    } else {
        content
    };
    println!(
        "Example preview for {} (names only):",
        sanitize_display(&output.display().to_string())
    );
    if existing == ExampleExisting::Merge {
        let eol = if original.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        for name in &new_names {
            if old_set.contains(name) {
                println!("  {}: keep", sanitize_display(name));
            } else {
                println!("  {}: add", sanitize_display(name));
                if !proposed.is_empty() && !proposed.ends_with('\n') {
                    proposed.push_str(eol);
                }
                proposed.push_str(name);
                proposed.push('=');
                proposed.push_str(eol);
            }
        }
    } else {
        for name in &old_names {
            if !new_set.contains(name) {
                println!("  {}: remove", sanitize_display(name));
            }
        }
        for name in &new_names {
            println!(
                "  {}: {}",
                sanitize_display(name),
                if old_set.contains(name) {
                    "replace empty entry"
                } else {
                    "add"
                }
            );
        }
        println!("  Existing comments and formatting will be replaced.");
    }
    eprintln!("Review existing example comments before sharing; they are not scanned for secrets.");
    if !write {
        #[cfg(unix)]
        println!("Preview only; pass --write to apply the selected action.");
        #[cfg(not(unix))]
        println!("Preview only; updating existing examples is not supported on this platform.");
        return Ok(0);
    }
    if proposed == original {
        println!("No changes needed.");
        return Ok(0);
    }
    // The non-Unix provider fallback uses in-place writes and cannot reliably
    // detect hard-link aliases. Refuse instead of risking a configured secret
    // file or schema; preview and new-file creation remain available.
    #[cfg(not(unix))]
    {
        bail!("Updating an existing example is not supported on this platform; preview or create a new file instead");
    }
    #[cfg(unix)]
    {
        let current = read_bounded(open_input_file(output).map_err(|_| {
            anyhow::anyhow!("Example changed or became inaccessible; refusing to write")
        })?)
        .map_err(|_| anyhow::anyhow!("Cannot safely reread the example"))?;
        if current != original {
            bail!("Example changed since preview; retry");
        }
        providers::env_file::replace_existing_dotenv(output, &proposed).map_err(|_| {
            anyhow::anyhow!(
                "Could not replace example; it may have changed, or durability may be uncertain"
            )
        })?;
        println!(
            "Updated {} with empty values.",
            sanitize_display(&output.display().to_string())
        );
        Ok(0)
    }
}

fn provider_label(cfg: &ProviderConfig) -> String {
    let label = match cfg {
        ProviderConfig::Vercel {
            project_id,
            team_id,
            target,
            ..
        } => format!(
            "vercel project {} team {} targets {}",
            project_id,
            team_id.as_deref().unwrap_or("personal"),
            if target.is_empty() {
                "production,preview,development".to_string()
            } else {
                target.join(",")
            }
        ),
        _ => cfg.display_name(),
    };
    sanitize_display(&label)
}

/// Handle only the draft-routed dry-run path. Legacy schemas return `None` and
/// retain their existing behavior. This cannot enable a write: the normal
/// parser still rejects routing for every non-preview command.
pub(crate) fn routed_push_preview(
    yaml: &str,
    stage: &str,
    from: Option<&str>,
    allow_undeclared: bool,
) -> Result<Option<i32>> {
    let Ok(root) = serde_yaml::from_str::<serde_yaml::Value>(yaml) else {
        return Ok(None);
    };
    if !root
        .as_mapping()
        .is_some_and(|m| m.contains_key(serde_yaml::Value::String("routing".into())))
    {
        return Ok(None);
    }
    if allow_undeclared {
        bail!("Routed previews do not support --allow-undeclared");
    }
    let routing = secretweaver::schema::routing::validate_candidate(yaml)?;
    let from = from.context("Routed preview requires an explicit --from dotenv file")?;
    if from == "-" {
        bail!("Routed preview requires a dotenv file, not standard input");
    }
    let input = open_input_file(Path::new(from))
        .map_err(|_| anyhow::anyhow!("Cannot safely read the selected dotenv file"))?;
    let text = read_bounded(input)
        .map_err(|_| anyhow::anyhow!("Cannot safely read the selected dotenv file"))?;
    let plan = routing.prepare_dotenv_push(stage, &text)?;
    let overlaps = plan.possible_overlaps()?;
    let value_checks = plan.check_source_values()?;
    // Build the complete report before printing it. Secret values are never
    // included; provider-specific actual impact remains unknown without reads.
    let mut lines = Vec::new();
    for entry in plan.entries() {
        let secret = entry.planned();
        if secret.destinations().is_empty() {
            lines.push(format!(
                "  {} → no destinations (explicit)",
                sanitize_display(secret.key())
            ));
        }
        for provider in secret.destinations() {
            let detail = match provider.config() {
                ProviderConfig::EnvFile { path, .. } => format!("local file {}", path),
                ProviderConfig::GitHubActions {
                    repository,
                    environment,
                    ..
                } => {
                    let (scope, key_name) = secret.github_options();
                    let scope = match (scope, environment.as_deref()) {
                        (Some("repository"), _) | (None, None) => "repository".to_string(),
                        (Some("environment"), Some(env)) | (None, Some(env)) => {
                            format!("environment {}", env)
                        }
                        _ => bail!("A GitHub destination has an invalid or missing scope"),
                    };
                    format!(
                        "GitHub repository {} / {} / key {}",
                        repository,
                        scope,
                        key_name.unwrap_or(secret.key())
                    )
                }
                ProviderConfig::Vercel {
                    project_id,
                    team_id,
                    target,
                    ..
                } => {
                    let targets = if target.is_empty() {
                        "production,preview,development".to_string()
                    } else {
                        target.join(",")
                    };
                    format!(
                        "Vercel project {} / team {} / targets {} / key {} (actual impact unknown)",
                        project_id,
                        team_id.as_deref().unwrap_or("default account, unverified"),
                        targets,
                        secret.key()
                    )
                }
                ProviderConfig::Shell { name, .. } => {
                    format!("shell adapter {} (not executed)", name)
                }
                other => format!("{} (unsupported)", other.type_name()),
            };
            lines.push(format!(
                "  {} → [{}] {}",
                sanitize_display(secret.key()),
                provider.id(),
                sanitize_display(&detail)
            ));
        }
        use secretweaver::schema::routing::SourceValueState;
        let reason = match entry.value_state() {
            SourceValueState::Empty => Some("empty"),
            SourceValueState::Masked => Some("masked"),
            SourceValueState::Usable => None,
        };
        if let Some(reason) = reason {
            lines.push(format!(
                "  {}: {reason} source value; would not be written",
                sanitize_display(secret.key())
            ));
        }
    }
    println!(
        "Routed names-only preview for stage {}:",
        sanitize_display(stage)
    );
    for line in lines {
        println!("{line}");
    }
    for warning in overlaps.warnings() {
        println!(
            "  Possible overlapping destination: {} [{}] / {} [{}]",
            sanitize_display(warning.left_secret),
            warning.left_provider,
            sanitize_display(warning.right_secret),
            warning.right_provider
        );
    }
    for check in &value_checks {
        if let secretweaver::schema::routing::SourceCheckStatus::Checked(failures) = check.status()
        {
            if !failures.is_empty() {
                use secretweaver::schema::routing::SourceCheckFailure;
                let reasons: Vec<_> = failures
                    .iter()
                    .map(|failure| match failure {
                        SourceCheckFailure::Format => "format",
                        SourceCheckFailure::Pattern => "pattern",
                        SourceCheckFailure::MinimumLength => "minimum length",
                        SourceCheckFailure::MaximumLength => "maximum length",
                        SourceCheckFailure::Enum => "enum",
                    })
                    .collect();
                println!(
                    "  {}: source fails declared per-value checks ({}); not write-ready",
                    sanitize_display(check.key()),
                    reasons.join(", ")
                );
            }
        }
    }
    println!("Preview only: no provider was contacted or changed. Applicable source format, pattern, length and enum checks were evaluated; PEM is permissive. Empty, masked and no-destination values were not checked. Stage requirements, provider configuration and actual Vercel impact were not verified. Missing overlap warnings do not prove targets distinct. Routed writes are not enabled.");
    Ok(Some(0))
}

/// Select a subset of effective provider instances for each route in memory.
/// Numbers are only menu choices for this one snapshot, never durable IDs.
fn choose_migration_destinations(
    plan: &mut secretweaver::schema::migration::MigrationPlan,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<()> {
    writeln!(output, "This is a preview only: selections are not saved, no schema or provider will change, and routed writes are disabled.")?;
    writeln!(output, "Each route starts with legacy fan-out. Choose numbers to narrow it, 'none' for no destinations, Enter to keep all, or 'q' to cancel.")?;
    let routes: Vec<_> = plan
        .stages()
        .iter()
        .flat_map(|(stage, data)| {
            data.routes()
                .keys()
                .map(move |key| (stage.clone(), key.clone()))
        })
        .collect();
    for (stage, key) in routes {
        let ids = plan.stages()[&stage].provider_ids().to_vec();
        writeln!(
            output,
            "\nStage {}, secret {}:",
            sanitize_display(&stage),
            sanitize_display(&key)
        )?;
        for (index, id) in ids.iter().enumerate() {
            let provider = &plan.providers()[id];
            writeln!(
                output,
                "  {}. {} [{}] (from stage {})",
                index + 1,
                provider_label(provider.config()),
                id,
                sanitize_display(provider.owner_stage())
            )?;
        }
        loop {
            let answer = prompt(input, output, "Destinations [all]: ")?;
            if answer.eq_ignore_ascii_case("q") {
                bail!("Migration preview cancelled; nothing was saved");
            }
            let chosen = if answer.is_empty() || answer.eq_ignore_ascii_case("all") {
                Some(ids.clone())
            } else if answer.eq_ignore_ascii_case("none") {
                Some(Vec::new())
            } else {
                let mut chosen = Vec::new();
                let mut seen = std::collections::HashSet::new();
                let mut valid = true;
                for part in answer.split(',') {
                    let index = part.trim().parse::<usize>().ok();
                    match index
                        .and_then(|n| n.checked_sub(1))
                        .and_then(|n| ids.get(n))
                    {
                        Some(id) if seen.insert(id) => chosen.push(id.clone()),
                        _ => {
                            valid = false;
                            break;
                        }
                    }
                }
                valid.then_some(chosen)
            };
            if let Some(chosen) = chosen {
                plan.select_destinations(&stage, &key, &chosen)?;
                break;
            }
            writeln!(output, "Invalid selection. Enter distinct menu numbers separated by commas, 'none', or Enter.")?;
        }
    }
    Ok(())
}

/// Preview only: do not write YAML, construct providers, or contact remotes.
pub(crate) fn preview_migration(
    config: &str,
    format: &OutputFormat,
    choose_destinations: bool,
) -> Result<i32> {
    if matches!(format, OutputFormat::GithubActions) {
        bail!("migration preview supports human and json output");
    }
    let source = open_input_file(Path::new(config))
        .map_err(|_| anyhow::anyhow!("Cannot safely read the selected schema"))?;
    let yaml = read_bounded(source)
        .map_err(|_| anyhow::anyhow!("Cannot safely read the selected schema"))?;
    let mut plan = secretweaver::schema::migration::propose(&yaml)?;
    if choose_destinations {
        choose_migration_destinations(
            &mut plan,
            &mut std::io::stdin().lock(),
            &mut std::io::stdout().lock(),
        )?;
    }
    let providers: Vec<_> = plan
        .providers()
        .iter()
        .map(|(id, provider)| {
            serde_json::json!({"id": id, "owner_stage": sanitize_display(provider.owner_stage()),
            "provider": provider_label(provider.config())})
        })
        .collect();
    let stages: Vec<_> = plan.stages().iter().map(|(name, stage)| {
        let routes: Vec<_> = stage.routes().iter().map(|(key, ids)|
            serde_json::json!({"key": sanitize_display(key), "destinations": ids})).collect();
        serde_json::json!({"stage": sanitize_display(name), "providers": stage.provider_ids(), "routes": routes})
    }).collect();
    let note = "Preview only: no schema or provider was changed, and choices are not saved. Routes start with legacy fan-out for declared keys; routed mode cannot use --allow-undeclared. Per-secret provider scope and key overrides are not expanded here. Applying migration and routed writes are not implemented.";
    if matches!(format, OutputFormat::Json) {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"applied":false,"providers":providers,"stages":stages,"note":note})
            )?
        );
    } else {
        println!("Legacy routing migration preview (proposed IDs are not yet persisted):");
        for provider in &providers {
            println!(
                "  {} [{}] from stage {}",
                provider["provider"].as_str().unwrap_or("?"),
                provider["id"].as_str().unwrap_or("?"),
                provider["owner_stage"].as_str().unwrap_or("?")
            );
        }
        for stage in &stages {
            println!("Stage {}:", stage["stage"].as_str().unwrap_or("?"));
            for route in stage["routes"].as_array().unwrap() {
                let ids: Vec<_> = route["destinations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|id| id.as_str())
                    .collect();
                println!(
                    "  {} → {}",
                    route["key"].as_str().unwrap_or("?"),
                    ids.join(", ")
                );
            }
        }
        println!("{note}");
    }
    Ok(0)
}

// Bind two already-open regular files on Unix, including hard-link aliases.
#[cfg(unix)]
fn same_open_file(a: &std::fs::File, b: &std::fs::File, _: &Path, _: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let a = a.metadata()?;
    let b = b.metadata()?;
    Ok(a.dev() == b.dev() && a.ino() == b.ino())
}

// Non-Unix canonical paths cannot identify distinct hard links. Comparison is
// read-only; report this residual limitation instead of promising alias safety.
#[cfg(not(unix))]
fn same_open_file(_: &std::fs::File, _: &std::fs::File, a: &Path, b: &Path) -> Result<bool> {
    Ok(std::fs::canonicalize(a)? == std::fs::canonicalize(b)?)
}

/// Explicit local-to-local value comparison, returning only names and states.
/// Reads exactly the selected files, never creates a provider or calls a remote.
pub(crate) fn compare_local(
    config: &str,
    stage: &str,
    format: &OutputFormat,
    from: &Path,
    to: &Path,
) -> Result<i32> {
    if matches!(format, OutputFormat::GithubActions) {
        bail!("Local comparison supports human and json output");
    }
    let yaml = read_bounded(
        open_input_file(Path::new(config))
            .map_err(|_| anyhow::anyhow!("Cannot safely read the selected schema"))?,
    )
    .map_err(|_| anyhow::anyhow!("Cannot safely read the selected schema"))?;
    let schema = parser::parse_schema(&yaml)
        .map_err(|_| anyhow::anyhow!("Cannot validate the selected legacy schema"))?;
    let chain = resolver::inheritance_chain(&schema, stage)?;
    let requirements = resolver::effective_requirements(&schema, stage)?;
    let source = open_input_file(from)
        .map_err(|_| anyhow::anyhow!("Cannot safely read the selected source file"))?;
    let destination = open_input_file(to)
        .map_err(|_| anyhow::anyhow!("Cannot safely read the selected destination file"))?;
    if same_open_file(&source, &destination, from, to)
        .map_err(|_| anyhow::anyhow!("Cannot safely compare selected file identities"))?
    {
        bail!("Source and destination refer to the same file; select different files");
    }
    let intended = intended_path(to)?;
    let schema_dir = providers::schema_dir_of(Path::new(config));
    let mut selected = Vec::new();
    for owner in &chain {
        for (index, cfg) in schema.stages[owner].providers.iter().enumerate() {
            if let ProviderConfig::EnvFile { path, .. } =
                providers::resolve_against_schema_dir(&schema_dir, cfg)
            {
                let path = Path::new(&path);
                if same_destination(to, &intended, path) {
                    let configured = open_input_file(path).map_err(|_| {
                        anyhow::anyhow!("The configured destination path cannot be safely read")
                    })?;
                    if !same_open_file(&destination, &configured, to, path).map_err(|_| {
                        anyhow::anyhow!("Cannot safely compare destination identities")
                    })? {
                        bail!("Destination changed during selection; retry");
                    }
                    selected.push((
                        format!("{}:{}", sanitize_display(owner), index + 1),
                        provider_label(cfg),
                    ));
                }
            }
        }
    }
    if selected.len() != 1 {
        bail!("Select a destination matching exactly one effective dotenv provider; use --per-provider or doctor to inspect instances");
    }
    let source = read_bounded(source)
        .map_err(|_| anyhow::anyhow!("Cannot safely read the selected source file"))?;
    let destination = read_bounded(destination)
        .map_err(|_| anyhow::anyhow!("Cannot safely read the selected destination file"))?;
    let declared: Vec<_> = schema.secrets.keys().cloned().collect();
    let relevant: Vec<_> = schema
        .secrets
        .iter()
        .filter_map(|(name, def)| {
            (requirements.contains_key(name)
                || def
                    .required_when
                    .iter()
                    .any(|r| r.stages.iter().any(|s| chain.contains(s))))
            .then_some(name.clone())
        })
        .collect();
    let result = providers::env_file::compare_local_dotenv(&source, &destination, &declared, &relevant)
        .map_err(|_| anyhow::anyhow!("Comparison input is invalid, ambiguous, or has undeclared source keys; nothing was changed"))?;
    let complete = result.unknown.is_empty() && result.missing_from_source.is_empty();
    let compared = !result.updated.is_empty() || !result.unchanged.is_empty();
    let cleaned = |names: &[String]| {
        names
            .iter()
            .map(|name| sanitize_display(name))
            .collect::<Vec<_>>()
    };
    let (id, label) = &selected[0];
    let report = serde_json::json!({
        "stage": sanitize_display(stage), "provider_id": id, "provider": label,
        "source": sanitize_display(&from.display().to_string()),
        "destination": sanitize_display(&to.display().to_string()),
        "complete": complete, "values_compared": compared,
        "conditional_requirements_evaluated": false,
        "created": cleaned(&result.created), "updated": cleaned(&result.updated),
        "unchanged": cleaned(&result.unchanged), "unknown": cleaned(&result.unknown),
        "missing": cleaned(&result.missing), "extra": cleaned(&result.extra),
        "missing_from_source": cleaned(&result.missing_from_source),
    });
    if matches!(format, OutputFormat::Json) {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "Local comparison for stage {} — {} [{}] (no values shown):",
            sanitize_display(stage),
            label,
            id
        );
        for (title, names) in [
            ("created", &result.created),
            ("updated", &result.updated),
            ("unchanged", &result.unchanged),
            ("unknown", &result.unknown),
            ("missing", &result.missing),
            ("extra", &result.extra),
            ("missing from source", &result.missing_from_source),
        ] {
            println!(
                "  {:<19} {:>4}  {}",
                title,
                names.len(),
                cleaned(names).join(", ")
            );
        }
        println!("Read-only snapshots; no provider was contacted or changed. Conditional requirements are listed without evaluating their conditions.");
        if !complete {
            println!("Incomplete: masked/empty values or missing source names cannot be compared.");
        }
    }
    Ok(if complete { 0 } else { 1 })
}

/// Names-only status; a stage's inherited provider instances are kept separate.
/// Remote reads are opt-in and shell adapters are never executed here.
pub(crate) async fn provider_status(
    config: &str,
    stage: &str,
    format: &OutputFormat,
    include_remote: bool,
) -> Result<i32> {
    use secretweaver::providers::traits::Presence;
    if matches!(format, OutputFormat::GithubActions) {
        bail!("per-provider diff supports human and json output");
    }
    let schema = parser::load_schema(Path::new(config))
        .map_err(|_| anyhow::anyhow!("Cannot read or validate the schema"))?;
    let chain = resolver::inheritance_chain(&schema, stage)?;
    let requirements = resolver::effective_requirements(&schema, stage)?;
    let relevant: Vec<_> = schema
        .secrets
        .iter()
        .filter_map(|(name, def)| {
            let kind = if requirements.get(name).is_some_and(|r| r.is_required()) {
                "required"
            } else if requirements.contains_key(name) {
                "optional"
            } else if def
                .required_when
                .iter()
                .any(|rule| rule.stages.iter().any(|s| chain.contains(s)))
            {
                "conditional"
            } else {
                return None;
            };
            Some((name, kind))
        })
        .collect();
    let schema_dir = providers::schema_dir_of(Path::new(config));
    let mut rows: Vec<serde_json::Value> = Vec::new();
    let mut incomplete = false;
    for owner in &chain {
        for (index, cfg) in schema.stages[owner].providers.iter().enumerate() {
            let label = provider_label(cfg);
            let id = format!("{}:{}", sanitize_display(owner), index + 1);
            let remote = matches!(
                cfg,
                ProviderConfig::GitHubActions { .. } | ProviderConfig::Vercel { .. }
            );
            let supported = matches!(
                cfg,
                ProviderConfig::EnvFile { .. }
                    | ProviderConfig::GitHubActions { .. }
                    | ProviderConfig::Vercel { .. }
            );
            let unavailable = if !supported {
                Some("unsupported; shell commands are never run")
            } else if remote && !include_remote {
                Some("remote not checked; pass --include-remote to opt in")
            } else {
                None
            };
            if remote && include_remote {
                eprintln!("Read-only presence check: {} [{}]", label, id);
            }
            let resolved = providers::resolve_against_schema_dir(&schema_dir, cfg);
            let provider = if unavailable.is_none() {
                providers::create_provider(&resolved, &schema.secrets).ok()
            } else {
                None
            };
            let mut provider_incomplete = provider.is_none() || relevant.is_empty();
            let mut entries = Vec::new();
            for (name, requirement) in &relevant {
                let scopes = if let Some(provider) = &provider {
                    match provider.inspect_presence(name).await {
                        Ok(scopes) if !scopes.is_empty() => {
                            if scopes
                                .iter()
                                .any(|scope| scope.presence == Presence::Unknown)
                            {
                                provider_incomplete = true;
                            }
                            scopes.into_iter().map(|scope| serde_json::json!({"scope":sanitize_display(&scope.scope),"presence":scope.presence,"value_status":scope.value_status})).collect::<Vec<_>>()
                        }
                        _ => {
                            provider_incomplete = true;
                            vec![
                                serde_json::json!({"scope":"unknown","presence":"unknown","value_status":"inspection failed or was incomplete"}),
                            ]
                        }
                    }
                } else {
                    provider_incomplete = true;
                    vec![
                        serde_json::json!({"scope":"unknown","presence":"unknown","value_status":unavailable.unwrap_or("provider unavailable; check credentials and configuration")}),
                    ]
                };
                entries.push(serde_json::json!({"key":sanitize_display(name),"requirement":requirement,"scopes":scopes}));
            }
            // Even a provider with no relevant keys must not be misrepresented
            // as verified if it could not be inspected.
            let provider_state = if provider_incomplete {
                incomplete = true;
                "unknown"
            } else {
                "inspected"
            };
            rows.push(serde_json::json!({"id":id,"provider":label,"state":provider_state,"entries":entries}));
        }
    }
    if rows.is_empty() {
        bail!("Stage has no configured providers");
    }
    if matches!(format, OutputFormat::Json) {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"stage":sanitize_display(stage), "complete":!incomplete, "values_compared":false, "vercel_branch_scoped_excluded":true, "providers":rows})
            )?
        );
    } else {
        println!(
            "Per-provider presence for stage {} (values are not compared):",
            sanitize_display(stage)
        );
        for row in &rows {
            println!(
                "  {} [{}] ({})",
                row["provider"].as_str().unwrap_or("?"),
                row["id"].as_str().unwrap_or("?"),
                row["state"].as_str().unwrap_or("?")
            );
            for entry in row["entries"].as_array().unwrap() {
                for scope in entry["scopes"].as_array().unwrap() {
                    println!(
                        "    {} [{}] {}: {} — {}",
                        entry["key"].as_str().unwrap_or("?"),
                        entry["requirement"].as_str().unwrap_or("?"),
                        scope["scope"].as_str().unwrap_or("?"),
                        scope["presence"].as_str().unwrap_or("unknown"),
                        scope["value_status"].as_str().unwrap_or("unknown")
                    );
                }
            }
        }
        println!("Vercel branch-scoped records are excluded; presence does not prove equal values, write access, or a uniquely manageable record.");
        if incomplete {
            println!("Report incomplete: at least one provider or scope is unknown.");
        }
    }
    Ok(if incomplete { 1 } else { 0 })
}

// A menu choice holds the configuration from the schema snapshot used to display
// it. Positional IDs are informational only and never grant later permission.
struct DiscoveryChoice {
    id: String,
    label: String,
    scope: String,
    api_base: String,
    config: ProviderConfig,
}

// Present the real configured API endpoint before consent. Credentials in URL
// userinfo, query or fragment are forbidden; cleartext is limited to loopback
// so mock servers can be used without normalizing production HTTP as safe.
fn discovery_api_base(variable: &str, default: &str, token_variable: &str) -> Result<String> {
    let raw = std::env::var(variable)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default.to_string());
    let raw = raw.trim_end_matches('/');
    if raw.len() > 2048
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        bail!("Invalid discovery API base URL");
    }
    if std::env::var(token_variable)
        .ok()
        .is_some_and(|token| !token.is_empty() && raw.contains(&token))
    {
        bail!("Discovery API base URL must not contain credentials");
    }
    let url =
        url::Url::parse(raw).map_err(|_| anyhow::anyhow!("Invalid discovery API base URL"))?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        bail!("Discovery API base URL must not contain credentials, query or fragment");
    }
    let local = matches!(url.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(url.host(), Some(url::Host::Ipv6(ip)) if ip.is_loopback());
    if url.scheme() != "https" && !(url.scheme() == "http" && local) {
        bail!("Discovery requires HTTPS, except for loopback IP test endpoints");
    }
    // Present and use one canonical URL, not two independently resolved forms.
    let canonical = url.as_str().trim_end_matches('/');
    if std::env::var(token_variable)
        .ok()
        .is_some_and(|token| !token.is_empty() && canonical.contains(&token))
    {
        bail!("Discovery API base URL must not contain credentials");
    }
    Ok(canonical.to_string())
}

fn discovery_choices(
    schema: &secretweaver::schema::types::SecretWeaverSchema,
    stage: &str,
) -> Result<Vec<DiscoveryChoice>> {
    let chain = resolver::inheritance_chain(schema, stage)?;
    let mut choices = Vec::new();
    for owner in &chain {
        for (index, cfg) in schema.stages[owner].providers.iter().enumerate() {
            let id = format!("{}:{}", sanitize_display(owner), index + 1);
            match cfg {
                ProviderConfig::GitHubActions {
                    repository,
                    environment,
                    token_env_var,
                } => {
                    let base = discovery_api_base(
                        "SW_GITHUB_API_URL",
                        "https://api.github.com",
                        token_env_var.as_deref().unwrap_or("GITHUB_TOKEN"),
                    )?;
                    let label = format!("GitHub repository {}", sanitize_display(repository));
                    choices.push(DiscoveryChoice {
                        id: id.clone(),
                        label: label.clone(),
                        scope: "repository".into(),
                        api_base: base.clone(),
                        config: cfg.clone(),
                    });
                    if let Some(environment) = environment {
                        if environment.trim().is_empty() {
                            bail!("GitHub discovery requires a nonempty configured environment");
                        }
                        choices.push(DiscoveryChoice {
                            id,
                            label: format!("{label} environment {}", sanitize_display(environment)),
                            scope: "environment".into(),
                            api_base: base,
                            config: cfg.clone(),
                        });
                    }
                }
                ProviderConfig::Vercel {
                    project_id,
                    team_id,
                    target,
                    token_env_var,
                } => {
                    let base = discovery_api_base(
                        "SW_VERCEL_API_URL",
                        "https://api.vercel.com",
                        token_env_var,
                    )?;
                    let label = format!(
                        "Vercel project {} / team {}",
                        sanitize_display(project_id),
                        team_id
                            .as_deref()
                            .map(sanitize_display)
                            .unwrap_or_else(|| "default account (unverified)".into())
                    );
                    let targets: Vec<&str> = if target.is_empty() {
                        vec!["production", "preview", "development"]
                    } else {
                        target.iter().map(String::as_str).collect()
                    };
                    let mut seen = std::collections::HashSet::new();
                    for scope in targets {
                        if !["production", "preview", "development"].contains(&scope)
                            || !seen.insert(scope)
                        {
                            bail!("Invalid or duplicate Vercel discovery target");
                        }
                        choices.push(DiscoveryChoice {
                            id: id.clone(),
                            label: label.clone(),
                            scope: scope.into(),
                            api_base: base.clone(),
                            config: cfg.clone(),
                        });
                    }
                }
                _ => {}
            }
            if choices.len() > 256 {
                bail!("Too many remote discovery choices");
            }
        }
    }
    Ok(choices)
}

fn show_discovery_choices(choices: &[DiscoveryChoice], output: &mut impl Write) -> Result<()> {
    writeln!(
        output,
        "Remote discovery preview: no provider has been contacted."
    )?;
    for (index, choice) in choices.iter().enumerate() {
        writeln!(
            output,
            "  {}. {} [{}] / scope {} / API base {}",
            index + 1,
            choice.label,
            choice.id,
            choice.scope,
            choice.api_base
        )?;
    }
    if choices.is_empty() {
        writeln!(
            output,
            "No supported remote scopes are configured for this stage."
        )?;
    }
    writeln!(output, "GitHub exposes secret names, not values. Vercel may return values in its project-wide listing; they are discarded. Vercel branch-scoped records are excluded.")?;
    writeln!(output, "No schema or provider is changed. Names are provider-facing, not automatic schema mappings.")?;
    Ok(())
}

fn choose_discovery(
    choices: &[DiscoveryChoice],
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<Option<usize>> {
    show_discovery_choices(choices, output)?;
    if choices.is_empty() {
        return Ok(None);
    }
    let selected = loop {
        let answer = prompt(input, output, "Select one number (Enter or q cancels): ")?;
        if answer.is_empty() || answer.eq_ignore_ascii_case("q") {
            return Ok(None);
        }
        if let Some(index) = answer
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .filter(|n| *n < choices.len())
        {
            break index;
        }
        writeln!(output, "Choose a number from the list, or cancel.")?;
    };
    let choice = &choices[selected];
    writeln!(
        output,
        "Selected: {} [{}] / scope {} / API base {}",
        choice.label, choice.id, choice.scope, choice.api_base
    )?;
    if matches!(choice.config, ProviderConfig::Vercel { .. }) {
        writeln!(output, "This requests the project-wide environment-variable listing, then filters the selected target locally; the response may contain secret values.")?;
    } else {
        writeln!(output, "This requests read access to secret names in the selected GitHub scope; GitHub does not return Actions secret values.")?;
    }
    if !yes(&prompt(
        input,
        output,
        "Contact this exact target now? [y/N]: ",
    )?) {
        return Ok(None);
    }
    Ok(Some(selected))
}

/// Discover names for one selected remote scope. Selection and consent are
/// bound to the same in-memory schema/config snapshot used for the request.
pub(crate) async fn discover(
    config: &str,
    stage: &str,
    format: &OutputFormat,
    choose: bool,
) -> Result<i32> {
    if matches!(format, OutputFormat::GithubActions) {
        bail!("discover supports human and json preview output");
    }
    let yaml = read_bounded(
        open_input_file(Path::new(config))
            .map_err(|_| anyhow::anyhow!("Cannot safely read the selected schema"))?,
    )
    .map_err(|_| anyhow::anyhow!("Cannot safely read the selected schema"))?;
    let schema = parser::parse_schema(&yaml)
        .map_err(|_| anyhow::anyhow!("Cannot validate the selected legacy schema"))?;
    let choices = discovery_choices(&schema, stage)?;
    if !choose {
        if matches!(format, OutputFormat::Json) {
            let rows: Vec<_> = choices.iter().enumerate().map(|(i, choice)| serde_json::json!({"number":i+1,"id":choice.id,"provider":choice.label,"scope":choice.scope,"api_base":choice.api_base})).collect();
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"contacted":false,"stage":sanitize_display(stage),"choices":rows,"vercel_branch_scoped_excluded":true,"note":"Preview only. Vercel listing may include values; discovery discards them. Provider-facing names are not schema mappings."})
                )?
            );
        } else {
            show_discovery_choices(&choices, &mut std::io::stdout().lock())?;
            println!(
                "Run discover --stage {} --choose in a terminal to choose and confirm one scope.",
                sanitize_display(stage)
            );
        }
        return Ok(0);
    }
    discover_interactive(
        &choices,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
    )
    .await
}

async fn discover_interactive(
    choices: &[DiscoveryChoice],
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<i32> {
    let selected = choose_discovery(choices, input, output)?;
    let Some(index) = selected else {
        writeln!(output, "Discovery cancelled; no provider was contacted.")?;
        return Ok(0);
    };
    let choice = &choices[index];
    // Construct only after consent, using the exact base that was displayed
    // rather than looking it up again. No schema key aliases are applied here.
    let provider: Box<dyn secretweaver::providers::traits::SecretProvider> = match &choice.config {
        ProviderConfig::GitHubActions { repository, environment, token_env_var } => {
            let token = std::env::var(token_env_var.as_deref().unwrap_or("GITHUB_TOKEN"))
                .map_err(|_| anyhow::anyhow!("Discovery could not start; check credentials and configuration. No names were returned."))?;
            Box::new(providers::github_actions::GitHubActionsProvider::new(repository, environment.clone(), &token)
                .map_err(|_| anyhow::anyhow!("Discovery could not start; check credentials and configuration. No names were returned."))?
                .with_api_base(&choice.api_base))
        }
        ProviderConfig::Vercel { project_id, team_id, target, token_env_var } => {
            Box::new(providers::vercel::VercelProvider::new(project_id, team_id.clone(), target.clone(), token_env_var)
                .map_err(|_| anyhow::anyhow!("Discovery could not start; check credentials and configuration. No names were returned."))?
                .with_api_base(&choice.api_base))
        }
        _ => bail!("This provider cannot be used for discovery"),
    };
    let names = provider.discover_names(&choice.scope).await.map_err(|_| anyhow::anyhow!("Discovery is unknown: access denied, unavailable, incomplete or ambiguous metadata. No names were returned; check permissions and scope."))?;
    writeln!(
        output,
        "Provider-facing names for {} [{}] / {}:",
        choice.label, choice.id, choice.scope
    )?;
    for name in &names {
        writeln!(output, "  {}", sanitize_display(name))?;
    }
    writeln!(output, "{} names found. Values are not shown. This is not a schema mapping, a write plan, or proof of write permissions; no changes were made.", names.len())?;
    Ok(0)
}

// Inspect PATH without executing anything found there. This is only a hint:
// aliases, shell functions, Windows extensions, ACLs and filesystem races can
// make a shell resolve or execute a different command.
fn path_candidate(name: &str, path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let path = path?;
    std::env::split_paths(path).find_map(|directory| {
        let directory = if directory.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            directory
        };
        let candidate = directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let metadata = std::fs::metadata(&candidate).ok()?;
        if !metadata.is_file() {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return None;
            }
        }
        Some(candidate)
    })
}

fn environment_checks() -> Vec<(&'static str, &'static str, &'static str)> {
    let path = std::env::var_os("PATH");
    let path = path.as_deref();
    let executable = std::env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok());
    let candidate = path_candidate("secretweaver", path).and_then(|p| p.canonicalize().ok());
    let binary = match (executable, candidate) {
        (Some(current), Some(found)) if current == found => (
            "PATH",
            "pass",
            "The first executable candidate on PATH matches this binary; shell resolution can differ.",
        ),
        (Some(_), Some(_)) => (
            "PATH",
            "warning",
            "A different SecretWeaver binary appears first on PATH; check your installation and shell resolution.",
        ),
        _ => (
            "PATH",
            "warning",
            "Could not match this binary to a PATH candidate; check PATH or use its explicit path.",
        ),
    };
    let git = if path_candidate("git", path).is_some() {
        (
            "Git",
            "pass",
            "A Git executable candidate was found on PATH; it was not run.",
        )
    } else {
        (
            "Git",
            "warning",
            "No Git executable candidate was found on PATH; install Git if needed.",
        )
    };
    let rust = if path_candidate("rustc", path).is_some() {
        ("Rust/MSRV", "unknown", "A rustc candidate was found, but its version and MSRV were not checked. Run rustc --version if building from source; Rust 1.89 or later is required.")
    } else {
        ("Rust/MSRV", "unknown", "No rustc candidate was found on PATH; Rust 1.89 or later is needed only when building from source.")
    };
    vec![binary, git, rust]
}

// Advisory only: metadata is checked without opening the selected output, and
// all path components can change after inspection. `None` means unsafe or
// inaccessible; `Some(true)` means a regular file currently exists.
fn inspect_output_components(output: &Path) -> Option<bool> {
    use std::path::Component;
    if !matches!(output.components().next_back(), Some(Component::Normal(_)))
        || output
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    let mut probe = PathBuf::new();
    let components: Vec<_> = output.components().collect();
    let mut exists = false;
    for (index, component) in components.iter().enumerate() {
        probe.push(component.as_os_str());
        match std::fs::symlink_metadata(&probe) {
            Ok(md) if md.file_type().is_symlink() => return None,
            Ok(md) if index + 1 < components.len() && !md.is_dir() => return None,
            Ok(md) if index + 1 == components.len() && !md.is_file() => return None,
            Ok(_) if index + 1 == components.len() => exists = true,
            Ok(_) => {}
            Err(err)
                if index + 1 == components.len() && err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    Some(exists)
}

// No-write diagnostics, not authorization to write. Neither reads an existing
// output file or proves access; all identity/path checks can race.
fn example_output_checks(
    config: &str,
    schema: &secretweaver::schema::types::SecretWeaverSchema,
    output: &Path,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let invalid = || {
        vec![("example output path", "fail", "The selected example path is unsafe or its parent is missing/inaccessible; choose a direct path in an existing directory without symlinks or '..'.")]
    };
    let Some(exists) = inspect_output_components(output) else {
        return invalid();
    };
    let intended = match intended_path(output) {
        Ok(p) => p,
        Err(_) => return invalid(),
    };
    if same_destination(output, &intended, Path::new(config)) {
        return vec![(
            "example output path",
            "fail",
            "The selected example path matches the schema; choose another destination.",
        )];
    }
    let schema_dir = providers::schema_dir_of(Path::new(config));
    for stage in schema.stages.values() {
        for cfg in &stage.providers {
            if let ProviderConfig::EnvFile { path, .. } =
                providers::resolve_against_schema_dir(&schema_dir, cfg)
            {
                if same_destination(output, &intended, Path::new(&path)) {
                    return vec![("example output path", "fail", "The selected example path matches a configured secret file; choose another destination.")];
                }
            }
        }
    }
    let path_check = if exists {
        ("example output path", "warning", "The selected example file exists. Default creation refuses it; review --existing choices and contents before changing it.")
    } else {
        ("example output path", "pass", "The selected example path is currently absent and does not match a known protected path. This is not a write authorization.")
    };
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    vec![path_check, example_output_access(parent)]
}

fn import_output_checks(
    config: &str,
    output: &Path,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let invalid = || {
        vec![("import output path", "fail", "The selected import path is unsafe or its parent is missing/inaccessible; choose a direct path in an existing directory without symlinks or '..'.")]
    };
    let Some(exists) = inspect_output_components(output) else {
        return invalid();
    };
    let intended = match intended_path(output) {
        Ok(path) => path,
        Err(_) => return invalid(),
    };
    if same_destination(output, &intended, Path::new(config)) {
        return vec![(
            "import output path",
            "fail",
            "The selected import path matches the schema; choose a separate dotenv destination.",
        )];
    }
    let path_check = if exists {
        #[cfg(unix)]
        {
            ("import output path", "warning", "The import destination exists. Preview its conflicts before writing; identity and concurrent changes remain risks.")
        }
        #[cfg(not(unix))]
        {
            ("import output path", "warning", "Existing-file import changes are preview-only on this platform; hard-link identity is not verified.")
        }
    } else {
        ("import output path", "pass", "The import destination is currently absent and does not match the known schema path. This is not a write authorization.")
    };
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let (_, status, message) = example_output_access(parent);
    vec![path_check, ("import output access", status, message)]
}

#[cfg(unix)]
fn example_output_access(parent: &Path) -> (&'static str, &'static str, &'static str) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(parent.as_os_str().as_bytes()) else {
        return (
            "example output access",
            "unknown",
            "Cannot check output-directory access; try a preview and inspect permissions.",
        );
    };
    // No file is created. AT_EACCESS checks effective credentials rather than
    // the real UID. This is advisory and says nothing about subsequent races,
    // filesystem availability, quotas, or whether a replacement is safe.
    let result = unsafe {
        libc::faccessat(
            libc::AT_FDCWD,
            path.as_ptr(),
            libc::W_OK | libc::X_OK,
            libc::AT_EACCESS,
        )
    };
    if result == 0 {
        ("example output access", "pass", "The OS currently permits directory write and search access; no file was created. Filesystem restrictions or later changes can still prevent writing.")
    } else if std::io::Error::last_os_error().kind() == std::io::ErrorKind::PermissionDenied {
        ("example output access", "fail", "The OS denied directory write/search access; choose another directory or inspect permissions.")
    } else {
        ("example output access", "unknown", "Could not verify directory write/search access; inspect permissions and filesystem availability.")
    }
}

#[cfg(not(unix))]
fn example_output_access(_: &Path) -> (&'static str, &'static str, &'static str) {
    (
        "example output access",
        "unknown",
        "Directory writability is not verified on this platform; inspect access and use a preview.",
    )
}

pub(crate) async fn doctor(
    config: &str,
    stage: &str,
    format: &OutputFormat,
    check_remotes: bool,
    example_output: Option<&Path>,
    import_output: Option<&Path>,
) -> Result<i32> {
    if matches!(format, OutputFormat::GithubActions) {
        bail!("doctor supports human and json output");
    }
    // Deliberately use static messages: malformed schemas and provider errors
    // may contain literal values or credentials, which must not be echoed.
    let mut checks = environment_checks();
    let mut targets: Vec<serde_json::Value> = Vec::new();
    let mut remote_checks: Vec<serde_json::Value> = Vec::new();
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
            if let Some(output) = example_output {
                let output_checks = example_output_checks(config, &schema, output);
                failed |= output_checks.iter().any(|(_, status, _)| *status == "fail");
                checks.extend(output_checks);
            }
            if let Some(output) = import_output {
                let output_checks = import_output_checks(config, output);
                failed |= output_checks.iter().any(|(_, status, _)| *status == "fail");
                checks.extend(output_checks);
            }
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
                    // First collect every target; the local report is a preview
                    // of what an explicitly opted-in remote check will touch.
                    for owner in resolver::inheritance_chain(&schema, stage)? {
                        for (index, cfg) in schema.stages[&owner].providers.iter().enumerate() {
                            let id = format!("{}:{}", sanitize_display(&owner), index + 1);
                            let label = provider_label(cfg);
                            targets.push(serde_json::json!({"id":id,"provider":label}));
                        }
                    }
                    if check_remotes {
                        for owner in resolver::inheritance_chain(&schema, stage)? {
                            for (index, cfg) in schema.stages[&owner].providers.iter().enumerate() {
                                if !matches!(
                                    cfg,
                                    ProviderConfig::GitHubActions { .. }
                                        | ProviderConfig::Vercel { .. }
                                ) {
                                    continue;
                                }
                                let id = format!("{}:{}", sanitize_display(&owner), index + 1);
                                let label = provider_label(cfg);
                                eprintln!("Read-only connectivity check: {} [{}]", label, id);
                                let resolved =
                                    providers::resolve_against_schema_dir(&schema_dir, cfg);
                                let result =
                                    match providers::create_provider(&resolved, &schema.secrets) {
                                        Ok(provider) => provider.health_check().await.is_ok(),
                                        Err(_) => false,
                                    };
                                if !result {
                                    failed = true;
                                }
                                remote_checks.push(serde_json::json!({"id":id,"provider":label,"status":if result { "reachable" } else { "unknown" }, "detail":if result { "Project/repository was reachable; secret read and write permissions remain unknown." } else { "Connectivity or authentication could not be verified; check credentials and target." }}));
                            }
                        }
                    }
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
                            ProviderConfig::GitHubActions { .. } => checks.push(("GitHub Actions", "unknown", "Secret permissions are not verified. GitHub exposes secret names but not values.")),
                            ProviderConfig::Vercel { .. } => checks.push(("Vercel", "unknown", "Secret permissions are not verified. Some Vercel secret values may be withheld.")),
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
            serde_json::to_string_pretty(
                &serde_json::json!({"passed":!failed,"checks":rows,"configured_providers":targets,"remote_checks":remote_checks})
            )?
        );
    } else {
        println!("Setup diagnostics:");
        for (name, status, detail) in checks {
            println!("[{status}] {name}: {detail}");
        }
        for target in &targets {
            println!(
                "  provider {}: {}",
                target["id"].as_str().unwrap_or("?"),
                target["provider"].as_str().unwrap_or("?")
            );
        }
        if check_remotes {
            for result in &remote_checks {
                println!(
                    "  remote {} [{}]: {}",
                    result["id"].as_str().unwrap_or("?"),
                    result["status"].as_str().unwrap_or("unknown"),
                    result["detail"].as_str().unwrap_or("unknown")
                );
            }
            if remote_checks.is_empty() {
                println!("No supported remote providers were configured for this stage.");
            }
        } else {
            println!("Remote connectivity was not checked; pass --check-remotes to opt in to all listed remote targets.");
        }
        println!("Secret read/write permissions and value equality were not checked.");
    }
    Ok(if failed { 1 } else { 0 })
}

#[cfg(test)]
mod guided_tests {
    use super::*;
    use std::io::Cursor;

    const MIGRATION_SCHEMA: &str = r#"
version: "1"
project: {name: test}
stages:
  base:
    providers:
      - {type: env_file, path: .env.local}
      - {type: github_actions, repository: owner/repo}
  child:
    inherits_from: base
secrets:
  FIRST: {required: [base], default: {base: synthetic-private-value}}
  SECOND: {optional: [child]}
"#;

    #[test]
    fn guided_migration_narrows_and_keeps_inherited_routes_without_values() {
        let mut plan = secretweaver::schema::migration::propose(MIGRATION_SCHEMA).unwrap();
        // FIRST and SECOND for base, then FIRST and SECOND for child.
        // Invalid duplicate is retried; selected IDs retain base-first ordering.
        let mut input = Cursor::new("1,1\n2,1\nnone\n2\n\n");
        let mut output = Vec::new();
        choose_migration_destinations(&mut plan, &mut input, &mut output).unwrap();
        assert_eq!(
            plan.stages()["base"].routes()["FIRST"],
            ["provider-1", "provider-2"]
        );
        assert!(plan.stages()["base"].routes()["SECOND"].is_empty());
        assert_eq!(plan.stages()["child"].routes()["FIRST"], ["provider-2"]);
        assert_eq!(
            plan.stages()["child"].routes()["SECOND"],
            ["provider-1", "provider-2"]
        );
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("Invalid selection"));
        assert!(output.contains("not saved"));
        assert!(output.contains("owner/repo"));
        assert!(!output.contains("synthetic-private-value"));
    }

    #[test]
    fn guided_migration_cancel_and_eof_fail_without_exposing_input() {
        for answers in ["q\n", "1\n", "synthetic-private-value\nq\n"] {
            let mut plan = secretweaver::schema::migration::propose(MIGRATION_SCHEMA).unwrap();
            let mut output = Vec::new();
            let err =
                choose_migration_destinations(&mut plan, &mut Cursor::new(answers), &mut output)
                    .unwrap_err();
            assert!(!err.to_string().contains("synthetic-private-value"));
            assert!(!String::from_utf8(output)
                .unwrap()
                .contains("synthetic-private-value"));
        }
    }

    #[test]
    fn discovery_selection_requires_a_number_and_explicit_confirmation() {
        let choices = vec![DiscoveryChoice {
            id: "base:1".into(),
            label: "GitHub repository owner/repo".into(),
            scope: "repository".into(),
            api_base: "https://api.github.com".into(),
            config: ProviderConfig::GitHubActions {
                repository: "owner/repo".into(),
                environment: None,
                token_env_var: None,
            },
        }];
        for input in ["\n", "q\n", "1\nn\n", "1\n\n"] {
            let mut output = Vec::new();
            assert_eq!(
                choose_discovery(&choices, &mut Cursor::new(input), &mut output).unwrap(),
                None
            );
            assert!(String::from_utf8(output)
                .unwrap()
                .contains("no provider has been contacted"));
        }
        let mut output = Vec::new();
        assert_eq!(
            choose_discovery(&choices, &mut Cursor::new("0\n2\n1\nyes\n"), &mut output).unwrap(),
            Some(0)
        );
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("GitHub repository owner/repo [base:1] / scope repository / API base https://api.github.com"));
        assert!(output.contains("Choose a number"));
        assert!(choose_discovery(&choices, &mut Cursor::new("1\n"), &mut Vec::new()).is_err());
        let long_answer = "synthetic-private".repeat(600);
        let mut output = Vec::new();
        let error =
            choose_discovery(&choices, &mut Cursor::new(long_answer), &mut output).unwrap_err();
        assert!(error.to_string().contains("8 KiB"));
        assert!(!error.to_string().contains("synthetic-private"));
        assert!(!String::from_utf8(output)
            .unwrap()
            .contains("synthetic-private"));
    }

    #[tokio::test]
    async fn discovery_contacts_only_after_consent_and_discards_response_values() {
        use wiremock::{
            matchers::{method, path},
            Mock, MockServer, ResponseTemplate,
        };
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v10/projects/project/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"envs":[
                {"id":"1","key":"FOUND","target":["production"],"value":"synthetic-private-value"},
                {"id":"2","key":"OTHER","target":["preview"],"value":"another-private-value"}
            ]}))).mount(&server).await;
        std::env::set_var("TEST_GUIDED_DISCOVERY_TOKEN", "synthetic-token");
        let choices = vec![DiscoveryChoice {
            id: "base:1".into(),
            label: "Vercel project project / team team".into(),
            scope: "production".into(),
            api_base: server.uri(),
            config: ProviderConfig::Vercel {
                project_id: "project".into(),
                team_id: Some("team".into()),
                target: vec!["production".into(), "preview".into()],
                token_env_var: "TEST_GUIDED_DISCOVERY_TOKEN".into(),
            },
        }];
        for answers in ["\n", "1\nno\n"] {
            let mut output = Vec::new();
            assert_eq!(
                discover_interactive(&choices, &mut Cursor::new(answers), &mut output)
                    .await
                    .unwrap(),
                0
            );
            assert!(server.received_requests().await.unwrap().is_empty());
        }
        let mut output = Vec::new();
        assert_eq!(
            discover_interactive(&choices, &mut Cursor::new("1\nyes\n"), &mut output)
                .await
                .unwrap(),
            0
        );
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("project-wide environment-variable listing"));
        assert!(text.contains("FOUND"));
        assert!(!text.contains("OTHER"));
        assert!(!text.contains("synthetic-private-value"));
        assert!(!text.contains("another-private-value"));
        assert!(!text.contains("synthetic-token"));
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method.as_str(), "GET");
        let denied = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/project/env"))
            .respond_with(ResponseTemplate::new(403).set_body_string("synthetic-private-error"))
            .mount(&denied)
            .await;
        let mut denied_choices = choices;
        denied_choices[0].api_base = denied.uri();
        let mut output = Vec::new();
        let err = discover_interactive(&denied_choices, &mut Cursor::new("1\ny\n"), &mut output)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("unknown"));
        assert!(!err.to_string().contains("synthetic-private-error"));
        assert!(!String::from_utf8(output)
            .unwrap()
            .contains("synthetic-private-error"));
        assert_eq!(denied.received_requests().await.unwrap().len(), 1);
        std::env::remove_var("TEST_GUIDED_DISCOVERY_TOKEN");
    }

    #[test]
    fn local_setup_reads_only_selected_files_and_never_copies_values() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("secretweaver.yaml");
        std::fs::write(
            dir.path().join(".env.local"),
            "API_KEY=the-real-value\nexport FLAG=ok\n",
        )
        .unwrap();
        // Project, stages, path/inspect, extras, then include/required/optional/format per key.
        let answers = [
            "demo", "local", "", "y", "", "", "local", "", "", "", "", "", "", "y",
        ]
        .join("\n")
            + "\n";
        let mut input = Cursor::new(answers);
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
    fn local_setup_allows_explicit_optional_stages_and_format_without_values() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("secretweaver.yaml");
        std::fs::write(
            dir.path().join(".env.local"),
            "API_KEY=synthetic-private-value\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join(".env.preview"),
            "API_KEY=other-private-value\n",
        )
        .unwrap();
        let answers = [
            "demo",
            "local,preview",
            "",
            "y",
            "",
            "y",
            "",
            "",
            "local",
            "preview",
            "url",
            "y",
        ]
        .join("\n")
            + "\n";
        let mut output = Vec::new();
        assert_eq!(
            guided_init(
                config.to_str().unwrap(),
                &mut Cursor::new(answers),
                &mut output
            )
            .unwrap(),
            0
        );
        let yaml = std::fs::read_to_string(&config).unwrap();
        let schema = parser::parse_schema(&yaml).unwrap();
        assert_eq!(schema.secrets["API_KEY"].required, ["local"]);
        assert_eq!(schema.secrets["API_KEY"].optional, ["preview"]);
        assert_eq!(
            schema.secrets["API_KEY"].format,
            secretweaver::schema::types::SecretFormat::Url
        );
        for text in [&yaml, &String::from_utf8(output).unwrap()] {
            assert!(!text.contains("synthetic-private-value"));
            assert!(!text.contains("other-private-value"));
        }
    }

    #[test]
    fn manual_names_can_exclude_optional_stages_and_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("secretweaver.yaml");
        // Names are sorted; exclude FIRST and include SECOND with no optional stages.
        let answers = [
            "",
            "",
            "",
            "n",
            "FIRST,SECOND",
            "n",
            "",
            "",
            "-",
            "integer",
            "y",
        ]
        .join("\n")
            + "\n";
        let mut output = Vec::new();
        assert_eq!(
            guided_init(
                config.to_str().unwrap(),
                &mut Cursor::new(answers),
                &mut output
            )
            .unwrap(),
            0
        );
        let schema = parser::load_schema(&config).unwrap();
        assert!(!schema.secrets.contains_key("FIRST"));
        assert!(schema.secrets["SECOND"].required.is_empty());
        assert!(schema.secrets["SECOND"].optional.is_empty());
        assert_eq!(
            schema.secrets["SECOND"].format,
            secretweaver::schema::types::SecretFormat::Integer
        );
        assert!(!dir.path().join(".env.local").exists());
    }

    #[test]
    fn each_offered_format_is_persisted_without_inference() {
        use secretweaver::schema::types::SecretFormat;
        for (answer, expected) in [
            ("", SecretFormat::String),
            ("string", SecretFormat::String),
            ("url", SecretFormat::Url),
            ("boolean", SecretFormat::Boolean),
            ("integer", SecretFormat::Integer),
            ("json", SecretFormat::Json),
            ("base64", SecretFormat::Base64),
            ("hex", SecretFormat::Hex),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let config = dir.path().join("secretweaver.yaml");
            let answers = ["", "", "", "n", "KEY", "", "", "", answer, "y"].join("\n") + "\n";
            assert_eq!(
                guided_init(
                    config.to_str().unwrap(),
                    &mut Cursor::new(answers),
                    &mut Vec::new()
                )
                .unwrap(),
                0
            );
            assert_eq!(
                parser::load_schema(&config).unwrap().secrets["KEY"].format,
                expected
            );
        }
    }

    #[test]
    fn invalid_choices_and_eof_refuse_without_creating_files_or_echoing_answer() {
        let cases = [
            vec!["", "", "", "n", "KEY", "", "missing"],
            vec!["", "", "", "n", "KEY", "", "local", "local"],
            vec!["", "", "", "n", "KEY", "", "", "local,local"],
            vec!["", "", "", "n", "KEY", "", "", "missing"],
            vec!["", "", "", "n", "KEY", "", "", ",,"],
            vec![
                "",
                "",
                "",
                "n",
                "KEY",
                "",
                "",
                "",
                "synthetic-private-answer",
            ],
            vec!["", "", "", "n", "KEY", "", "", ""], // EOF at format
        ];
        for case in cases {
            let dir = tempfile::tempdir().unwrap();
            let config = dir.path().join("secretweaver.yaml");
            let answers = case.join("\n") + "\n";
            let mut output = Vec::new();
            let error = guided_init(
                config.to_str().unwrap(),
                &mut Cursor::new(answers),
                &mut output,
            )
            .unwrap_err();
            assert!(!format!("{error:#}").contains("synthetic-private-answer"));
            assert!(!String::from_utf8(output)
                .unwrap()
                .contains("synthetic-private-answer"));
            assert!(!config.exists());
            assert!(!dir.path().join(".env.local").exists());
        }
    }

    #[test]
    fn setup_limits_long_answers_and_too_many_discovered_names() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("secretweaver.yaml");
        let oversized = format!("{}\n", "synthetic-private".repeat(600));
        let mut output = Vec::new();
        let error = guided_init(
            config.to_str().unwrap(),
            &mut Cursor::new(oversized),
            &mut output,
        )
        .unwrap_err();
        assert!(error.to_string().contains("8 KiB"));
        assert!(!error.to_string().contains("synthetic-private"));
        assert!(!String::from_utf8(output)
            .unwrap()
            .contains("synthetic-private"));
        let values: String = (0..4_097)
            .map(|n| format!("KEY_{n}=synthetic-private\n"))
            .collect();
        std::fs::write(dir.path().join(".env.local"), values).unwrap();
        let error = guided_init(
            config.to_str().unwrap(),
            &mut Cursor::new("\n\n\ny\n"),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("4096"));
        assert!(!error.to_string().contains("synthetic-private"));
        assert!(!config.exists());
    }

    #[test]
    fn setup_refuses_too_many_stages_and_overlong_names() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("secretweaver.yaml");
        let stages = (0..129)
            .map(|i| format!("s{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let error = guided_init(
            config.to_str().unwrap(),
            &mut Cursor::new(format!("\n{stages}\n")),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("128 stages"));
        let long_name = "A".repeat(257);
        let answers = format!("\n\n\nn\n{long_name}\n");
        let error = guided_init(
            config.to_str().unwrap(),
            &mut Cursor::new(answers),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("256 bytes"));
        assert!(!error.to_string().contains(&long_name));
        assert!(!config.exists());
        assert!(!dir.path().join(".env.local").exists());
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
