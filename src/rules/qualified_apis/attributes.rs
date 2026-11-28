use ra_ap_syntax::{
    AstNode,
    SyntaxKind,
    SyntaxNode,
    TextRange,
    ast,
};
use rustc_hir as hir;
use rustc_lint::LateContext;
use rustc_span::{
    Span,
    hygiene::{
        ExpnKind,
        MacroKind,
    },
};

use super::derives;
use crate::syntax;

// Derive expansions surface as impls whose expansion data names the derive and
// its call site, which is the derive path inside the original attribute. Derives
// on macro-generated items have a generated call site and are skipped.
pub(super) fn derive(
    cx: &LateContext<'_>,
    item: &hir::Item<'_>,
) -> Option<(Span, hir::HirId, &'static [&'static str])> {
    if !matches!(item.kind, hir::ItemKind::Impl(_)) {
        return None;
    }

    let expansion = item.span.ctxt().outer_expn_data();
    if !matches!(expansion.kind, ExpnKind::Macro(MacroKind::Derive, _)) || expansion.call_site.from_expansion() {
        return None;
    }

    let definition = expansion.macro_def_id?;
    let helpers = derives::helpers(
        cx.tcx.item_name(definition).as_str(),
        cx.tcx.crate_name(definition.krate).as_str(),
        cx.tcx.is_builtin_derived(item.owner_id.to_def_id()),
    )?;

    // The generated impl sits in the module of the deriving item.
    Some((expansion.call_site, item.hir_id(), helpers))
}

// Replacing a path keeps the item and attribute order, so known derives and their
// helpers are safe; unknown attribute macros may read the tokens literally.
pub(super) fn protected(node: &SyntaxNode, resolve: &impl Fn(TextRange) -> Option<&'static [&'static str]>) -> bool {
    syntax::protected_with(node, |attribute| {
        let owner = attribute.syntax().ancestors().find(|node| {
            ast::Struct::can_cast(node.kind()) || ast::Enum::can_cast(node.kind()) || ast::Union::can_cast(node.kind())
        });

        let helpers: Vec<_> = owner
            .iter()
            .flat_map(SyntaxNode::children)
            .filter_map(ast::Attr::cast)
            .filter_map(|attribute| attribute.meta())
            .flat_map(derive_paths)
            .filter_map(resolve)
            .flatten()
            .copied()
            .collect();

        attribute.meta().is_some_and(|meta| safe(meta, &helpers, resolve))
    })
}

fn safe(meta: ast::Meta, helpers: &[&str], resolve: &impl Fn(TextRange) -> Option<&'static [&'static str]>) -> bool {
    if let ast::Meta::CfgAttrMeta(cfg) = meta {
        return cfg.metas().all(|meta| safe(meta, helpers, resolve));
    }

    if let Some(paths) = derive_list(&meta) {
        return paths.into_iter().all(|range| resolve(range).is_some());
    }

    syntax::inert_meta(meta.clone()) || meta.simple_name().is_some_and(|name| helpers.contains(&name.as_str()))
}

fn derive_paths(meta: ast::Meta) -> Vec<TextRange> {
    if let ast::Meta::CfgAttrMeta(cfg) = meta {
        return cfg.metas().flat_map(derive_paths).collect();
    }

    derive_list(&meta).unwrap_or_default()
}

// Path ranges in `derive(...)`, or None when the attribute is not a plain derive list.
fn derive_list(meta: &ast::Meta) -> Option<Vec<TextRange>> {
    let ast::Meta::TokenTreeMeta(meta) = meta else {
        return None;
    };

    let path = meta
        .path()?
        .syntax()
        .text()
        .to_string()
        .replace(char::is_whitespace, "");

    if !matches!(
        path.as_str(),
        "derive" | "core::derive" | "std::derive" | "::core::derive" | "::std::derive"
    ) {
        return None;
    }

    let tree = meta.token_tree()?;
    let inner = TextRange::new(
        tree.l_paren_token()?.text_range().end(),
        tree.r_paren_token()?.text_range().start(),
    );

    let mut paths = Vec::new();
    let mut current: Option<TextRange> = None;
    for element in tree
        .syntax()
        .children_with_tokens()
        .filter(|element| inner.contains_range(element.text_range()))
    {
        if element.as_node().is_some() {
            return None;
        }

        match element.kind() {
            SyntaxKind::WHITESPACE | SyntaxKind::COMMENT | SyntaxKind::DOC_COMMENT => {},
            SyntaxKind::COMMA => paths.push(current.take()?),
            _ => current = Some(current.map_or(element.text_range(), |range| range.cover(element.text_range()))),
        }
    }

    paths.extend(current);
    Some(paths)
}

#[cfg(test)]
mod tests {
    use ra_ap_syntax::{
        AstNode,
        ast,
    };

    use crate::test_support::parse;

    fn protected(attributes: &str) -> bool {
        let source = format!("{attributes}\npub struct Value {{ field: JsonValue }}");
        let root = parse(&source);
        let name = root
            .descendants()
            .filter_map(ast::NameRef::cast)
            .find(|name| name.text() == "JsonValue")
            .unwrap_or_else(|| panic!("missing field type"));

        super::protected(name.syntax(), &|range| match &source[range] {
            "serde::Serialize" => Some(&["serde"]),
            "Debug" => Some(&[]),
            _ => None,
        })
    }

    #[test]
    fn known_derives_and_their_helpers_allow_path_replacement() {
        for attributes in [
            "#[derive(Debug, serde::Serialize)] #[serde(rename_all = \"camelCase\")]",
            "#[cfg_attr(all(), derive(serde::Serialize))] #[serde(rename_all = \"camelCase\")]",
            "#[cfg_attr(all(), derive(serde::Serialize), serde(rename_all = \"camelCase\"))]",
            "#[cfg_attr(all(), cfg_attr(all(), derive(serde::Serialize)))] #[cfg_attr(all(), serde(rename_all = \"camelCase\"))]",
        ] {
            assert!(!protected(attributes), "{attributes}");
        }
    }

    #[test]
    fn unknown_derives_attributes_and_unmatched_helpers_stay_protected() {
        for attributes in [
            "#[derive(other::Observe)]",
            "#[cfg_attr(all(), derive(Debug), serde(rename_all = \"camelCase\"))]",
            "#[derive(serde::Serialize)] #[observe]",
        ] {
            assert!(protected(attributes), "{attributes}");
        }
    }
}
