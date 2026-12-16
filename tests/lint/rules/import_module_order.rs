use pathkit::Path;

use crate::support;

const LINT: &str = "kiki_import_module_order";
const CHILD: (&str, &str) = ("src/child.rs", "pub struct Value;\n");

#[test]
fn declarations_are_classified_and_reordered() -> anyhow::Result<()> {
    let prefixed = |prefix: &str| {
        (
            format!(
                "use crate::child::Value;\nmod child;\nuse {prefix}std as Standard;\nuse {prefix}core as Core;\nuse {prefix}std::fmt;\n"
            ),
            format!(
                "use {prefix}std as Standard;\nuse {prefix}core as Core;\nuse {prefix}std::fmt;\n\nmod child;\n\nuse crate::child::Value;\n"
            ),
        )
    };

    for (source, expected) in [
        prefixed(""),
        prefixed("::"),
        (
            "mod child;\nfn run() {\n    use crate::child::Value;\n    use std::fmt;\n}\n#[cfg(any())] mod missing;\n".into(),
            "mod child;\nfn run() {\n    use std::fmt;\n\nuse crate::child::Value;\n}\n#[cfg(any())] mod missing;\n".into(),
        ),
        (
            "pub use crate::child::Value as PublicValue;\npub(crate) use crate::child::Value as CrateValue;\npub(self) use crate::child::Value as PrivateValue;\nmod child;\npub use std::fmt::Debug;\npub(crate) use std::fmt::Display;\nmod nested {\n    pub(super) use crate::child::Value as ParentValue;\n    pub(in crate::nested) use crate::child::Value as NestedValue;\n    pub use std::fmt::Write;\n}\n".into(),
            "pub use std::fmt::Debug;\npub(crate) use std::fmt::Display;\n\nmod child;\n\npub use crate::child::Value as PublicValue;\npub(crate) use crate::child::Value as CrateValue;\npub(self) use crate::child::Value as PrivateValue;\nmod nested {\n    pub use std::fmt::Write;\n\npub(super) use crate::child::Value as ParentValue;\npub(in crate::nested) use crate::child::Value as NestedValue;\n}\n".into(),
        ),
    ] {
        let directory = support::fixture_with(&source, &[CHILD])?;
        let output = support::run(&directory, true, LINT)?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(support::source(&directory)?, expected);
        let output = support::run(&directory, false, LINT)?;
        assert!(output.status.success(), "{output:?}");
        assert!(!support::has_lint(&output, LINT), "{output:?}");
    }

    Ok(())
}

#[test]
fn imports_inside_a_test_module_can_be_fixed() -> anyhow::Result<()> {
    let source = "pub struct Value;\nuse crate::Value as Alias;\n#[cfg(test)] mod external_tests;\n#[cfg(test)] mod tests {\n    use crate::Value;\n    use std::fmt;\n}\n";
    let directory = support::fixture_with(source, &[("src/external_tests.rs", "")])?;
    let output = support::run_with_args(&directory, true, &[LINT], &["--tests"])?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        support::source(&directory)?,
        source.replace(
            "use crate::Value;\n    use std::fmt;",
            "use std::fmt;\n\nuse crate::Value;"
        )
    );

    let output = support::run_with_args(&directory, false, &[LINT], &["--tests"])?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(support::diagnostics(&output, LINT).count(), 0, "{output:?}");
    Ok(())
}

