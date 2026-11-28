use tempfile::TempDir;

use crate::support;

const LINT: &str = "kiki_qualified_apis";
const SERDE: &str = "serde={version=\"=1.0.229\",features=[\"derive\"]}";
const SERDE_JSON: &str = "serde_json=\"=1.0.154\"";
const TOKIO: &str = "tokio={version=\"=1.54.1\",features=[\"rt\",\"sync\"]}";

fn anyhow() -> String {
    format!("anyhow=\"{}\"", support::ANYHOW_VERSION)
}

fn fixture(source: &str, dependencies: &[&str]) -> anyhow::Result<TempDir> {
    let directory = support::fixture(source)?;
    if !dependencies.is_empty() {
        support::dependency(&directory, &dependencies.join("\n"))?;
    }

    Ok(directory)
}

fn diagnostics(directory: &TempDir) -> anyhow::Result<usize> {
    let output = support::run(directory, false, LINT)?;
    assert!(output.status.success(), "{output:?}");
    Ok(support::diagnostics(&output, LINT).len())
}

// Asserts the expected number of diagnostics, then returns the fixed source once it is clean.
fn fixed(source: &str, dependencies: &[&str], expected: usize) -> anyhow::Result<String> {
    let directory = fixture(source, dependencies)?;
    assert_eq!(diagnostics(&directory)?, expected, "{source}");
    let output = support::run(&directory, true, LINT)?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(diagnostics(&directory)?, 0, "{}", support::source(&directory)?);
    support::source(&directory)
}

fn diagnosed_without_fix(source: &str, dependencies: &[&str]) -> anyhow::Result<()> {
    let directory = fixture(source, dependencies)?;
    assert!(diagnostics(&directory)? > 0, "{source}");
    let output = support::run(&directory, true, LINT)?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(support::source(&directory)?, source);
    Ok(())
}

#[test]
fn namespaced_and_full_spellings_are_accepted() -> anyhow::Result<()> {
    let source = r"use std::{fmt, io, process};
pub fn spellings(_: io::Error, _: std::io::ErrorKind, _: ::std::fmt::Error, _: std::sync::Mutex<u8>) -> fmt::Result {
    let _ = (process::id(), std::process::id(), std::mem::take(&mut 0), std::sync::mpsc::Sender::<u8>::clone);
    drop(size_of::<u8>());
    Ok(())
}
";

    let directory = fixture(source, &[])?;
    assert_eq!(diagnostics(&directory)?, 0);
    Ok(())
}

#[test]
fn bare_names_and_aliases_become_full_paths_without_touching_imports() -> anyhow::Result<()> {
    let source = r"use std::io::{Error, ErrorKind};
use std::mem::take;
use std::process as proc;
use std::sync::{Mutex, mpsc};
pub fn values(lock: &Mutex<Vec<u8>>) -> Error {
    let _ = take(&mut *lock.lock().unwrap());
    let _ = (proc::id(), mpsc::channel::<u8>());
    Error::from(ErrorKind::NotFound)
}
";

    assert_eq!(
        fixed(source, &[], 7)?,
        r"use std::io::{Error, ErrorKind};
use std::mem::take;
use std::process as proc;
use std::sync::{Mutex, mpsc};
pub fn values(lock: &std::sync::Mutex<Vec<u8>>) -> std::io::Error {
    let _ = std::mem::take(&mut *lock.lock().unwrap());
    let _ = (std::process::id(), std::sync::mpsc::channel::<u8>());
    std::io::Error::from(std::io::ErrorKind::NotFound)
}
"
    );

    Ok(())
}

#[test]
fn standard_and_imported_results_become_anyhow_result() -> anyhow::Result<()> {
    let source = r#"pub fn parse(value: &str) -> Result<u8, std::num::ParseIntError> { value.parse() }
pub fn unit() -> std::result::Result<(), u8> { Result::Ok(()) }
pub mod imported {
    use anyhow::{Result, anyhow};
    pub fn run() -> Result<()> { Err(anyhow!("macro imports do not shadow the crate")) }
}
"#;

    assert_eq!(
        fixed(source, &[&anyhow()], 4)?,
        r#"pub fn parse(value: &str) -> anyhow::Result<u8, std::num::ParseIntError> { value.parse() }
pub fn unit() -> anyhow::Result<(), u8> { anyhow::Result::Ok(()) }
pub mod imported {
    use anyhow::{Result, anyhow};
    pub fn run() -> anyhow::Result<()> { Err(anyhow!("macro imports do not shadow the crate")) }
}
"#
    );

    Ok(())
}

