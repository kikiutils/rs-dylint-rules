use pathkit::Path;

use crate::support;

const LINT: &str = "kiki_qualified_apis";
const DERIVE_MORE: &str = "derive_more={version=\"=2.1.1\",features=[\"debug\"]}";
const SERDE: &str = "serde={version=\"=1.0.230\",features=[\"derive\"]}";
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

fn diagnostics(directory: &Path) -> anyhow::Result<Vec<serde_json::Value>> {
    let output = support::run(directory, false, LINT)?;
    assert!(output.status.success(), "{output:?}");
    Ok(support::diagnostics(&output, LINT).collect())
}

fn assert_fix_sites(directory: &Path, expected: &[(usize, bool)]) -> anyhow::Result<()> {
    let mut sites = Vec::new();
    for message in diagnostics(directory)? {
        let primary = support::primary_span(&message);
        let line = usize::try_from(primary["line_start"].as_u64().expect("source line"))?;
        sites.push((line, support::suggestions(&message).next().is_some()));
    }

    sites.sort_unstable();
    assert_eq!(sites, expected);
    Ok(())
}

fn apply_fixes(directory: &Path) -> anyhow::Result<String> {
    let output = support::run(directory, true, LINT)?;
    assert!(output.status.success(), "{output:?}");
    support::source(directory)
}

