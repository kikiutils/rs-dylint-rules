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
    scopes: impl IntoIterator<Item = SyntaxNode>,
    source: &str,
    resolve: &impl Fn(&ast::PathSegment) -> Option<Group>,
    is_active: &impl Fn(&SyntaxNode) -> bool,
    mut report: impl FnMut(Issue),
) {
    let mut protected = syntax::protected_by_attributes(|meta, _| syntax::inert_meta(meta));
    for scope in scopes {
        check_scope(&scope, source, resolve, is_active, &mut protected, &mut report);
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
                            report(Issue::new(syntax::range_after_comments(node), message, None));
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
        misplaced.then(|| syntax::range_after_comments(&entry.node))
    });

    let Some(first) = violations.next() else { return };

    let fix = if has_unclassified_import || protected(scope) {
        None
    } else {
        reorder(source, &entries)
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
        ast,
    };

    use crate::test_support::parse;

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
            let root = parse(&format!("#[cfg({predicate})] mod tests;"));
            let module = root.children().find_map(ast::Module::cast).expect("module declaration");
            assert_eq!(super::is_test_only_module(&module), excluded, "{predicate}");
        }
    }
}
