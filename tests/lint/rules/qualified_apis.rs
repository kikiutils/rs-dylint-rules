use pathkit::Path;

use crate::support;

const LINT: &str = "kiki_qualified_apis";
const SERDE: &str = "serde={version=\"=1.0.229\",features=[\"derive\"]}";
const SERDE_JSON: &str = "serde_json=\"=1.0.154\"";
const TOKIO: &str = "tokio={version=\"=1.54.1\",features=[\"io-util\",\"rt\",\"sync\"]}";
const TRACING_SUBSCRIBER: &str = "tracing-subscriber={version=\"=0.3.23\",default-features=false,features=[\"fmt\"]}";

fn fixture(source: &str, dependencies: &[&str]) -> anyhow::Result<support::Fixture> {
    let directory = support::fixture(source)?;
    if !dependencies.is_empty() {
        support::dependency(&directory, &dependencies.join("\n"))?;
    }

    Ok(directory)
}

fn diagnostics(directory: &Path) -> anyhow::Result<usize> {
    let output = support::run(directory, false, LINT)?;
    assert!(output.status.success(), "{output:?}");
    Ok(support::diagnostics(&output, LINT).count())
}

fn fixed(source: &str, dependencies: &[&str], expected: usize) -> anyhow::Result<String> {
    let directory = fixture(source, dependencies)?;
    assert_eq!(diagnostics(&directory)?, expected, "{source}");
    let output = support::run(&directory, true, LINT)?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(diagnostics(&directory)?, 0, "{}", support::source(&directory)?);
    support::source(&directory)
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
        fixed(source, &[support::ANYHOW], 4)?,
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
    let diagnostics: Vec<_> = support::diagnostics(&output, LINT).collect();
    let replacements: Vec<_> = diagnostics
        .iter()
        .flat_map(|message| message["children"].as_array().into_iter().flatten())
        .flat_map(|child| child["spans"].as_array().into_iter().flatten())
        .filter_map(|span| span["suggested_replacement"].as_str())
        .collect();

    assert_eq!(replacements, ["anyhow::Result"], "{output:?}");
    Ok(())
}

