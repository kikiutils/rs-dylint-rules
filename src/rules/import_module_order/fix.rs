use ra_ap_syntax::{
    AstNode,
    Direction,
    NodeOrToken,
    SyntaxElement,
    SyntaxKind,
    TextRange,
    ast::{
        self,
        HasVisibility,
    },
};

use super::analysis::{
    Entry,
    Group,
};
use crate::diagnostic::Edit;

pub(super) fn reorder(source: &str, entries: &[Entry]) -> Option<Edit> {
    let first = entries.first()?;
    let last = entries.last()?;
    let range = TextRange::new(first.node.text_range().start(), last.node.text_range().end());

    let mut declarations = entries.iter();
    if first
        .node
        .siblings_with_tokens(Direction::Next)
        .take_while(|element| range.contains_range(element.text_range()))
        .any(|element| match element {
            NodeOrToken::Node(node) => {
                declarations.next().is_none_or(|entry| entry.node != node)
                    || (source[node.text_range()].contains(['/', '#'])
                        && node.descendants_with_tokens().any(is_barrier))
            },
            token @ NodeOrToken::Token(_) => is_barrier(token),
        })
    {
        return None;
    }

    // A comment immediately before/after the region may belong to its edge item.
    for (entry, direction) in [(first, Direction::Prev), (last, Direction::Next)] {
        for sibling in entry.node.siblings_with_tokens(direction).skip(1) {
            match sibling {
                NodeOrToken::Token(token)
                    if token.kind() == SyntaxKind::WHITESPACE && token.text().matches('\n').nth(1).is_none() => {},
                other if other.kind() == SyntaxKind::COMMENT => return None,
                _ => break,
            }
        }
    }

    // Indentation is not inferred; rustfmt lays out the moved declarations.
    let ordered = [Group::External, Group::Module, Group::Local]
        .into_iter()
        .flat_map(|group| entries.iter().filter(move |entry| entry.group == group));

    let mut replacement = String::with_capacity(range.len().into());
    let mut previous = None;

    for entry in ordered {
        if let Some(group) = previous {
            replacement.push('\n');

            if group != entry.group {
                replacement.push('\n');
            }
        }

        replacement.push_str(&source[entry.node.text_range()]);
        previous = Some(entry.group);
    }

    Some(Edit {
        range,
        replacement: replacement.into(),
    })
}

fn is_barrier(element: SyntaxElement) -> bool {
    match element.kind() {
        SyntaxKind::COMMENT => !element
            .ancestors()
            .find_map(ast::Use::cast)
            .and_then(|import| use_declaration_range(&import))
            .is_some_and(|range| range.contains_range(element.text_range())),
        SyntaxKind::ATTR => element
            .into_node()
            .and_then(ast::Attr::cast)
            .and_then(|attribute| attribute.meta())
            .is_none_or(|meta| !movable_meta(meta)),
        SyntaxKind::DOC_COMMENT => true,
        _ => false,
    }
}

// macro_use and unknown attribute macros can affect later items.
fn movable_meta(meta: ast::Meta) -> bool {
    if let ast::Meta::CfgAttrMeta(cfg) = meta {
        return cfg.metas().all(movable_meta);
    }

    meta.simple_name().is_some_and(|name| {
        matches!(
            name.as_str(),
            "cfg" | "allow" | "warn" | "deny" | "forbid" | "expect" | "doc"
        )
    })
}

// The parser can attach ordinary leading comments to an import even when they describe its neighbour.
fn use_declaration_range(import: &ast::Use) -> Option<TextRange> {
    let start = match import.visibility() {
        Some(visibility) => visibility.syntax().text_range().start(),
        None => import.use_token()?.text_range().start(),
    };

    Some(TextRange::new(start, import.semicolon_token()?.text_range().end()))
}
