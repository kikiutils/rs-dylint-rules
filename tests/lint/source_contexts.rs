use crate::support;

#[cfg(unix)]
#[test]
fn a_symlink_to_a_module_outside_the_workspace_is_skipped() -> anyhow::Result<()> {
    use pathkit::{
        path,
        sync_fs_ops::SyncFsOps,
    };

    let source = "pub fn first() {}\npub fn second() {}\n";
    let local = "src/有 空白/local.rs";
    let directory = support::fixture_with(
        r#"#[path = "有 空白/local.rs"] pub mod local;
#[path = "outside.rs"] pub mod outside;
"#,
        &[(local, source)],
    )?;

    let outside_temp = tempfile::tempdir()?;
    let outside = path!(outside_temp.path());
    support::write(&outside, "outside.rs", source)?;
    let link = &*directory / "src/outside.rs";
    link.symlink_to_sync(&outside / "outside.rs")?;

    let lint = "kiki_statement_padding";
    let output = support::run(&directory, false, lint)?;
    assert!(output.status.success(), "{output:?}");
    let diagnostics: Vec<_> = support::diagnostics(&output, lint).collect();
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    let spans = diagnostics[0]["spans"].as_array().expect("diagnostic spans");
    let file = spans
        .iter()
        .find(|span| span["is_primary"] == true)
        .and_then(|span| span["file_name"].as_str());

    assert!(file.is_some_and(|file| file.ends_with(local)), "{diagnostics:?}");

    let output = support::run(&directory, true, lint)?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        support::read(&directory, local)?,
        "pub fn first() {}\n\npub fn second() {}\n"
    );

    assert_eq!(support::read(&outside, "outside.rs")?, source);
    assert!(link.is_symlink_sync()?);
    Ok(())
}

#[test]
fn semantic_rules_preserve_shared_sources_while_padding_can_fix_them() -> anyhow::Result<()> {
    let shared = r"pub struct Value;
use crate::a::Value as Imported;
use std::fmt;
pub fn origin() -> &'static str { std::any::type_name::<Imported>() }
pub fn error() -> Result<(), fmt::Error> { Ok(()) }
";

    let fragment = r"{ use crate::a::Value; use std::fmt;
struct Nested;
let _: Result<(), fmt::Error> = Ok(()); 0 }
";

    let directory = support::fixture_with(
        r#"#[path = "shared.rs"] pub mod a;
#[path = "shared.rs"] pub mod c;
pub fn expression() -> u8 { include!("expression.rs") }
"#,
        &[("src/shared.rs", shared), ("src/expression.rs", fragment)],
    )?;

    support::dependency(&directory, support::ANYHOW)?;
    for lint in support::LINTS.iter().filter(|lint| **lint != "kiki_statement_padding") {
        let output = support::run(&directory, true, lint)?;
        assert!(output.status.success(), "{lint}: {output:?}");
        assert!(support::has_lint(&output, lint), "{lint}: {output:?}");
        assert_eq!(support::read(&directory, "src/shared.rs")?, shared, "{lint}");
        assert_eq!(support::read(&directory, "src/expression.rs")?, fragment, "{lint}");
    }

    let output = support::run(&directory, true, "kiki_statement_padding")?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        support::read(&directory, "src/shared.rs")?,
        shared.replace("pub fn error()", "\npub fn error()")
    );

    assert_eq!(support::read(&directory, "src/expression.rs")?, fragment);
    let output = support::run(&directory, false, "kiki_statement_padding")?;
    assert!(output.status.success(), "{output:?}");
    assert!(!support::has_lint(&output, "kiki_statement_padding"), "{output:?}");

    Ok(())
}

#[test]
fn bom_offsets_point_at_the_original_tokens_and_fixes_preserve_the_prefix() -> anyhow::Result<()> {
    for newline in ["\n", "\r\n"] {
        let prefix = format!("\u{feff}// 型別{newline}");
        let first = "pub fn first() {}";
        let source = format!("{prefix}{first}{newline}pub fn second() {{}}{newline}");
        let directory = support::fixture(&source)?;
        let output = support::run(&directory, false, "kiki_statement_padding")?;
        assert!(output.status.success(), "{output:?}");
        let diagnostics: Vec<_> = support::diagnostics(&output, "kiki_statement_padding").collect();
        assert_eq!(diagnostics.len(), 1, "{output:?}");
        let primary = diagnostics[0]["spans"]
            .as_array()
            .and_then(|spans| spans.iter().find(|span| span["is_primary"] == true))
            .expect("primary diagnostic span");

        assert_eq!(primary["byte_start"], prefix.len());
        assert_eq!(primary["byte_end"], prefix.len() + first.len());

        let output = support::run(&directory, true, "kiki_statement_padding")?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            support::source(&directory)?,
            source.replace("pub fn second", "\npub fn second")
        );
    }

    Ok(())
}

#[test]
fn a_source_changed_by_a_macro_warns_once_without_failing_the_build() -> anyhow::Result<()> {
    let source = "#[change::source]\npub fn first() {}\npub fn second() {}\n";
    let directory = support::fixture_with(
        source,
        &[
            (
                "change/Cargo.toml",
                "[package]\nname=\"change\"\nversion=\"0.1.0\"\nedition=\"2024\"\n[lib]\nproc-macro=true\n[dependencies]\npathkit=\"=4.0.2\"\n",
            ),
            (
                "change/src/lib.rs",
                r#"
use pathkit::{path, sync_fs_ops::SyncFsOps};

#[proc_macro_attribute]
pub fn source(_: proc_macro::TokenStream, item: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let file = path!(env!("CARGO_MANIFEST_DIR")) / "../src/lib.rs";
    let source = file.read_to_string_sync().unwrap();
    let changed = if source.contains("\r\n") { source.replace("\r\n", "\n") } else { "pub fn changed() {}\n".into() };
    file.write_sync(changed).unwrap();
    item
}
"#,
            ),
        ],
    )?;

    support::dependency(&directory, "change={path=\"change\"}")?;
    for newline in ["\n", "\r\n"] {
        support::write(&directory, "src/lib.rs", &source.replace('\n', newline))?;
        let output = support::run_lints(&directory, false, support::LINTS)?;
        assert!(output.status.success(), "{output:?}");
        let warnings = support::messages(&output)
            .filter(|message| {
                message["level"] == "warning"
                    && message["message"]
                        .as_str()
                        .is_some_and(|text| text.contains("Source changed since rustc loaded"))
            })
            .count();

        assert_eq!(warnings, 1, "{output:?}");
        for lint in support::LINTS {
            assert_eq!(support::diagnostics(&output, lint).count(), 0, "{lint}");
        }
    }

    Ok(())
}
