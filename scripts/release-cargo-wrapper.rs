// cargo-dist 0.22.0 does not pass --locked to Cargo. This wrapper is used only
// by scripts/build-release-artifacts.sh, not by ordinary development builds.
// It records evidence only after the real Cargo build succeeds.
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::OpenOptions;
use std::io::Write;
use std::process::{self, Command};

fn run() -> Result<i32, String> {
    let cargo = env::var_os("SW_REAL_CARGO").ok_or("SW_REAL_CARGO is missing")?;
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let is_build = args.first().map(|x| x == OsStr::new("build")).unwrap_or(false);
    if !is_build {
        let status = Command::new(cargo).args(&args).status().map_err(|e| e.to_string())?;
        return Ok(status.code().unwrap_or(1));
    }

    let evidence = env::var_os("SW_BUILD_EVIDENCE").ok_or("SW_BUILD_EVIDENCE is missing")?;
    let mut marker = evidence.clone();
    marker.push(".started");
    if OpenOptions::new().write(true).create_new(true).open(marker).is_err() {
        // cargo-dist 0.22.0 is expected to run exactly one local Cargo build
        // per matrix job. Never allow a previous successful build to hide a
        // later unexpected build (including one that fails).
        let _ = std::fs::remove_file(&evidence);
        return Err("multiple Cargo build invocations or missing build marker".into());
    }
    let target = env::var("SW_EXPECTED_TARGET").map_err(|_| "SW_EXPECTED_TARGET is missing")?;
    let expected_flags = match target.as_str() {
        "x86_64-unknown-linux-musl" | "aarch64-unknown-linux-musl" =>
            " -Ctarget-feature=+crt-static -Clink-self-contained=yes",
        "x86_64-pc-windows-msvc" => " -Ctarget-feature=+crt-static",
        "x86_64-apple-darwin" | "aarch64-apple-darwin" => "",
        _ => return Err("unsupported release target".into()),
    };
    let values = |name: &str| -> Vec<&OsStr> {
        args.windows(2).filter(|p| p[0] == OsStr::new(name)).map(|p| p[1].as_os_str()).collect()
    };
    if values("--target") != vec![OsStr::new(&target)] || values("--profile") != vec![OsStr::new("dist")] {
        return Err("unexpected Cargo target or profile".into());
    }
    if env::var_os("CARGO_ENCODED_RUSTFLAGS").is_some() {
        return Err("CARGO_ENCODED_RUSTFLAGS must be unset".into());
    }
    if env::var("RUSTFLAGS").map_err(|_| "cargo-dist did not set RUSTFLAGS")? != expected_flags {
        return Err("cargo-dist supplied unexpected RUSTFLAGS".into());
    }
    let expected_lock = env::var("SW_LOCK_OID").map_err(|_| "SW_LOCK_OID is missing")?;
    let check_lock = || -> Result<(), String> {
        let output = Command::new("git").args(["hash-object", "Cargo.lock"]).output().map_err(|e| e.to_string())?;
        if !output.status.success() || String::from_utf8_lossy(&output.stdout).trim() != expected_lock {
            return Err("Cargo.lock differs from the checked-out commit".into());
        }
        Ok(())
    };
    check_lock()?;
    let status = Command::new(cargo).args(&args).arg("--locked").status().map_err(|e| e.to_string())?;
    if !status.success() {
        return Ok(status.code().unwrap_or(1));
    }
    check_lock()?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(evidence).map_err(|e| e.to_string())?;
    write!(file, "cargo-build-locked=true\ncargo-profile=dist\neffective-rustflags={}\n", expected_flags.trim_start()).map_err(|e| e.to_string())?;
    Ok(0)
}

fn main() {
    match run() {
        Ok(code) => process::exit(code),
        Err(error) => {
            eprintln!("release cargo wrapper: {error}");
            process::exit(1);
        }
    }
}