#[test]
fn resolved_aliases_globs_and_underscore_imports_keep_group_order_and_behavior() -> anyhow::Result<()> {
    let imports = "use child::{self as LocalModule, Value as LocalValue};\nuse child::ChildTrait as _;\nuse crate::sibling::*;\nuse LocalModule::Value as SecondValue;\nmod sibling;\nmod child;\nuse library::fmt;\nuse library::fmt::Debug as _;\nuse std as library;\nuse core::option::Option as Optional;\nuse library::cmp::*;\n";
    let sorted = "use library::fmt;\nuse library::fmt::Debug as _;\nuse std as library;\nuse core::option::Option as Optional;\nuse library::cmp::*;\n\nmod sibling;\nmod child;\n\nuse child::{self as LocalModule, Value as LocalValue};\nuse child::ChildTrait as _;\nuse crate::sibling::*;\nuse LocalModule::Value as SecondValue;\n";
    let source = [
        imports,
        r"
fn resolve(_: LocalValue, _: SecondValue, _: Sibling) -> Optional<Ordering> {
    let _: fmt::Result = Ok(());
    Some(Ordering::Equal)
}
#[test] fn behavior() {
    assert_eq!(resolve(LocalValue, SecondValue, Sibling), Some(Ordering::Equal));
    assert_eq!(LocalValue::marker(), 7);
}
",
    ]
    .concat();

    let directory = support::fixture_with(
        &source,
        &[
            (
                "src/child.rs",
                "pub struct Value;\npub trait ChildTrait { fn marker() -> u8 { 7 } }\nimpl ChildTrait for Value {}\n",
            ),
            ("src/sibling.rs", "pub struct Sibling;\n"),
        ],
    )?;

    for fix in [false, true] {
        let output = support::run(&directory, fix, LINT)?;
        assert!(output.status.success(), "{output:?}");
        if !fix {
            assert_eq!(support::diagnostics(&output, LINT).count(), 1, "{output:?}");
        }

        support::behavior(&directory)?;
    }

    assert_eq!(support::source(&directory)?, source.replacen(imports, sorted, 1));
    let output = support::run(&directory, false, LINT)?;
    assert!(output.status.success(), "{output:?}");
    assert!(!support::has_lint(&output, LINT), "{output:?}");
    Ok(())
}

#[test]
fn unsafe_to_reorder_sources_are_diagnosed_without_a_fix() -> anyhow::Result<()> {
    for (source, count) in [
        (
            "use crate::child::Value;\n#[macro_use] mod child;\nuse std::fmt;\nfn invoke() { child_macro!(); }\n",
            2,
        ),
        (
            "use {std::fmt::Debug as _, crate::child::ChildTrait as _};\nmod child;\n",
            1,
        ),
        (
            "use crate::child::Value;\nmod child;\nuse std::fmt;\n#[cfg(any())] use missing::Item;\n",
            2,
        ),
    ] {
        let directory = support::fixture_with(
            source,
            &[(
                "src/child.rs",
                "macro_rules! child_macro { () => {} }\npub struct Value;\npub trait ChildTrait {}\n",
            )],
        )?;

        assert_eq!(diagnostics_without_suggestions(&directory)?.len(), count, "{source}");
    }

    Ok(())
}

#[test]
fn cfg_platform_declarations_move_intact_including_inactive_branches() -> anyhow::Result<()> {
    let source = r"use self::definitions::Local;
#[cfg(unix)] mod linux;
#[cfg(windows)] mod windows;
#[cfg(unix)] use self::linux as platform;
#[cfg(windows)] use self::windows as platform;
use std::fmt;
mod definitions { pub struct Local; }
pub fn value() { platform::value(); }
";

    let directory = support::fixture_with(
        source,
        &[
            ("src/linux.rs", "pub fn value() {}\n"),
            ("src/windows.rs", "pub fn value() {}\n"),
        ],
    )?;

    let output = support::run(&directory, true, LINT)?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        support::source(&directory)?,
        r"use std::fmt;

#[cfg(unix)] mod linux;
#[cfg(windows)] mod windows;

use self::definitions::Local;
#[cfg(unix)] use self::linux as platform;
#[cfg(windows)] use self::windows as platform;
mod definitions { pub struct Local; }
pub fn value() { platform::value(); }
"
    );

    let output = support::run(&directory, false, LINT)?;
    assert!(output.status.success(), "{output:?}");
    assert!(!support::has_lint(&output, LINT), "{output:?}");
    Ok(())
}

fn import_fixture() -> anyhow::Result<support::Fixture> {
    support::fixture_with(
        "pub struct A; pub mod nested { pub struct A; } mod case;\n",
        &[
            ("src/case/child.rs", ""),
            ("src/case/linux.rs", ""),
            ("src/case/windows.rs", ""),
        ],
    )
}

