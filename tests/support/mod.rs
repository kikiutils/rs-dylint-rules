// Each integration test binary uses a subset of these shared fixture helpers.
#![allow(dead_code)]

use std::process;

use pathkit::{
    SyncFsOps,
    path,
};
use tempfile::TempDir;

pub(crate) const LINTS: &[&str] = &[
    "kiki_qualified_apis",
    "kiki_import_module_order",
    "kiki_statement_padding",
];

// Pinned so fixture builds stay reproducible.
pub(crate) const ANYHOW_VERSION: &str = "=1.0.104";

pub(crate) fn fixture(source: &str) -> anyhow::Result<TempDir> {
    fixture_with(source, &[])
}

// Creates a fixture crate with `src/lib.rs` plus extra files relative to the crate root.
pub(crate) fn fixture_with(source: &str, files: &[(&str, &str)]) -> anyhow::Result<TempDir> {
    let directory = tempfile::Builder::new().prefix("lint-fixture-").tempdir()?;
    // Fixtures share one target dir, and Cargo keys fingerprints and artifacts by package name
    // rather than fixture path; a shared name lets another fixture's newer build make this
    // fixture's lint run look fresh.
    let name = directory
        .path()
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();

    write(
        &directory,
        "Cargo.toml",
        &format!("[package]\nname=\"{name}\"\nversion=\"0.1.0\"\nedition=\"2024\"\n[workspace]\n"),
    )?;

    write(&directory, "src/lib.rs", source)?;
    for (relative, content) in files {
        write(&directory, relative, content)?;
    }

    Ok(directory)
}

pub(crate) fn cargo(directory: &TempDir) -> process::Command {
    let mut command = process::Command::new("cargo");
    let target = path!(env!("CARGO_MANIFEST_DIR")) / "target" / "dylint-fixtures";
    // Fixtures live outside the repository; inherit its toolchain explicitly.
    command
        .current_dir(directory.path())
        .env("RUSTUP_TOOLCHAIN", env!("RUSTUP_TOOLCHAIN"))
        // Reuse dependency artifacts without sharing the outer test build's lock.
        .env("CARGO_TARGET_DIR", target.as_os_str());

    command
}

pub(crate) fn behavior(directory: &TempDir) -> anyhow::Result<()> {
    let output = cargo(directory)
        .args(["test", "--lib", "--message-format=short", "--quiet"])
        .output()?;

    assert!(output.status.success(), "{output:?}");
    Ok(())
}

pub(crate) fn run(directory: &TempDir, fix: bool, lint: &str) -> anyhow::Result<process::Output> {
    run_lints(directory, fix, &[lint])
}

pub(crate) fn run_lints(directory: &TempDir, fix: bool, lints: &[&str]) -> anyhow::Result<process::Output> {
    run_with_args(directory, fix, lints, &["--lib"])
}

pub(crate) fn run_with_args(
    directory: &TempDir,
    fix: bool,
    lints: &[&str],
    targets: &[&str],
) -> anyhow::Result<process::Output> {
    let mut command = cargo(directory);
    let flags = std::iter::once("-A unused".to_owned())
        .chain(LINTS.iter().map(|lint| format!("-A {lint}")))
        .chain(lints.iter().map(|lint| format!("-W {lint}")))
        .collect::<Vec<_>>()
        .join(" ");

    command.env("DYLINT_RUSTFLAGS", flags).args([
        "dylint",
        "--path",
        env!("CARGO_MANIFEST_DIR"),
        "--fail-on-no-libraries",
    ]);

    if fix {
        command.arg("--fix");
    }

    command
        .arg("--")
        .args(targets)
        .args(["--message-format=json", "--quiet"]);

    if fix {
        command.args(["--allow-no-vcs", "--allow-dirty"]);
    }

    Ok(command.output()?)
}

pub(crate) fn messages(output: &process::Output) -> Vec<serde_json::Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|message| message["reason"] == "compiler-message")
        .collect()
}

pub(crate) fn diagnostics(output: &process::Output, lint: &str) -> Vec<serde_json::Value> {
    messages(output)
        .into_iter()
        .filter(|message| message["message"]["code"]["code"] == lint)
        .collect()
}

pub(crate) fn has_lint(output: &process::Output, lint: &str) -> bool {
    !diagnostics(output, lint).is_empty()
}

pub(crate) fn source(directory: &TempDir) -> anyhow::Result<String> {
    read(directory, "src/lib.rs")
}

pub(crate) fn read(directory: &TempDir, relative: &str) -> anyhow::Result<String> {
    Ok((path!(directory.path()) / relative).read_to_string_sync()?)
}

pub(crate) fn write(directory: &TempDir, relative: &str, content: &str) -> anyhow::Result<()> {
    let file = path!(directory.path()) / relative;
    if let Some(parent) = file.parent() {
        parent.create_dir_all_sync()?;
    }

    file.write_sync(content)?;
    Ok(())
}

// Appends raw TOML sections to the fixture manifest.
pub(crate) fn manifest(directory: &TempDir, toml: &str) -> anyhow::Result<()> {
    let manifest = read(directory, "Cargo.toml")?;
    write(directory, "Cargo.toml", &format!("{manifest}\n{toml}\n"))
}

pub(crate) fn dependency(directory: &TempDir, entries: &str) -> anyhow::Result<()> {
    manifest(directory, &format!("[dependencies]\n{entries}"))
}

pub(crate) fn anyhow(directory: &TempDir) -> anyhow::Result<()> {
    dependency(directory, &format!("anyhow=\"{ANYHOW_VERSION}\""))
}