fn fixed(source: &str, dependencies: &[&str], expected: usize) -> anyhow::Result<String> {
    let directory = fixture(source, dependencies)?;
    assert_eq!(diagnostics(&directory)?.len(), expected, "{source}");
    let fixed = apply_fixes(&directory)?;
    assert!(diagnostics(&directory)?.is_empty(), "{fixed}");
    Ok(fixed)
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
    let messages = diagnostics(&directory)?;
    assert!(messages.is_empty(), "{messages:?}");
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
fn results_suggest_anyhow_even_without_a_direct_dependency() -> anyhow::Result<()> {
    let directory = fixture("pub fn unit() -> Result<(), u8> { Ok(()) }\n", &[])?;
    let diagnostics = diagnostics(&directory)?;
    let replacements: Vec<_> = diagnostics
        .iter()
        .flat_map(support::suggestions)
        .map(|span| &span["suggested_replacement"])
        .collect();

    assert_eq!(replacements, ["anyhow::Result"], "{diagnostics:?}");
    Ok(())
}

#[test]
fn same_named_runtime_apis_keep_their_crate() -> anyhow::Result<()> {
    // `tokio::io::Error` re-exports the std type, which stays a std API.
    let source = r"use tokio::io::Error;
use tokio::sync::{self, Mutex};
use tokio::task::spawn;
pub async fn run(_: &Mutex<u8>, _: &sync::RwLock<u8>, _: &tokio::sync::Mutex<u8>, _: &Error, _: sync::MutexGuard<'_, u8>) {
    let _ = (std::sync::mpsc::channel::<u8>(), tokio::sync::mpsc::channel::<u8>(1));
    let _ = spawn(async {});
}
";

    assert_eq!(
        fixed(source, &[TOKIO], 5)?,
        r"use tokio::io::Error;
use tokio::sync::{self, Mutex};
use tokio::task::spawn;
pub async fn run(_: &tokio::sync::Mutex<u8>, _: &tokio::sync::RwLock<u8>, _: &tokio::sync::Mutex<u8>, _: &std::io::Error, _: tokio::sync::MutexGuard<'_, u8>) {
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
    let cases: [(&str, &[&str], &str, &str); 6] = [
        (
            "use std::fmt;\npub type Absolute = ::std::result::Result<(), fmt::Error>;\n",
            &[support::ANYHOW],
            "::std::result::Result",
            "anyhow::Result",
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
        (
            "use std::process::id;\npub struct Hooks { pub id: fn() -> u32 }\npub fn hooks() -> Hooks { Hooks { id } }\n",
            &[],
            "Hooks { id }",
            "Hooks { id: std::process::id }",
        ),
    ];

    for (source, dependencies, from, to) in cases {
        assert_eq!(fixed(source, dependencies, 1)?, source.replace(from, to));
    }

    Ok(())
}

#[test]
fn only_known_derives_and_their_helpers_allow_field_path_fixes() -> anyhow::Result<()> {
    let mut source = String::from("use serde_json::Value;\n");
    let mut expected = source.clone();
    let mut sites = Vec::new();
    let cases = [
        (r#"#[derive(derive_more::Debug)] #[debug("record")]"#, true),
        (r#"#[derive(Debug)] #[cfg_attr(any(), debug("record"))]"#, false),
        (
            "#[derive(Debug, serde::Serialize)] #[serde(rename_all = \"camelCase\")]",
            true,
        ),
        (
            "#[derive(\n    serde::Serialize,\n    Debug,\n)] #[serde(rename_all = \"camelCase\")]",
            true,
        ),
        (
            "#[cfg_attr(all(), derive(serde::Serialize))] #[serde(rename_all = \"camelCase\")]",
            true,
        ),
        (
            "#[cfg_attr(all(), derive(serde::Serialize), serde(rename_all = \"camelCase\"))]",
            true,
        ),
        (
            "#[cfg_attr(all(), cfg_attr(all(), derive(serde::Serialize)))] #[cfg_attr(all(), serde(rename_all = \"camelCase\"))]",
            true,
        ),
        (
            "#[derive(Debug)] #[cfg_attr(any(), serde(rename_all = \"camelCase\"))]",
            false,
        ),
        ("#[derive(serde::Serialize)] #[cfg_attr(any(), observe)]", false),
    ];

    for (index, (attrs, fixable)) in cases.iter().enumerate() {
        let record = format!("{attrs}\npub struct Record{index} {{ pub value: Option<Value> }}\n");
        source.push_str(&record);
        sites.push((source.lines().count(), *fixable));
        if *fixable {
            expected.push_str(&record.replace("Option<Value>", "Option<serde_json::Value>"));
        } else {
            expected.push_str(&record);
        }
    }

    let directory = fixture(&source, &[DERIVE_MORE, SERDE, SERDE_JSON])?;
    assert_fix_sites(&directory, &sites)?;
    assert_eq!(apply_fixes(&directory)?, expected);
    Ok(())
}

#[test]
fn fixes_respect_crate_shadowing_and_the_origin_of_imported_names() -> anyhow::Result<()> {
    let mut source = String::from(
        "mod exports { pub mod std {} pub fn value() {} }\nmod facade { pub use std::sync::{Mutex, RwLock}; }\n",
    );

    let mut expected = source.clone();
    let mut sites = Vec::new();
    let cases = [
        ("mod std {} PROBE", false),
        ("struct std; PROBE", false),
        ("use crate::exports as std; PROBE", false),
        ("use crate::exports::{std}; PROBE", false),
        ("use crate::exports::std::{self}; PROBE", false),
        ("extern crate core as std; PROBE", false),
        ("fn f() { mod std {} PROBE }", false),
        (
            "fn f() { { use crate::exports::std; } { use crate::exports::std; PROBE } }",
            false,
        ),
        ("use std; PROBE", true),
        ("use ::std; PROBE", true),
        ("extern crate std; PROBE", true),
        ("fn std() {} PROBE", true),
        (
            "#[allow(non_upper_case_globals)] const std: u8 = 0; fn f() { let value = std; PROBE }",
            true,
        ),
        ("fn f() { let std = 0; PROBE }", true),
        ("use crate::exports::std::*; PROBE", true),
        ("use crate::exports::std as _; PROBE", true),
        ("mod std {} mod inner { use ::std::sync::*; PROBE }", true),
        ("fn f() { { mod std {} } PROBE }", true),
        ("use crate::exports::value as std; PROBE", true),
        ("#[cfg(any())] use alternate::Mutex; PROBE", false),
        ("#[cfg_attr(all(), cfg(any()))] use alternate::{Mutex}; PROBE", false),
        ("use ::std::sync::Mutex; PROBE", true),
        ("#[cfg(any())] use alternate::*; PROBE", false),
        ("#[cfg(any())] use alternate::RwLock; PROBE", true),
        ("use crate::facade::Mutex; PROBE", false),
        ("use crate::{facade::Mutex}; PROBE", false),
        ("use crate::facade::RwLock; PROBE", true),
    ];

    for (index, (scope, fixable)) in cases.iter().enumerate() {
        let module = format!("mod case_{index} {{ use ::std::sync::*; {scope} }}\n");
        source.push_str(&module.replace("PROBE", "type Probe = Mutex<u8>;"));
        sites.push((source.lines().count(), *fixable));
        expected.push_str(&module.replace(
            "PROBE",
            if *fixable {
                "type Probe = std::sync::Mutex<u8>;"
            } else {
                "type Probe = Mutex<u8>;"
            },
        ));
    }

    let directory = fixture(&source, &[])?;
    assert_fix_sites(&directory, &sites)?;
    assert_eq!(apply_fixes(&directory)?, expected);
    Ok(())
}

#[test]
fn conditional_imports_block_only_the_matching_name_in_the_same_module() -> anyhow::Result<()> {
    let source = r"use std::sync::*;
#[cfg(any())] use alternate::Mutex;
type First = RwLock<u8>;
type Second = Mutex<u8>;
mod nested { use std::sync::*; type Third = Mutex<u8>; }
";

    let directory = fixture(source, &[])?;
    assert_fix_sites(&directory, &[(3, true), (4, false), (5, true)])?;
    assert_eq!(
        apply_fixes(&directory)?,
        source
            .replace("First = RwLock", "First = std::sync::RwLock")
            .replace("Third = Mutex", "Third = std::sync::Mutex")
    );

    Ok(())
}

#[test]
fn unsafe_rewrites_are_only_diagnosed() -> anyhow::Result<()> {
    let cases: [(&str, &[&str], usize); 8] = [
        (
            "#![no_std]\nextern crate anyhow;\nuse core::fmt::Error;\npub fn check(_: Error) {}\n",
            &[support::ANYHOW],
            1,
        ),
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
            "use std::process::id;\npub struct Hooks { pub id: fn() -> u32 }\npub fn hooks() -> Vec<Hooks> { vec![Hooks { id }] }\n",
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
        let messages = diagnostics(&directory)?;
        assert_eq!(messages.len(), expected, "{source}");
        assert!(
            messages.iter().flat_map(support::suggestions).next().is_none(),
            "{messages:?}"
        );

        assert_eq!(apply_fixes(&directory)?, source);
    }

    Ok(())
}

#[test]
fn unknown_derives_block_fixes_inside_items() -> anyhow::Result<()> {
    let source = r"use std::io::Error;
pub type Before = Error;
#[derive(Debug, probe::Observe)]
pub struct Record { pub error: Option<Error> }
#[derive(probe::Observe, Debug)]
pub struct Reversed { pub error: Option<Error> }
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
    assert_fix_sites(&directory, &[(2, true), (4, false), (6, false), (7, true)])?;
    assert_eq!(
        apply_fixes(&directory)?,
        source.replace("= Error;", "= std::io::Error;")
    );

    Ok(())
}
