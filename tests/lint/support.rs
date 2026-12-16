use std::{
    fmt::Write,
    ops::Deref,
    process,
};

use pathkit::{
    Path,
    path,
    sync_fs_ops::SyncFsOps,
};
use tempfile::TempDir;

pub(crate) const LINTS: &[&str] = &[
    "kiki_qualified_apis",
    "kiki_import_module_order",
    "kiki_statement_padding",
];

// HIR-only rules, kept out of the source-text pass tests that iterate `LINTS`.
const HIR_LINTS: &[&str] = &[
    "kiki_drop_must_use",
    "kiki_let_underscore_guard",
    "kiki_no_sleep_in_tests",
];

pub(crate) const ANYHOW: &str = "anyhow=\"=1.0.104\"";

pub(crate) struct Fixture {
    root: Path,
    _temp: TempDir,
}

impl Deref for Fixture {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.root
    }
}

pub(crate) fn fixture(source: &str) -> anyhow::Result<Fixture> {
    fixture_with(source, &[])
}

pub(crate) fn fixture_with(source: &str, files: &[(&str, &str)]) -> anyhow::Result<Fixture> {
    let temp = tempfile::Builder::new().prefix("lint-fixture-").tempdir()?;
    let directory = Fixture {
        root: path!(temp.path()),
        _temp: temp,
    };

    // Unique package names keep Cargo fingerprints distinct in the shared fixture target.
    let name = directory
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

fn cargo(directory: &Path) -> process::Command {
    let mut command = process::Command::new("cargo");
    let target = path!(env!("CARGO_MANIFEST_DIR")) / "target" / "dylint-fixtures";
    // Fixtures live outside the repository; inherit its toolchain explicitly.
    command
        .current_dir(directory)
        .env("RUSTUP_TOOLCHAIN", env!("RUSTUP_TOOLCHAIN"))
        // Avoid contending with the outer test build's Cargo lock.
        .env("CARGO_TARGET_DIR", target);

    command
}

pub(crate) fn behavior(directory: &Path) -> anyhow::Result<()> {
    let output = cargo(directory)
        .args(["test", "--lib", "--message-format=short", "--quiet"])
        .output()?;

    assert!(output.status.success(), "{output:?}");
    Ok(())
}

pub(crate) fn run(directory: &Path, fix: bool, lint: &str) -> anyhow::Result<process::Output> {
    run_lints(directory, fix, &[lint])
}

pub(crate) fn run_lints(directory: &Path, fix: bool, lints: &[&str]) -> anyhow::Result<process::Output> {
    run_with_args(directory, fix, lints, &["--lib"])
}

pub(crate) fn run_with_args(
    directory: &Path,
    fix: bool,
    lints: &[&str],
    targets: &[&str],
) -> anyhow::Result<process::Output> {
    let mut command = cargo(directory);
    let mut flags = String::from("-A unused");
    for lint in LINTS.iter().chain(HIR_LINTS) {
        write!(flags, " -A {lint}")?;
    }

    for lint in lints {
        write!(flags, " -W {lint}")?;
    }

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

pub(crate) fn messages(output: &process::Output) -> impl Iterator<Item = serde_json::Value> {
    output
        .stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<serde_json::Value>(line).ok())
        .filter_map(|mut event| (event["reason"] == "compiler-message").then(|| event["message"].take()))
}

pub(crate) fn diagnostics<'a>(
    output: &'a process::Output,
    lint: &'a str,
) -> impl Iterator<Item = serde_json::Value> + 'a {
    messages(output).filter(move |message| message["code"]["code"] == lint)
}

pub(crate) fn has_lint(output: &process::Output, lint: &str) -> bool {
    diagnostics(output, lint).next().is_some()
}

pub(crate) fn primary_span(message: &serde_json::Value) -> &serde_json::Value {
    message["spans"]
        .as_array()
        .expect("diagnostic spans")
        .iter()
        .find(|span| span["is_primary"] == true)
        .expect("primary diagnostic span")
}

pub(crate) fn diagnostic_lines(output: &process::Output, lint: &str) -> Vec<u64> {
    let mut lines: Vec<_> = diagnostics(output, lint)
        .map(|message| primary_span(&message)["line_start"].as_u64().expect("source line"))
        .collect();

    lines.sort_unstable();
    lines
}

pub(crate) fn suggestions(message: &serde_json::Value) -> impl Iterator<Item = &serde_json::Value> {
    message["children"]
        .as_array()
        .expect("diagnostic children")
        .iter()
        .flat_map(|child| child["spans"].as_array().expect("diagnostic spans"))
        .filter(|span| span["suggested_replacement"].is_string())
}

pub(crate) fn source(directory: &Path) -> anyhow::Result<String> {
    read(directory, "src/lib.rs")
}

pub(crate) fn read(directory: &Path, relative: &str) -> anyhow::Result<String> {
    Ok((directory / relative).read_to_string_sync()?)
}

pub(crate) fn write(directory: &Path, relative: &str, content: &str) -> anyhow::Result<()> {
    let file = directory / relative;
    file.create_parent_dir_all_sync()?;
    file.write_sync(content)?;
    Ok(())
}

pub(crate) fn dependency(directory: &Path, entries: &str) -> anyhow::Result<()> {
    let manifest = read(directory, "Cargo.toml")?;
    write(
        directory,
        "Cargo.toml",
        &format!("{manifest}\n[dependencies]\n{entries}\n"),
    )
}
