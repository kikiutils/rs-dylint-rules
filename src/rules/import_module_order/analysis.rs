use ra_ap_syntax::{
    AstNode,
    SyntaxNode,
    ast::{
        self,
        HasAttrs,
    },
};

use super::fix::reorder;
use crate::{
    diagnostic::{
        Diagnostic,
        Issue,
        RuleOutput,
    },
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
    resolve: &impl Fn(&ast::Path) -> Option<Group>,
    is_active: &impl Fn(&SyntaxNode) -> bool,
) -> RuleOutput {
    let mut output = RuleOutput::default();

    for scope in root.descendants().filter(syntax::is_scope) {
        if is_active(&scope) {
            check_scope(&scope, resolve, is_active, &mut output);
        }
    }

    output
}

fn check_scope(
    scope: &SyntaxNode,
    resolve: &impl Fn(&ast::Path) -> Option<Group>,
    is_active: &impl Fn(&SyntaxNode) -> bool,
    output: &mut RuleOutput,
) {
    let mut entries = Vec::new();
    // An import that cannot be classified may hide an ordering barrier, even when it is
    // inactive in this compilation, so the scope is diagnosed without a fix.
    let mut uncertain = false;

    for node in scope.children() {
        let active = is_active(&node);

        if let Some(import) = ast::Use::cast(node.clone()) {
            let Some(tree) = import.use_tree() else {
                continue;
            };

            match classify(&tree, resolve) {
                Ok(group) => entries.push(Entry { node, group, active }),
                Err(message) => {
                    uncertain = true;

                    if active {
                        output.report(Diagnostic {
                            range: node.text_range(),
                            message: message.to_owned(),
                        });
                    }
                },
            }
        } else if ast::Module::cast(node.clone())
            .is_some_and(|module| module.semicolon_token().is_some() && !is_test_module(&module))
        {
            entries.push(Entry {
                node,
                group: Group::Module,
                active,
            });
        }
    }

    let mut highest = Group::External;
    let mut violations = Vec::new();

    for entry in entries.iter().filter(|entry| entry.active) {
        if entry.group < highest {
            violations.push(Diagnostic {
                range: entry.node.text_range(),
                message: "expected external imports, then external mod declarations, then local imports".to_owned(),
            });
        }

        highest = highest.max(entry.group);
    }

    if violations.is_empty() {
        return;
    }

    if !uncertain && let Some(edit) = reorder(scope, &entries) {
        output.issues.push(Issue {
            diagnostics: violations,
            fix: Some(vec![edit]),
        });
    } else {
        for diagnostic in violations {
            output.report(diagnostic);
        }
    }
}

// `#[cfg(test)] mod tests;` conventionally trails the file, so it neither takes
// part in ordering nor counts as a module section.
fn is_test_module(module: &ast::Module) -> bool {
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
    resolve: &impl Fn(&ast::Path) -> Option<Group>,
) -> anyhow::Result<Group, &'static str> {
    if let Some(path) = tree.path() {
        let path = path.first_qualifier_or_self();
        let segment = path.segment().ok_or(UNRESOLVED)?;
        let group = match segment.kind() {
            Some(ast::PathSegmentKind::CrateKw | ast::PathSegmentKind::SelfKw | ast::PathSegmentKind::SuperKw) => {
                Some(Group::Local)
            },
            _ => resolve(&path),
        };

        return group.ok_or(UNRESOLVED);
    }

    let list = tree.use_tree_list().ok_or(UNRESOLVED)?;
    let groups = list
        .use_trees()
        .map(|tree| classify(&tree, resolve))
        .collect::<anyhow::Result<Vec<_>, _>>()?;

    let first = *groups.first().ok_or(UNRESOLVED)?;
    if groups.iter().all(|group| *group == first) {
        Ok(first)
    } else {
        Err(MIXED)
    }
}

#[cfg(test)]
mod tests {
    use ra_ap_syntax::{
        AstNode,
        ast,
    };

    use super::Group;
    use crate::{
        diagnostic::RuleOutput,
        test_support::{
            apply,
            parse,
        },
    };

    fn check(source: &str) -> RuleOutput {
        let root = parse(source);
        super::analyze(
            &root,
            &|path: &ast::Path| {
                matches!(path.syntax().text().to_string().as_str(), "std" | "core" | "anyhow")
                    .then_some(Group::External)
            },
            &|_| true,
        )
    }

