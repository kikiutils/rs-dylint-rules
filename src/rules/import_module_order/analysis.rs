use ra_ap_syntax::{
    AstNode,
    SyntaxNode,
    WalkEvent,
    ast::{
        self,
        HasAttrs,
    },
};

use super::fix::reorder;
use crate::{
    diagnostic::Issue,
    syntax,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Group {
    External,
    Module,
    Local,
}

pub(super) struct Entry {
    pub(super) node: SyntaxNode,
    pub(super) group: Group,
    active: bool,
}

pub(super) fn analyze(
    root: &SyntaxNode,
    source: &str,
    resolve: &impl Fn(&ast::PathSegment) -> Option<Group>,
    is_active: &impl Fn(&SyntaxNode) -> bool,
    mut report: impl FnMut(Issue),
) {
    let mut protected = syntax::protected_by_attributes(|meta, _| syntax::inert_meta(meta));
    let mut walk = root.preorder();
    while let Some(event) = walk.next() {
        if let WalkEvent::Enter(node) = event {
            // The collector marks every ancestor of an active declaration.
            if !is_active(&node) {
                walk.skip_subtree();
            } else if syntax::is_scope(&node) {
                check_scope(&node, source, resolve, is_active, &mut protected, &mut report);
            }
        }
    }
}

fn check_scope(
    scope: &SyntaxNode,
    source: &str,
    resolve: &impl Fn(&ast::PathSegment) -> Option<Group>,
    is_active: &impl Fn(&SyntaxNode) -> bool,
    protected: &mut impl FnMut(&SyntaxNode) -> bool,
    report: &mut impl FnMut(Issue),
) {
    let mut entries = Vec::new();
    // Even an inactive import can belong to a different group in another configuration.
    let mut has_unclassified_import = false;

    for item in scope.children().filter_map(ast::Item::cast) {
        let node = item.syntax();
        let group = match &item {
            ast::Item::Use(import) => {
                let Some(tree) = import.use_tree() else { continue };

                match classify(&tree, resolve) {
                    Ok(group) => group,
                    Err(message) => {
                        has_unclassified_import = true;
                        if is_active(node) {
                            report(Issue::new(node.text_range(), message, None));
                        }

                        continue;
                    },
                }
            },
            ast::Item::Module(module) if module.semicolon_token().is_some() && !is_test_only_module(module) => {
                Group::Module
            },
            _ => continue,
        };

        entries.push(Entry {
            node: node.clone(),
            group,
            active: is_active(node),
        });
    }

    let message = "expected external imports, then external mod declarations, then local imports";
    let mut highest = Group::External;
    let mut violations = entries.iter().filter(|entry| entry.active).filter_map(|entry| {
        let misplaced = entry.group < highest;
        highest = highest.max(entry.group);
        misplaced.then(|| entry.node.text_range())
    });

    let Some(first) = violations.next() else { return };

    let fix = if has_unclassified_import || protected(scope) {
        None
    } else {
        reorder(scope, source, &entries)
    };

    let mut issue = Issue::new(first, message, fix);
    if issue.fix.is_some() {
        issue.labels.extend(violations.by_ref());
    }

    report(issue);

    for range in violations {
        report(Issue::new(range, message, None));
    }
}

// Test-only module declarations conventionally trail the file.
fn is_test_only_module(module: &ast::Module) -> bool {
    module.attrs().any(|attribute| {
        let Some(ast::Meta::CfgMeta(meta)) = attribute.meta() else {
            return false;
        };

        meta.cfg_predicate().is_some_and(requires_test)
    })
}

fn requires_test(predicate: ast::CfgPredicate) -> bool {
    match predicate {
        ast::CfgPredicate::CfgAtom(atom) => {
            atom.eq_token().is_none() && atom.ident_token().is_some_and(|token| token.text() == "test")
        },
        ast::CfgPredicate::CfgComposite(composite) => {
            composite.keyword().is_some_and(|token| token.text() == "all")
                && composite.cfg_predicates().any(requires_test)
        },
    }
}

const UNRESOLVED: &str =
    "cannot safely classify this import; its module origin is unresolved or differs between analysis contexts";

const MIXED: &str = "external and local imports must not be mixed in the same use declaration";

fn classify(
    tree: &ast::UseTree,
    resolve: &impl Fn(&ast::PathSegment) -> Option<Group>,
) -> anyhow::Result<Group, &'static str> {
    if let Some(path) = tree.path() {
        let path = path.first_qualifier_or_self();
        let segment = path.segment().ok_or(UNRESOLVED)?;
        return match segment.kind() {
            Some(ast::PathSegmentKind::CrateKw | ast::PathSegmentKind::SelfKw | ast::PathSegmentKind::SuperKw) => {
                Ok(Group::Local)
            },
            _ => resolve(&segment).ok_or(UNRESOLVED),
        };
    }

    let list = tree.use_tree_list().ok_or(UNRESOLVED)?;
    let mut trees = list.use_trees();
    let first = classify(&trees.next().ok_or(UNRESOLVED)?, resolve)?;
    let mut mixed = false;

    // Keep classifying after a mismatch so a later branch's error takes precedence.
    for tree in trees {
        mixed |= classify(&tree, resolve)? != first;
    }

    if mixed { Err(MIXED) } else { Ok(first) }
}

