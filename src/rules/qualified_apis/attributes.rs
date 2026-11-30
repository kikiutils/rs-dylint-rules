use ra_ap_syntax::{
    AstNode,
    SyntaxKind,
    TextRange,
    ast,
};

use crate::syntax;

// Replacing a path keeps the item and attribute order, so known derives and their
// helpers are safe; unknown attribute macros may read the tokens literally.
pub(super) fn safe(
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

    if let Some(known) = fold_derive_paths(&meta, true, |known, range| known && resolve(range).is_some()) {
        return known;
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
        .find(|node| matches!(node.kind(), SyntaxKind::STRUCT | SyntaxKind::ENUM | SyntaxKind::UNION))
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

    fold_derive_paths(&meta, false, |found, range| {
        found || resolve(range).is_some_and(|helpers| helpers.contains(&name))
    })
    .unwrap_or(false)
}

fn fold_derive_paths<T>(meta: &ast::Meta, mut result: T, mut fold: impl FnMut(T, TextRange) -> T) -> Option<T> {
    let ast::Meta::TokenTreeMeta(meta) = meta else {
        return None;
    };

    let mut path = meta.path()?.syntax().text().to_string();
    path.retain(|character| !character.is_whitespace());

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
            SyntaxKind::COMMA => result = fold(result, current.take()?),
            _ => current = Some(current.map_or(element.text_range(), |range| range.cover(element.text_range()))),
        }
    }

    if let Some(range) = current {
        result = fold(result, range);
    }

    Some(result)
}

#[cfg(test)]
mod tests {
    use crate::{
        syntax,
        test_support::name_ref,
    };

    fn protected(attributes: &str) -> bool {
        let source = format!("{attributes}\npub struct Value {{ field: JsonValue }}");
        let site = name_ref(&source, "JsonValue");
        let mut protected = syntax::protected_by_attributes(|meta, attr| {
            super::safe(meta, attr, &|range| match &source[range] {
                "serde::Serialize" => Some(&["serde"]),
                "Debug" => Some(&[]),
                _ => None,
            })
        });

        protected(&site)
    }

    #[test]
    fn only_known_derives_and_their_helpers_allow_path_replacement() {
        for (attributes, expected) in [
            (
                "#[derive(Debug, serde::Serialize)] #[serde(rename_all = \"camelCase\")]",
                false,
            ),
            (
                "#[derive(\n    Debug,\n    serde::Serialize,\n)] #[serde(rename_all = \"camelCase\")]",
                false,
            ),
            (
                "#[cfg_attr(all(), derive(serde::Serialize))] #[serde(rename_all = \"camelCase\")]",
                false,
            ),
            (
                "#[cfg_attr(all(), derive(serde::Serialize), serde(rename_all = \"camelCase\"))]",
                false,
            ),
            (
                "#[cfg_attr(all(), cfg_attr(all(), derive(serde::Serialize)))] #[cfg_attr(all(), serde(rename_all = \"camelCase\"))]",
                false,
            ),
            ("#[derive(other::Observe)]", true),
            (
                "#[cfg_attr(all(), derive(Debug), serde(rename_all = \"camelCase\"))]",
                true,
            ),
            ("#[derive(serde::Serialize)] #[observe]", true),
        ] {
            assert_eq!(protected(attributes), expected, "{attributes}");
        }
    }
}
