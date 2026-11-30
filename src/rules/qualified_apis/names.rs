use foldhash::HashSet;
use ra_ap_syntax::{
    AstNode,
    SyntaxKind,
    SyntaxNode,
    SyntaxNodePtr,
    TextRange,
    ast::{
        self,
        HasAttrs,
        HasName,
    },
};

use crate::syntax;

#[derive(Default)]
pub(super) struct Scopes<'a> {
    roots: HashSet<&'static str>,
    originals: HashSet<&'a str>,
    visited: HashSet<SyntaxNodePtr>,
    shadowed: HashSet<(SyntaxNodePtr, &'static str)>,
    conditional_or_reexported: HashSet<(SyntaxNodePtr, &'a str)>,
    conditional_globs: HashSet<SyntaxNodePtr>,
    route: String,
}

impl<'a> Scopes<'a> {
    pub(super) fn new(names: impl Iterator<Item = (&'static str, Option<&'a str>)>) -> Self {
        let mut scopes = Self::default();
        for (root, original) in names {
            scopes.roots.insert(root);
            scopes.originals.extend(original);
        }

        scopes
    }

    pub(super) fn blocks_rewrite(
        &mut self,
        node: &SyntaxNode,
        root: &str,
        original: Option<&str>,
        type_import: &impl Fn(TextRange) -> Option<bool>,
        local_module_segment: &impl Fn(TextRange) -> bool,
    ) -> bool {
        for scope in node.ancestors().filter(syntax::is_scope) {
            let ptr = SyntaxNodePtr::new(&scope);
            if self.visited.insert(ptr) {
                self.collect(&scope, ptr, type_import, local_module_segment);
            }

            if self.shadowed.contains(&(ptr, root))
                || original.is_some_and(|name| {
                    self.conditional_globs.contains(&ptr) || self.conditional_or_reexported.contains(&(ptr, name))
                })
            {
                return true;
            }

            if scope.kind() != SyntaxKind::STMT_LIST {
                break;
            }
        }

        false
    }

    fn collect(
        &mut self,
        scope: &SyntaxNode,
        ptr: SyntaxNodePtr,
        type_import: &impl Fn(TextRange) -> Option<bool>,
        local_module_segment: &impl Fn(TextRange) -> bool,
    ) {
        for item in scope.children().filter_map(ast::Item::cast) {
            let ast::Item::Use(import) = item else {
                if let Some(name) = declared_name(item).and_then(|name| self.roots.get(unraw(name.text()))) {
                    self.shadowed.insert((ptr, *name));
                }

                continue;
            };

            let Some(tree) = import.use_tree() else {
                continue;
            };

            let conditional = !self.originals.is_empty()
                && import.attrs().any(|attribute| {
                    matches!(
                        attribute.meta(),
                        Some(ast::Meta::CfgMeta(_) | ast::Meta::CfgAttrMeta(_))
                    )
                });

            imports(&tree, &mut self.route, &mut |leaf, name| {
                let Some(name) = name else {
                    if conditional {
                        self.conditional_globs.insert(ptr);
                    }

                    return;
                };

                // Value- and macro-namespace imports leave the crate path visible.
                if let Some(&name) = self.roots.get(name)
                    && last_segment(leaf).and_then(type_import) != Some(false)
                {
                    self.shadowed.insert((ptr, name));
                }

                // These bindings may resolve differently under other configurations.
                if let Some(&name) = self.originals.get(name)
                    && (conditional || reexported(leaf, local_module_segment))
                {
                    self.conditional_or_reexported.insert((ptr, name));
                }
            });
        }
    }
}

fn declared_name(item: ast::Item) -> Option<ast::Name> {
    match item {
        // `extern crate name;` binds the crate itself.
        ast::Item::ExternCrate(external) => {
            let bound = external.rename()?.name()?;
            external
                .name_ref()
                .is_none_or(|original| unraw(original.text()) != unraw(bound.text()))
                .then_some(bound)
        },
        ast::Item::Module(item) => item.name(),
        ast::Item::Struct(item) => item.name(),
        ast::Item::Enum(item) => item.name(),
        ast::Item::Union(item) => item.name(),
        ast::Item::Trait(item) => item.name(),
        ast::Item::TypeAlias(item) => item.name(),
        _ => None,
    }
}

fn imports(tree: &ast::UseTree, route: &mut String, visit: &mut impl FnMut(&ast::UseTree, Option<&str>)) {
    let len = route.len();
    if let Some(path) = tree.path() {
        if len != 0 {
            route.push_str("::");
        }

        path.syntax()
            .text()
            .for_each_chunk(|chunk| route.extend(chunk.chars().filter(|character| !character.is_whitespace())));
    }

    if let Some(list) = tree.use_tree_list() {
        for tree in list.use_trees() {
            imports(&tree, route, visit);
        }
    } else if tree.star_token().is_some() {
        visit(tree, None);
    } else {
        // `a::{self}` binds `a`, and `use name;` re-binds the crate itself.
        let route = route.strip_suffix("::self").unwrap_or(route);
        let mut visit_bound = |bound: &str| {
            let bound = unraw(bound);
            if route.trim_start_matches("::") != bound {
                visit(tree, Some(bound));
            }
        };

        if let Some(rename) = tree.rename() {
            if let Some(name) = rename.name() {
                visit_bound(name.text());
            }
        } else if let Some(bound) = route.rsplit("::").next() {
            visit_bound(bound);
        }
    }

    route.truncate(len);
}

fn reexported(leaf: &ast::UseTree, local_module_segment: &impl Fn(TextRange) -> bool) -> bool {
    leaf.syntax()
        .ancestors()
        .filter_map(ast::UseTree::cast)
        // `a::{self}` names `a`, which its parent tree already covers.
        .filter(|tree| !self_leaf(tree))
        .filter_map(|tree| tree.path())
        .any(|path| {
            path.segments()
                .any(|segment| local_module_segment(segment.syntax().text_range()))
        })
}

fn self_leaf(tree: &ast::UseTree) -> bool {
    tree.syntax()
        .parent()
        .is_some_and(|parent| parent.kind() == SyntaxKind::USE_TREE_LIST)
        && tree.path().is_some_and(|path| {
            path.qualifier().is_none() && path.segment().is_some_and(|segment| segment.self_token().is_some())
        })
}

fn last_segment(tree: &ast::UseTree) -> Option<TextRange> {
    tree.path()
        .and_then(|path| path.segment())
        .map(|segment| segment.syntax().text_range())
}

fn unraw(name: &str) -> &str {
    name.strip_prefix("r#").unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use crate::test_support::name_ref;

    // The use site is the path `marker`; imports named `value_import` bind values only.
    fn shadowed(source: &str) -> bool {
        super::Scopes::new([("toml", None)].into_iter()).blocks_rewrite(
            &name_ref(source, "marker"),
            "toml",
            None,
            &|range| (&source[range] == "value_import").then_some(false),
            &|_| false,
        )
    }

    #[test]
    fn local_items_and_imports_shadow_the_crate() {
        for source in [
            "mod toml {}\nfn f() { marker(); }",
            "struct toml;\nfn f() { marker(); }",
            "use other::config as toml;\nfn f() { marker(); }",
            "use other::{toml};\nfn f() { marker(); }",
            "use other::toml::{self};\nfn f() { marker(); }",
            "extern crate other as toml;\nfn f() { marker(); }",
            "fn f() { mod toml {} marker(); }",
            "fn f() { { use other::toml; } { use other::toml; marker(); } }",
        ] {
            assert!(shadowed(source), "{source}");
        }
    }

    #[test]
    fn matching_cfg_gated_imports_and_globs_block_rewrites() {
        for (source, expected) in [
            ("#[cfg(feature = \"a\")] use a::Mutex;\nfn f() { marker(); }", true),
            (
                "#[cfg_attr(all(), cfg(unix))] use a::{Mutex};\nfn f() { marker(); }",
                true,
            ),
            ("use a::Mutex;\nfn f() { marker(); }", false),
            ("#[cfg(unix)] use a::*;\nfn f() { marker(); }", true),
            ("#[cfg(unix)] use a::RwLock;\nfn f() { marker(); }", false),
        ] {
            let blocked = super::Scopes::new([("toml", Some("Mutex"))].into_iter()).blocks_rewrite(
                &name_ref(source, "marker"),
                "toml",
                Some("Mutex"),
                &|_| None,
                &|_| false,
            );

            assert_eq!(blocked, expected, "{source}");
        }
    }

    #[test]
    fn imports_of_the_name_through_a_local_module_count() {
        for (source, expected) in [
            ("use facade::Mutex;\nfn f() { marker(); }", true),
            ("use facade::{inner::Mutex};\nfn f() { marker(); }", true),
            ("use facade::RwLock;\nfn f() { marker(); }", false),
        ] {
            let blocked = super::Scopes::new([("toml", Some("Mutex"))].into_iter()).blocks_rewrite(
                &name_ref(source, "marker"),
                "toml",
                Some("Mutex"),
                &|_| None,
                &|range| &source[range] == "facade",
            );

            assert_eq!(blocked, expected, "{source}");
        }
    }

    #[test]
    fn cached_imports_apply_only_to_matching_names_in_the_same_module() {
        let source = r"
mod outer {
    #[cfg(unix)]
    use a::Mutex;
    fn first() { first(); }
    fn second() { second(); }
    mod nested { fn third() { third(); } }
}
";

        let mut scopes = super::Scopes::new([("toml", Some("Mutex")), ("toml", Some("Other"))].into_iter());
        let mut blocked = |marker, original| {
            scopes.blocks_rewrite(&name_ref(source, marker), "toml", Some(original), &|_| None, &|_| false)
        };

        assert!(!blocked("first", "Other"));
        assert!(blocked("second", "Mutex"));
        assert!(!blocked("third", "Mutex"));
    }

    #[test]
    fn the_crate_itself_values_and_outer_modules_do_not_shadow() {
        for source in [
            "use toml;\nfn f() { marker(); }",
            "use ::toml;\nfn f() { marker(); }",
            "extern crate toml;\nfn f() { marker(); }",
            "fn toml() {}\nconst toml: u8 = 0;\nfn f() { let toml = 0; marker(); }",
            "use other::toml::*;\nfn f() { marker(); }",
            "use other::toml as _;\nfn f() { marker(); }",
            "mod toml {}\nmod inner { fn f() { marker(); } }",
            "fn f() { { mod toml {} } marker(); }",
            "use other::value_import as toml;\nfn f() { marker(); }",
        ] {
            assert!(!shadowed(source), "{source}");
        }
    }
}