#[test]
fn same_named_runtime_apis_keep_their_crate() -> anyhow::Result<()> {
    // `tokio::io::Error` re-exports the std type, which stays a std API.
    let source = r"use tokio::io::Error;
use tokio::sync::{self, Mutex};
use tokio::task::spawn;
pub async fn run(_: &Mutex<u8>, _: &sync::RwLock<u8>, _: &tokio::sync::Mutex<u8>, _: &Error) {
    let _ = (std::sync::mpsc::channel::<u8>(), tokio::sync::mpsc::channel::<u8>(1));
    let _ = spawn(async {});
}
";

    assert_eq!(
        fixed(source, &[TOKIO], 4)?,
        r"use tokio::io::Error;
use tokio::sync::{self, Mutex};
use tokio::task::spawn;
pub async fn run(_: &tokio::sync::Mutex<u8>, _: &tokio::sync::RwLock<u8>, _: &tokio::sync::Mutex<u8>, _: &std::io::Error) {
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
fn single_use_sites_become_full_paths() -> anyhow::Result<()> {
    let cases: [(&str, &[&str], &str, &str); 5] = [
        // Derive expansions repeat the field path; it is still reported once.
        (
            r#"use serde_json::Value;
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record { pub value: Option<Value> }
"#,
            &[SERDE, SERDE_JSON],
            "Option<Value>",
            "Option<serde_json::Value>",
        ),
        (
            "#![no_std]\nuse core::fmt::Result;\npub fn done() -> Result { Ok(()) }\n",
            &[],
            "-> Result",
            "-> core::fmt::Result",
        ),
        (
            "use std::fmt::{self, Error};\npub fn f() -> fmt::Result { Err(Error) }\n",
            &[],
            "Err(Error)",
            "Err(std::fmt::Error)",
        ),
        (
            "use tokio::sync::mpsc::error::SendError;\npub fn f(_: SendError<u8>) {}\n",
            &[TOKIO],
            "(_: SendError",
            "(_: tokio::sync::mpsc::error::SendError",
        ),
        // The `fmt` module shares its name with the managed `fmt()` and stays unmanaged.
        (
            r"use tracing_subscriber::fmt;
pub fn layer() -> Option<fmt::format::Compact> {
    let _ = fmt::layer::<tracing_subscriber::Registry>();
    None
}
",
            &[TRACING_SUBSCRIBER],
            "= fmt::layer",
            "= tracing_subscriber::fmt::layer",
        ),
    ];

    for (source, dependencies, from, to) in cases {
        assert_eq!(fixed(source, dependencies, 1)?, source.replace(from, to));
    }

    Ok(())
}

#[test]
fn unsafe_rewrites_are_only_diagnosed() -> anyhow::Result<()> {
    let cases: [(&str, &[&str], usize); 6] = [
        (
            "mod anyhow {}\npub fn unit() -> Result<(), u8> { Ok(()) }\n",
            &[support::ANYHOW],
            1,
        ),
        (
            "use std::process::id;\nmacro_rules! same { ($value:expr) => { $value } }\npub fn value() -> u32 { same!(id()) }\n",
            &[],
            1,
        ),
        (
            "#[cfg(unix)]\nuse std::io::Error;\n#[cfg(not(unix))]\nuse std::fmt::Error;\npub fn check(_: Error) {}\n",
            &[],
            1,
        ),
        (
            "use std::process as proc;\npub fn id() -> u32 { proc /* origin */ ::id() }\n",
            &[],
            1,
        ),
        (
            r"mod facade {
    #[cfg(any())]
    pub use loom::sync::Mutex;
    #[cfg(not(any()))]
    pub use std::sync::Mutex;
}
use facade::Mutex;
pub fn locks(_: &Mutex<u8>, _: &facade::Mutex<u8>, _: &crate::facade::Mutex<u8>) {}
",
            &[],
            3,
        ),
        (
            r"mod facade {
    #[cfg(any())]
    pub use loom::sync::{Mutex, RwLock};
    #[cfg(not(any()))]
    pub use std::sync::{Mutex, RwLock};
}
use facade::{Mutex, RwLock};
pub fn locks(_: &Mutex<u8>, _: &RwLock<u8>) {}
pub mod child {
    use super::Mutex as Imported;
    pub fn locks(_: &super::Mutex<u8>, _: &Imported<u8>) {}
}
",
            &[],
            4,
        ),
    ];

    for (source, dependencies, expected) in cases {
        let directory = fixture(source, dependencies)?;
        assert_eq!(diagnostics(&directory)?, expected, "{source}");
        let output = support::run(&directory, true, LINT)?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(support::source(&directory)?, source);
    }

    Ok(())
}

#[test]
fn unknown_derives_block_fixes_inside_items() -> anyhow::Result<()> {
    let source = r"use std::io::Error;
pub type Before = Error;
#[derive(Debug, probe::Observe)]
pub struct Record { pub error: Option<Error> }
pub type After = Error;
";

    let directory = support::fixture_with(
        source,
        &[
            (
                "probe/Cargo.toml",
                "[package]\nname=\"probe\"\nversion=\"0.1.0\"\nedition=\"2024\"\n[lib]\nproc-macro=true\n",
            ),
            (
                "probe/src/lib.rs",
                "#[proc_macro_derive(Observe)]\npub fn observe(_: proc_macro::TokenStream) -> proc_macro::TokenStream { proc_macro::TokenStream::new() }\n",
            ),
        ],
    )?;

    support::dependency(&directory, "probe={path=\"probe\"}")?;
    assert_eq!(diagnostics(&directory)?, 3);
    let output = support::run(&directory, true, LINT)?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        support::source(&directory)?,
        source.replace("= Error;", "= std::io::Error;")
    );

    Ok(())
}