fn diagnostics_without_suggestions(directory: &Path) -> anyhow::Result<Vec<serde_json::Value>> {
    let output = support::run(directory, false, LINT)?;
    assert!(output.status.success(), "{output:?}");
    let messages: Vec<_> = support::diagnostics(&output, LINT).collect();
    assert!(!messages.is_empty(), "{output:?}");
    for message in &messages {
        assert!(support::suggestions(message).next().is_none(), "{message}");
    }

    Ok(messages)
}

#[test]
fn ambiguous_import_origins_take_precedence_over_mixed_groups() -> anyhow::Result<()> {
    let directory = support::fixture(
        "pub use std::string::String as Entry;\n#[allow(non_snake_case)] pub fn Entry() {}\npub struct A;\nmod case;\n",
    )?;

    let unresolved =
        "cannot safely classify this import; its module origin is unresolved or differs between analysis contexts";

    for (source, expected) in [
        (
            "use {std::io, crate::A};\n",
            "external and local imports must not be mixed in the same use declaration",
        ),
        ("use crate::Entry;\nuse Entry as Alias;\n", unresolved),
        (
            "use crate::Entry;\nuse {std::io, crate::A, Entry as Alias};\n",
            unresolved,
        ),
    ] {
        support::write(&directory, "src/case.rs", source)?;
        let messages: Vec<_> = diagnostics_without_suggestions(&directory)?
            .into_iter()
            .map(|mut message| message["message"].take())
            .collect();

        assert_eq!(messages, [expected], "{source}");
    }

    Ok(())
}

#[test]
fn only_a_shared_fix_groups_later_violations_as_labels() -> anyhow::Result<()> {
    let directory = import_fixture()?;
    for (source, count, labels, suggestions) in [
        ("use crate::A;\nmod child;\nuse std::io;\n", 1, 1, 1),
        ("use crate::A;\n// barrier\nmod child;\nuse std::io;\n", 2, 0, 0),
        (
            "macro_rules! generated { () => { use crate::A; use std::fmt; } } generated!();\n",
            0,
            0,
            0,
        ),
    ] {
        support::write(&directory, "src/case.rs", source)?;
        let output = support::run(&directory, false, LINT)?;
        assert!(output.status.success(), "{output:?}");
        let diagnostics: Vec<_> = support::diagnostics(&output, LINT).collect();
        assert_eq!(diagnostics.len(), count, "{source}");
        for diagnostic in diagnostics {
            let spans = diagnostic["spans"].as_array().expect("diagnostic spans");
            assert_eq!(
                spans.iter().filter(|span| span["is_primary"] == false).count(),
                labels,
                "{diagnostic}"
            );

            let fixes: Vec<_> = support::suggestions(&diagnostic)
                .map(|span| &span["suggestion_applicability"])
                .collect();

            assert_eq!(fixes, vec!["MachineApplicable"; suggestions], "{diagnostic}");
        }
    }

    Ok(())
}

