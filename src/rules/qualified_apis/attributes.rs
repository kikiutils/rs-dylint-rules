use foldhash::HashMap;
use ra_ap_syntax::{
    AstNode,
    SyntaxKind,
    SyntaxNode,
    SyntaxNodePtr,
    TextRange,
    ast,
};

use crate::syntax;

#[derive(Default)]
pub(super) struct Protection {
    scopes: HashMap<SyntaxNodePtr, bool>,
}

impl Protection {
    pub(super) fn protected(
        &mut self,
        node: &SyntaxNode,
        resolve: &impl Fn(TextRange) -> Option<&'static [&'static str]>,
    ) -> bool {
        node.ancestors().any(|node| {
            let protected = || protected_attrs(&node, resolve);
            if syntax::is_scope(&node) {
                *self.scopes.entry(SyntaxNodePtr::new(&node)).or_insert_with(protected)
            } else {
                protected()
            }
        })
    }
}

// Replacing a path keeps the item and attribute order, so known derives and their
// helpers are safe; unknown attribute macros may read the tokens literally.
fn protected_attrs(node: &SyntaxNode, resolve: &impl Fn(TextRange) -> Option<&'static [&'static str]>) -> bool {
    node.children()
        .filter_map(ast::Attr::cast)
        .any(|attribute| !attribute.meta().is_some_and(|meta| safe(meta, &attribute, resolve)))
}

fn safe(
    meta: ast::Meta,
    attribute: &ast::Attr,
    resolve: &impl Fn(TextRange) -> Option<&'static [&'static str]>,
) -> bool {
    if let ast::Meta::CfgAttrMeta(cfg) = meta {
        return cfg.metas().all(|meta| safe(meta, attribute, resolve));
    }

    if syntax::inert_meta(meta.clone()) {
        return true;
    }

    if let Some(paths) = derive_list(&meta) {
        return paths.into_iter().all(|range| resolve(range).is_some());
    }

    meta.simple_name()
        .is_some_and(|name| has_helper(attribute, name.as_str(), resolve))
}

fn has_helper(
    attribute: &ast::Attr,
    name: &str,
    resolve: &impl Fn(TextRange) -> Option<&'static [&'static str]>,
) -> bool {
    attribute
        .syntax()
        .ancestors()
        .find(|node| {
            ast::Struct::can_cast(node.kind()) || ast::Enum::can_cast(node.kind()) || ast::Union::can_cast(node.kind())
        })
        .is_some_and(|owner| {
            owner
                .children()
                .filter_map(ast::Attr::cast)
                .filter_map(|attribute| attribute.meta())
                .any(|meta| derive_has_helper(meta, name, resolve))
        })
}

fn derive_has_helper(
    meta: ast::Meta,
    name: &str,
    resolve: &impl Fn(TextRange) -> Option<&'static [&'static str]>,
) -> bool {
    if let ast::Meta::CfgAttrMeta(cfg) = meta {
        return cfg.metas().any(|meta| derive_has_helper(meta, name, resolve));
    }

    derive_list(&meta).is_some_and(|paths| {
        paths
            .into_iter()
            .filter_map(resolve)
            .any(|helpers| helpers.contains(&name))
    })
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
    use crate::test_support::name_ref;

    fn protected(attributes: &str) -> bool {
        let source = format!("{attributes}\npub struct Value {{ field: JsonValue }}");
        super::Protection::default().protected(&name_ref(&source, "JsonValue"), &|range| match &source[range] {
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