    #[test]
    fn orders_groups_without_changing_import_tokens() {
        let source = "use crate::{A as Alias, nested::*};\nmod child;\nuse std::{io, fmt};\n";
        let output = check(source);
        assert_eq!(output.issues.len(), 1);
        assert_eq!(output.issues[0].diagnostics.len(), 2);
        assert_eq!(
            apply(source, &output),
            "use std::{io, fmt};\n\nmod child;\n\nuse crate::{A as Alias, nested::*};\n"
        );
    }

    #[test]
    fn reorders_use_declarations_with_comments_without_changing_their_text() {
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
                "use /* local */ crate::A;\nuse /* external */ std::fmt;\n",
                "use /* external */ std::fmt;\n\nuse /* local */ crate::A;\n",
            ),
            (
                "use crate::A /* local */;\nuse std::fmt /* external */;\n",
                "use std::fmt /* external */;\n\nuse crate::A /* local */;\n",
            ),
        ] {
            let output = check(source);
            assert_eq!(output.issues.len(), 1, "{source}");
            let fixed = apply(source, &output);
            assert_eq!(fixed, expected);
            assert_eq!(check(&fixed), RuleOutput::default());
        }
    }

    #[test]
    fn known_enclosing_attributes_and_same_line_declarations_allow_edits() {
        for prefix in [
            "",
            "#![feature(rustc_private)]",
            "#[inline]",
            "#[rustfmt::skip]",
            "#[clippy::msrv = \"1.90.0\"]",
        ] {
            let source = format!("{prefix}\nfn run() {{ use crate::A; use std::fmt; }}\n");
            let output = check(&source);
            assert_eq!(output.issues.len(), 1, "{source}");
            assert_eq!(
                apply(&source, &output),
                source.replace("use crate::A; use std::fmt;", "use std::fmt;\n\nuse crate::A;"),
                "{source}"
            );
        }
    }

    #[test]
    fn movable_attributes_and_inner_doc_comments_allow_edits() {
        for (source, expected) in [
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
        ] {
            let output = check(source);
            assert_eq!(apply(source, &output), expected);
            assert_eq!(check(expected), RuleOutput::default());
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
            assert_eq!(check(&source).issues.is_empty(), excluded, "{source}");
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
            let output = check(source);
            assert!(!output.issues.is_empty(), "{source}");
            assert!(output.issues.iter().all(|issue| issue.fix.is_none()), "{source}");
            assert_eq!(apply(source, &output), source);
        }
    }

    #[test]
    fn mixed_or_unresolved_origins_are_diagnostic_only() {
        for source in ["use {std::io, crate::A};\n", "use unresolved::Value;\n"] {
            let output = check(source);
            assert_eq!(output.issues.len(), 1);
            assert!(output.issues[0].fix.is_none());
        }
    }

    #[test]
    fn inactive_unresolved_imports_block_fixes_without_a_diagnostic() {
        let source = "use crate::A;\nuse std::io;\n#[cfg(any())] use missing::Item;\n";
        let root = parse(source);
        let output = super::analyze(
            &root,
            &|path| (path.syntax().text() == "std").then_some(Group::External),
            &|node| !node.text().to_string().starts_with("#[cfg(any())]"),
        );

        assert_eq!(output.issues.len(), 1);
        assert_eq!(output.issues[0].diagnostics.len(), 1);
        assert!(output.issues[0].fix.is_none());
    }

    #[test]
    fn macro_tokens_are_skipped() {
        assert_eq!(
            check("macro_rules! generated { () => { use crate::A; use std::fmt; } }"),
            RuleOutput::default()
        );
    }

    #[test]
    fn cfg_and_lint_attributes_move_with_their_declarations() {
        let source = "use crate::A;\n#[cfg(unix)] mod linux;\n#[cfg(windows)] mod windows;\n#[allow(unused_imports)] use std::{/* inner */ io};\n";
        let root = parse(source);
        let output = super::analyze(
            &root,
            &|path| (path.syntax().text() == "std").then_some(Group::External),
            &|node| !node.text().to_string().starts_with("#[cfg(windows)]"),
        );

        assert_eq!(
            apply(source, &output),
            "#[allow(unused_imports)] use std::{/* inner */ io};\n\n#[cfg(unix)] mod linux;\n#[cfg(windows)] mod windows;\n\nuse crate::A;\n"
        );
    }
}