#[test]
fn results_are_rewritten_even_without_an_anyhow_dependency() -> anyhow::Result<()> {
    let directory = fixture("pub fn unit() -> Result<(), u8> { Ok(()) }\n", &[])?;
    let output = support::run(&directory, false, LINT)?;
    assert!(output.status.success(), "{output:?}");
    let replacements: Vec<_> = support::diagnostics(&output, LINT)
        .iter()
        .flat_map(|message| message["message"]["children"].as_array().cloned().unwrap_or_default())
        .flat_map(|child| child["spans"].as_array().cloned().unwrap_or_default())
        .filter_map(|span| span["suggested_replacement"].as_str().map(str::to_owned))
        .collect();

    assert_eq!(replacements, ["anyhow::Result"], "{output:?}");
    Ok(())
}

#[test]
fn results_are_only_diagnosed_when_anyhow_is_shadowed() -> anyhow::Result<()> {
    diagnosed_without_fix(
        "mod anyhow {}\npub fn unit() -> Result<(), u8> { Ok(()) }\n",
        &[&anyhow()],
    )
}

#[test]
fn same_named_runtime_apis_keep_their_crate() -> anyhow::Result<()> {
    let source = r"use tokio::sync::{self, Mutex};
use tokio::task::spawn;
pub async fn run(_: &Mutex<u8>, _: &sync::RwLock<u8>, _: &tokio::sync::Mutex<u8>) {
    let _ = (std::sync::mpsc::channel::<u8>(), tokio::sync::mpsc::channel::<u8>(1));
    let _ = spawn(async {});
}
";

    assert_eq!(
        fixed(source, &[TOKIO], 3)?,
        r"use tokio::sync::{self, Mutex};
use tokio::task::spawn;
pub async fn run(_: &tokio::sync::Mutex<u8>, _: &tokio::sync::RwLock<u8>, _: &tokio::sync::Mutex<u8>) {
    let _ = (std::sync::mpsc::channel::<u8>(), tokio::sync::mpsc::channel::<u8>(1));
    let _ = tokio::task::spawn(async {});
}
"
    );

    Ok(())
}

#[test]
fn expression_macro_arguments_are_rewritten() -> anyhow::Result<()> {
    let source = r#"use std::io::ErrorKind;
use std::process::id;
pub fn text(kind: ErrorKind) -> String {
    assert!(matches!(kind, ErrorKind::NotFound | ErrorKind::Other));
    format!("{}", id())
}
"#;

    assert_eq!(
        fixed(source, &[], 4)?,
        r#"use std::io::ErrorKind;
use std::process::id;
pub fn text(kind: std::io::ErrorKind) -> String {
    assert!(matches!(kind, std::io::ErrorKind::NotFound | std::io::ErrorKind::Other));
    format!("{}", std::process::id())
}
"#
    );

    Ok(())
}

#[test]
fn other_macro_arguments_are_only_diagnosed() -> anyhow::Result<()> {
    diagnosed_without_fix(
        "use std::process::id;\nmacro_rules! same { ($value:expr) => { $value } }\npub fn value() -> u32 { same!(id()) }\n",
        &[],
    )
}

#[test]
fn names_imported_under_cfg_are_only_diagnosed() -> anyhow::Result<()> {
    diagnosed_without_fix(
        "#[cfg(unix)]\nuse std::io::Error;\n#[cfg(not(unix))]\nuse std::fmt::Error;\npub fn check(_: Error) {}\n",
        &[],
    )
}

#[test]
fn known_derives_allow_fixes_inside_items_and_report_once() -> anyhow::Result<()> {
    let source = r#"use serde_json::Value;
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record { pub value: Option<Value> }
"#;

    assert_eq!(
        fixed(source, &[SERDE, SERDE_JSON], 1)?,
        source.replace("Option<Value>", "Option<serde_json::Value>")
    );

    Ok(())
}

#[test]
fn no_std_crates_are_fixed_with_core_paths() -> anyhow::Result<()> {
    let source = "#![no_std]\nuse core::fmt::Result;\npub fn done() -> Result { Ok(()) }\n";
    assert_eq!(
        fixed(source, &[], 1)?,
        source.replace("-> Result", "-> core::fmt::Result")
    );

    Ok(())
}

#[test]
fn paths_with_comments_are_only_diagnosed() -> anyhow::Result<()> {
    diagnosed_without_fix(
        "use std::process as proc;\npub fn id() -> u32 { proc /* origin */ ::id() }\n",
        &[],
    )
}