#[cfg(test)]
mod tests {
    use ra_ap_syntax::{
        AstNode,
        SyntaxNode,
        ast,
    };

    use super::Group;
    use crate::{
        diagnostic::Issue,
        test_support::{
            apply,
            collect,
            parse,
        },
    };

    fn check(source: &str) -> Vec<Issue> {
        check_active(source, |_| true)
    }

    fn check_active(source: &str, is_active: impl Fn(&SyntaxNode) -> bool) -> Vec<Issue> {
        let root = parse(source);
        collect(|report| {
            super::analyze(
                &root,
                source,
                &|segment: &ast::PathSegment| {
                    let text = segment.syntax().text();
                    (text == "std" || text == "core" || text == "anyhow").then_some(Group::External)
                },
                &is_active,
                report,
            );
        })
    }

    #[test]
    fn a_fix_labels_later_violations_while_unfixable_ones_stay_separate_issues() {
        for (source, count, labels, fixable) in [
            ("use crate::A;\nmod child;\nuse std::io;\n", 1, 1, true),
            ("use crate::A;\n// barrier\nmod child;\nuse std::io;\n", 2, 0, false),
        ] {
            let issues = check(source);
            assert_eq!(issues.len(), count, "{source}");
            assert_eq!(issues[0].labels.len(), labels, "{source}");
            assert_eq!(issues[0].fix.is_some(), fixable, "{source}");
            for issue in &issues[1..] {
                assert!(issue.labels.is_empty(), "{source}");
                assert!(issue.fix.is_none(), "{source}");
            }
        }
    }

    #[test]
    fn reorders_movable_declarations_without_changing_their_text() {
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
                "fn run() { use crate::A; use std::fmt; }\n",
                "fn run() { use std::fmt;\n\nuse crate::A; }\n",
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
                "#[async_trait::async_trait]\nfn run() { use crate::A; use std::fmt; }\n",
                "#[async_trait::async_trait]\nfn run() { use std::fmt;\n\nuse crate::A; }\n",
            ),
            (
                "#[clippy::msrv = \"1.90.0\"]\nfn run() { use crate::A; use std::fmt; }\n",
                "#[clippy::msrv = \"1.90.0\"]\nfn run() { use std::fmt;\n\nuse crate::A; }\n",
            ),
        ] {
            assert_eq!(apply(source, &check(source)), expected, "{source}");
            assert!(check(expected).is_empty(), "{expected}");
        }
    }

    #[test]
    fn only_test_required_modules_are_excluded() {
        for (predicate, excluded) in [
            ("test", true),
            ("all(test, unix)", true),
            ("all(unix, all(test, feature = \"x\"))", true),
            ("any(test, unix)", false),
            ("not(test)", false),
            ("feature = \"test\"", false),
        ] {
            let source = format!("use crate::A;\n#[cfg({predicate})] mod tests;\n");
            assert_eq!(check(&source).is_empty(), excluded, "{source}");
        }
    }

    #[test]
    fn comments_unknown_attributes_and_intervening_items_block_edits() {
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
            "#[token_sensitive] fn run() { use crate::A; use std::fmt; }\n",
            "use crate::A;\n#[macro_use] mod child;\nuse std::io;\n",
        ] {
            let issues = check(source);
            assert!(!issues.is_empty(), "{source}");
            assert!(issues.iter().all(|issue| issue.fix.is_none()), "{source}");
        }
    }

    #[test]
    fn mixed_or_unresolved_origins_are_diagnostic_only() {
        for (source, message) in [
            ("use {std::io, crate::A};\n", super::MIXED),
            ("use unresolved::Value;\n", super::UNRESOLVED),
            ("use {std::io, crate::A, unresolved::Value};\n", super::UNRESOLVED),
        ] {
            let issues = check(source);
            assert_eq!(issues.len(), 1, "{source}");
            assert_eq!(issues[0].message, message, "{source}");
            assert!(issues[0].fix.is_none(), "{source}");
        }
    }

    #[test]
    fn inactive_unresolved_imports_block_fixes_without_a_diagnostic() {
        let source = "use crate::A;\nuse std::io;\n#[cfg(any())] use missing::Item;\n";
        let issues = check_active(source, |node| !node.text().to_string().starts_with("#[cfg(any())]"));
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].labels, []);
        assert!(issues[0].fix.is_none());
    }

    #[test]
    fn macro_tokens_are_skipped() {
        assert_eq!(
            check("macro_rules! generated { () => { use crate::A; use std::fmt; } }"),
            []
        );
    }

    #[test]
    fn cfg_and_lint_attributes_move_with_their_declarations() {
        let source = "use crate::A;\n#[cfg(unix)] mod linux;\n#[cfg(windows)] mod windows;\n#[allow(unused_imports)] use std::{/* inner */ io};\n";
        let issues = check_active(source, |node| !node.text().to_string().starts_with("#[cfg(windows)]"));

        assert_eq!(
            apply(source, &issues),
            "#[allow(unused_imports)] use std::{/* inner */ io};\n\n#[cfg(unix)] mod linux;\n#[cfg(windows)] mod windows;\n\nuse crate::A;\n"
        );
    }
}
