use ra_ap_syntax::{
    AstNode,
    SyntaxKind,
    SyntaxNode,
    ast,
};

pub(crate) fn is_scope(node: &SyntaxNode) -> bool {
    matches!(
        node.kind(),
        SyntaxKind::STMT_LIST | SyntaxKind::ITEM_LIST | SyntaxKind::SOURCE_FILE
    )
}

// These attributes do not inspect the rewritten item tokens.
// Check every cfg_attr branch, including branches inactive in this compilation.
pub(crate) fn inert_meta(meta: ast::Meta) -> bool {
    if let ast::Meta::CfgAttrMeta(meta) = meta {
        return meta.metas().all(inert_meta);
    }

    if let ast::Meta::UnsafeMeta(meta) = meta {
        return meta.meta().is_some_and(inert_meta);
    }

    // Tool attributes such as `rustfmt::skip` are always multi-segment paths.
    if meta.path().is_some_and(|path| {
        path.qualifier().is_some()
            && path
                .first_segment()
                .and_then(|segment| segment.name_ref())
                .is_some_and(|name| matches!(name.text(), "rustfmt" | "clippy" | "diagnostic"))
    }) {
        return true;
    }

    // These re-emit function bodies as raw tokens inside async blocks.
    if meta.path().is_some_and(|path| {
        matches!(
            path.to_string().as_str(),
            "tokio::test" | "tokio::main" | "async_trait::async_trait"
        )
    }) {
        return true;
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
                // serde_with: only annotates Option fields and re-emits the item unchanged.
                | "skip_serializing_none"
        )
    })
}

pub(crate) fn protected(node: &SyntaxNode) -> bool {
    protected_with(node, |_| false)
}

pub(crate) fn protected_with(node: &SyntaxNode, extra_safe: impl Fn(&ast::Attr) -> bool) -> bool {
    node.ancestors().any(|node| {
        node.children()
            .filter_map(ast::Attr::cast)
            .any(|attribute| !attribute.meta().is_some_and(inert_meta) && !extra_safe(&attribute))
    })
}
