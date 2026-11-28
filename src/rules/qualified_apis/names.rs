use ra_ap_syntax::{
    AstNode,
    SyntaxKind,
    SyntaxNode,
    TextRange,
    ast::{
        self,
        HasAttrs,
        HasName,
    },
};

use crate::syntax;

// Items and type-namespace imports in the enclosing blocks and module take
// precedence over the extern prelude. Glob imports and macro-generated items are
// not considered. `type_import` reports the namespace an import binds, keyed by
// the range of its last path segment; unknown imports count as shadowing.
pub(super) fn shadowed(node: &SyntaxNode, name: &str, type_import: &impl Fn(TextRange) -> Option<bool>) -> bool {
    in_scope(node, |item| binds(item, name, type_import))
}

// A name imported under `#[cfg]`, directly or through a glob, may resolve to
// another API in other configurations, so writing out the current target would pin it.
pub(super) fn cfg_imported(node: &SyntaxNode, name: &str) -> bool {
    in_scope(node, |item| {
        ast::Use::cast(item.clone()).is_some_and(|import| {
            import.attrs().any(|attribute| {
                matches!(
                    attribute.meta(),
                    Some(ast::Meta::CfgMeta(_) | ast::Meta::CfgAttrMeta(_))
                )
            }) && import.use_tree().is_some_and(|tree| {
                imports(&tree, name, "", &|_| true)
                    || tree
                        .syntax()
                        .descendants()
                        .filter_map(ast::UseTree::cast)
                        .any(|tree| tree.star_token().is_some())
            })
        })
    })
}

// A local module may re-export different APIs per configuration, so writing out
// the current target of a name imported through one would pin it. Glob imports
// are not considered. `local_module_segment` reports path segments naming a local module.
pub(super) fn reexported(node: &SyntaxNode, name: &str, local_module_segment: &impl Fn(TextRange) -> bool) -> bool {
    in_scope(node, |item| {
        ast::Use::cast(item.clone())
            .and_then(|import| import.use_tree())
            .is_some_and(|tree| {
                imports(&tree, name, "", &|leaf| {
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
                })
            })
    })
}

// Names visible at `node` from items of the enclosing blocks and module.
fn in_scope(node: &SyntaxNode, matches: impl Fn(&SyntaxNode) -> bool) -> bool {
    for scope in node.ancestors().filter(syntax::is_scope) {
        if scope.children().any(|item| matches(&item)) {
            return true;
        }

        if scope.kind() != SyntaxKind::STMT_LIST {
            break;
        }
    }

    false
}

fn binds(item: &SyntaxNode, name: &str, type_import: &impl Fn(TextRange) -> Option<bool>) -> bool {
    let Some(item) = ast::Item::cast(item.clone()) else {
        return false;
    };

    let declared = match item {
        ast::Item::Use(import) => {
            return import.use_tree().is_some_and(|tree| {
                imports(&tree, name, "", &|leaf| {
                    last_segment(leaf).and_then(type_import) != Some(false)
                })
            });
        },
        // `extern crate name;` binds the crate itself.
        ast::Item::ExternCrate(external) => {
            let original = external.name_ref().map(|original| unraw(original.text()).to_owned());
            let bound = external
                .rename()
                .and_then(|rename| rename.name())
                .map(|bound| unraw(bound.text()).to_owned());

            return bound.as_deref() == Some(name) && original.as_deref() != Some(name);
        },
        ast::Item::Module(item) => item.name(),
        ast::Item::Struct(item) => item.name(),
        ast::Item::Enum(item) => item.name(),
        ast::Item::Union(item) => item.name(),
        ast::Item::Trait(item) => item.name(),
        ast::Item::TypeAlias(item) => item.name(),
        _ => None,
    };

    declared.is_some_and(|declared| unraw(declared.text()) == name)
}

// Whether `tree` binds `name` through a leaf accepted by `binding`.
fn imports(tree: &ast::UseTree, name: &str, prefix: &str, binding: &impl Fn(&ast::UseTree) -> bool) -> bool {
    let path = tree
        .path()
        .map(|path| path.syntax().text().to_string().replace(char::is_whitespace, ""));

    let route = match (prefix.is_empty(), path) {
        (_, None) => prefix.to_owned(),
        (true, Some(path)) => path,
        (false, Some(path)) => format!("{prefix}::{path}"),
    };

    if let Some(list) = tree.use_tree_list() {
        return list.use_trees().any(|tree| imports(&tree, name, &route, binding));
    }

    if tree.star_token().is_some() {
        return false;
    }

    // `a::{self}` binds `a`.
    let route = route.strip_suffix("::self").unwrap_or(&route);
    let bound = match tree.rename() {
        Some(rename) => rename.name().map(|bound| unraw(bound.text()).to_owned()),
        None => route.rsplit("::").next().map(|last| unraw(last).to_owned()),
    };

    // `use name;` re-binds the crate itself.
    if bound.as_deref() != Some(name) || route.trim_start_matches("::") == name {
        return false;
    }

    binding(tree)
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
        super::shadowed(&name_ref(source, "marker"), "toml", &|range| {
            (&source[range] == "value_import").then_some(false)
        })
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
    fn only_cfg_gated_imports_of_the_name_count() {
        let marked = |source: &str| super::cfg_imported(&name_ref(source, "marker"), "Mutex");

        assert!(marked("#[cfg(feature = \"a\")] use a::Mutex;\nfn f() { marker(); }"));
        assert!(marked(
            "#[cfg_attr(all(), cfg(unix))] use a::{Mutex};\nfn f() { marker(); }"
        ));

        assert!(!marked("use a::Mutex;\nfn f() { marker(); }"));
        assert!(marked("#[cfg(unix)] use a::*;\nfn f() { marker(); }"));
        assert!(!marked("#[cfg(unix)] use a::RwLock;\nfn f() { marker(); }"));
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