#[test]
fn reorders_movable_declarations_without_changing_their_text() -> anyhow::Result<()> {
    let directory = import_fixture()?;
    for (source, expected) in [
        (
            "use crate::{/* local */ A};\nmod child;\nuse std::{fmt, /* external */ io};\n",
            "use std::{fmt, /* external */ io};\n\nmod child;\n\nuse crate::{/* local */ A};\n",
        ),
        (
            "use crate::{nested::{A as Alias, /* nested */ *}};\nuse std::{\n    // about fmt\n    fmt,\n};\n",
            "use std::{\n    // about fmt\n    fmt,\n};\n\nuse crate::{nested::{A as Alias, /* nested */ *}};\n",
        ),
        (
            "\u{feff}use crate::{\r\n    /* 模組 */ A,\r\n};\r\nuse std::io;\r\n",
            "\u{feff}use std::io;\n\nuse crate::{\r\n    /* 模組 */ A,\r\n};\r\n",
        ),
        (
            "use /* local */ crate::A;\nuse /* external */ std::fmt;\n",
            "use /* external */ std::fmt;\n\nuse /* local */ crate::A;\n",
        ),
        (
            "use crate::A /* local */;\nuse std::fmt /* external */;\n",
            "use std::fmt /* external */;\n\nuse crate::A /* local */;\n",
        ),
        (
            "//! docs\nuse crate::A;\nuse std::io;\n",
            "//! docs\nuse std::io;\n\nuse crate::A;\n",
        ),
        (
            "use crate::A;\n#[expect(unused_imports)] use std::io;\n",
            "#[expect(unused_imports)] use std::io;\n\nuse crate::A;\n",
        ),
        (
            "#[doc(hidden)] pub use crate::A;\nuse std::io;\n",
            "use std::io;\n\n#[doc(hidden)] pub use crate::A;\n",
        ),
        (
            "#[unsafe(no_mangle)]\npub fn run() { use crate::A; use std::fmt; }\n",
            "#[unsafe(no_mangle)]\npub fn run() { use std::fmt;\n\nuse crate::A; }\n",
        ),
        (
            "#![feature(rustc_private)]\nfn run() { use crate::A; use std::fmt; }\n",
            "#![feature(rustc_private)]\nfn run() { use std::fmt;\n\nuse crate::A; }\n",
        ),
        (
            "#[inline]\nfn run() { use crate::A; use std::fmt; }\n",
            "#[inline]\nfn run() { use std::fmt;\n\nuse crate::A; }\n",
        ),
        (
            "#[rustfmt::skip]\nfn run() { use crate::A; use std::fmt; }\n",
            "#[rustfmt::skip]\nfn run() { use std::fmt;\n\nuse crate::A; }\n",
        ),
        (
            "#[cfg_attr(any(), async_trait::async_trait)]\nfn run() { use crate::A; use std::fmt; }\n",
            "#[cfg_attr(any(), async_trait::async_trait)]\nfn run() { use std::fmt;\n\nuse crate::A; }\n",
        ),
        (
            "#[clippy::msrv = \"1.90.0\"]\nfn run() { use crate::A; use std::fmt; }\n",
            "#[clippy::msrv = \"1.90.0\"]\nfn run() { use std::fmt;\n\nuse crate::A; }\n",
        ),
        (
            "use crate::A;\n#[cfg_attr(all(), allow(unused_imports))] use {std::fmt, core::mem};\n",
            "#[cfg_attr(all(), allow(unused_imports))] use {std::fmt, core::mem};\n\nuse crate::A;\n",
        ),
        (
            "use crate::A;\n#[cfg(unix)] mod linux;\n#[cfg(windows)] mod windows;\n#[allow(unused_imports)] use std::{/* inner */ io};\n",
            "#[allow(unused_imports)] use std::{/* inner */ io};\n\n#[cfg(unix)] mod linux;\n#[cfg(windows)] mod windows;\n\nuse crate::A;\n",
        ),
    ] {
        support::write(&directory, "src/case.rs", source)?;
        let output = support::run(&directory, true, LINT)?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(support::read(&directory, "src/case.rs")?, expected, "{source}");
        let output = support::run(&directory, false, LINT)?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(support::diagnostics(&output, LINT).count(), 0, "{source}");
    }

    Ok(())
}

#[test]
fn comments_unknown_attributes_and_intervening_items_block_edits() -> anyhow::Result<()> {
    let directory = import_fixture()?;
    for source in [
        "use crate::A;\n// attached\nuse std::io;\n",
        "use crate::A; // trailing\nuse std::io;\n",
        "// leading\nuse crate::A;\nuse std::io;\n",
        "use crate::A;\nuse std::io; // edge\n",
        "use crate::A;\n/// documented import\nuse std::io;\n",
        "/* leading */ use crate::A;\nuse std::io;\n",
        "/* leading */ pub use crate::A;\npub use std::io;\n",
        "use crate::A;\n/* attached */ use std::io;\n",
        "use crate::A; /* trailing */\nuse std::io;\n",
        "use crate::A;\nuse std::io; /* edge */\n",
        "use crate::A;\nmod /* module */ child;\nuse std::fmt;\n",
        "use crate::A;\nfn unrelated() {}\nuse std::io;\n",
        "#![cfg_attr(any(), token_sensitive)]\nuse crate::A;\nuse std::io;\n",
        "#[derive(Debug)] struct Record([(); { use crate::A; use std::fmt; 0 }]);\n",
    ] {
        support::write(&directory, "src/case.rs", source)?;
        diagnostics_without_suggestions(&directory)?;
    }

    Ok(())
}
