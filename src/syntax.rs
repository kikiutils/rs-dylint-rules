use ra_ap_syntax::{
    AstNode,
    SyntaxKind,
    SyntaxNode,
    TextRange,
    ast,
};

pub(crate) fn has_child(node: &SyntaxNode, kind: SyntaxKind) -> bool {
    node.green().children().any(|child| child.kind().0 == u16::from(kind))
}

// The parser attaches ordinary leading comments to the next element, even one that trails the
// previous line, so diagnostics start after them. Attributes and doc comments stay included.
pub(crate) fn range_after_comments(node: &SyntaxNode) -> TextRange {
    let start = node
        .children_with_tokens()
        .find(|element| !matches!(element.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT))
        .map_or(node.text_range().start(), |element| element.text_range().start());

    TextRange::new(start, node.text_range().end())
}

pub(crate) fn is_scope(node: &SyntaxNode) -> bool {
    matches!(
        node.kind(),
        SyntaxKind::STMT_LIST | SyntaxKind::ITEM_LIST | SyntaxKind::SOURCE_FILE
    )
}

// A source edit must also be safe in inactive cfg_attr branches.
pub(crate) fn inert_meta(meta: ast::Meta) -> bool {
    if let ast::Meta::CfgAttrMeta(meta) = meta {
        return meta.metas().all(inert_meta);
    }

    if let ast::Meta::UnsafeMeta(meta) = meta {
        return meta.meta().is_some_and(inert_meta);
    }

    if let Some(path) = meta.path()
        && path.qualifier().is_some()
    {
        // Tool attributes are inert. The known async macros re-emit function bodies.
        if path
            .first_segment()
            .and_then(|segment| segment.name_ref())
            .is_some_and(|name| matches!(name.text(), "rustfmt" | "clippy" | "diagnostic"))
        {
            return true;
        }

        let text = path.syntax().text();
        return text == "tokio::test" || text == "tokio::main" || text == "async_trait::async_trait";
    }

    meta.simple_name().is_some_and(|name| {
        matches!(
            name.as_str(),
            "cfg"
                | "allow"
                | "warn"
                | "deny"
                | "forbid"
                | "expect"
                | "doc"
                | "deprecated"
                | "must_use"
                | "non_exhaustive"
                | "repr"
                | "path"
                | "feature"
                | "no_std"
                | "no_implicit_prelude"
                | "recursion_limit"
                | "type_length_limit"
                | "crate_type"
                | "crate_name"
                | "windows_subsystem"
                | "macro_use"
                | "inline"
                | "cold"
                | "track_caller"
                | "no_mangle"
                | "export_name"
                | "link_section"
                | "link_name"
                | "link"
                | "used"
                | "target_feature"
                | "automatically_derived"
                | "macro_export"
                | "test"
                | "ignore"
                | "should_panic"
                // serde_with adds field attributes without rewriting their types.
                | "skip_serializing_none"
        )
    })
}

// Both rules visit candidates in source order. Their common ancestors need
// checking only once, and the cache stays bounded by nesting depth.
pub(crate) fn protected_by_attributes(safe: impl Fn(ast::Meta, &ast::Attr) -> bool) -> impl FnMut(&SyntaxNode) -> bool {
    let mut ancestors = Vec::new();
    let mut checked = Vec::new();
    move |site| {
        ancestors.clear();
        ancestors.extend(site.ancestors());
        for (depth, node) in ancestors.iter().rev().enumerate() {
            if checked.get(depth).is_none_or(|(previous, _)| previous != node) {
                checked.truncate(depth);
                let protected = has_child(node, SyntaxKind::ATTR)
                    && node
                        .children()
                        .filter_map(ast::Attr::cast)
                        .any(|attr| !attr.meta().is_some_and(|meta| safe(meta, &attr)));

                checked.push((node.clone(), protected));
            }

            if checked[depth].1 {
                return true;
            }
        }

        false
    }
}
