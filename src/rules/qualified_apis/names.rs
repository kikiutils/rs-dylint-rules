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
use rustc_lint::LateContext;

use super::policy::Root;
use crate::syntax;

// Whether a fix may start with `root::`. Other crates are always written out: a
// missing, renamed or re-export-only dependency must then be declared directly.
// The sysroot crates cannot be added that way, so they must already be in scope.
pub(super) fn available(cx: &LateContext<'_>, root: &Root) -> bool {
    if !matches!(root.name, "std" | "core" | "alloc") {
        return true;
    }

    root.krate.is_some_and(|krate| {
        cx.tcx.crate_name(krate).as_str() == root.name
            && (root.name == "core" || matches!(cx.tcx.extern_crate(krate), Some(entry) if entry.is_direct()))
    })
}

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
                imports(&tree, name, "", &|_| None)
                    || tree
                        .syntax()
                        .descendants()
                        .filter_map(ast::UseTree::cast)
                        .any(|tree| tree.star_token().is_some())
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
            return import
                .use_tree()
                .is_some_and(|tree| imports(&tree, name, "", type_import));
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

// `route` is the path accumulated from enclosing use trees.
fn imports(tree: &ast::UseTree, name: &str, route: &str, type_import: &impl Fn(TextRange) -> Option<bool>) -> bool {
    let path = tree
        .path()
        .map(|path| path.syntax().text().to_string().replace(char::is_whitespace, ""));

    let route = match (route.is_empty(), path) {
        (_, None) => route.to_owned(),
        (true, Some(path)) => path,
        (false, Some(path)) => format!("{route}::{path}"),
    };

    if let Some(list) = tree.use_tree_list() {
        return list.use_trees().any(|tree| imports(&tree, name, &route, type_import));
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

    let last = tree
        .path()
        .and_then(|path| path.segment())
        .map(|segment| segment.syntax().text_range());

    last.and_then(type_import) != Some(false)
}

fn unraw(name: &str) -> &str {
    name.strip_prefix("r#").unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use ra_ap_syntax::{
        AstNode,
        ast,
    };

    use crate::test_support::parse;

    // The use site is the path `marker`; imports named `value_import` bind values only.
    fn shadowed(source: &str) -> bool {
        let root = parse(source);
        let path = root
            .descendants()
            .filter_map(ast::NameRef::cast)
            .find(|name| name.text() == "marker")
            .unwrap_or_else(|| panic!("missing marker in {source}"));

        super::shadowed(path.syntax(), "toml", &|range| {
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
        let marked = |source: &str| {
            let root = parse(source);
            let path = root
                .descendants()
                .filter_map(ast::NameRef::cast)
                .find(|name| name.text() == "marker")
                .unwrap_or_else(|| panic!("missing marker in {source}"));

            super::cfg_imported(path.syntax(), "Mutex")
        };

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
