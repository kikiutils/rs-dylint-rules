use std::iter::successors;

use ra_ap_syntax::{
    AstNode,
    SyntaxKind,
    SyntaxNode,
    SyntaxToken,
    TextRange,
    ast,
};
use rustc_span::Symbol;

use super::{
    attributes,
    names,
    policy::Api,
};
use crate::{
    diagnostic::{
        Edit,
        Issue,
    },
    syntax,
};

pub(super) struct Access<'a> {
    pub(super) path_prefix_range: TextRange,
    pub(super) spelled: Symbol,
    pub(super) api: &'a Api,
    // A segment before the managed one names a local module, which may re-export
    // another API under other configurations.
    pub(super) via_local_module: bool,
}

pub(super) fn analyze(
    root: &SyntaxNode,
    mut accesses: Vec<Access<'_>>,
    derive: &impl Fn(TextRange) -> Option<&'static [&'static str]>,
    type_import: &impl Fn(TextRange) -> Option<bool>,
    local_module_segment: &impl Fn(TextRange) -> bool,
    mut report: impl FnMut(Issue),
) {
    accesses.sort_by_key(|access| access.path_prefix_range.start());
    let mut scopes = names::Scopes::new(
        accesses
            .iter()
            .map(|access| (access.api.root(), scope_lookup_name(access.spelled.as_str()))),
    );

    let mut protected = syntax::protected_by_attributes(|meta, attr| attributes::safe(meta, attr, derive));
    for access in &accesses {
        let spelled = access.spelled.as_str();
        let Some(spelling) = matching_node(root, access.path_prefix_range, spelled) else {
            continue;
        };

        let fix = match spelling {
            Spelling::Plain(node)
                if access.api.can_suggest_root
                    && !access.via_local_module
                    && node.ancestors().all(|node| match node.kind() {
                        SyntaxKind::ATTR | SyntaxKind::MACRO_RULES | SyntaxKind::MACRO_DEF => false,
                        _ => ast::MacroCall::cast(node).is_none_or(|call| expression_macro(&call)),
                    })
                    && !protected(&node)
                    && !unparsed_field_position(&node, access.path_prefix_range)
                    && !scopes.blocks_rewrite(
                        &node,
                        access.api.root(),
                        scope_lookup_name(spelled),
                        type_import,
                        local_module_segment,
                    ) =>
            {
                let full = access.api.full();
                Some(Edit {
                    range: access.path_prefix_range,
                    replacement: if shorthand_field(&node, access.path_prefix_range) {
                        format!("{spelled}: {full}")
                    } else {
                        full
                    }
                    .into(),
                })
            },
            _ => None,
        };

        report(Issue::new(access.path_prefix_range, access.api.message(), fix));
    }
}

enum Spelling {
    Plain(SyntaxNode),
    // A comment inside the path would be lost by a rewrite.
    Commented,
}

// Generated code can reuse a span for other tokens.
fn matching_node(root: &SyntaxNode, range: TextRange, spelled: &str) -> Option<Spelling> {
    let covering = root.covering_element(range);
    let node = covering.ancestors().next()?;
    let first = covering.into_token().or_else(|| {
        // A one-byte lookup uses Rowan's index even in macro arguments with thousands of siblings.
        let start = TextRange::at(range.start(), range.len().min(1.into()));
        node.covering_element(start).into_token()
    });

    let mut expected = spelled;
    let mut commented = false;
    for token in successors(first, SyntaxToken::next_token)
        .take_while(|token| token.text_range().start() < range.end())
        .filter(|token| range.contains_range(token.text_range()))
    {
        match token.kind() {
            SyntaxKind::WHITESPACE => {},
            SyntaxKind::COMMENT => commented = true,
            _ => expected = expected.strip_prefix(token.text())?,
        }
    }

    expected.is_empty().then(|| {
        if commented {
            Spelling::Commented
        } else {
            Spelling::Plain(node)
        }
    })
}

// `Type { name }` must keep its field name once the value becomes a longer path.
fn shorthand_field(node: &SyntaxNode, range: TextRange) -> bool {
    node.ancestors()
        .find_map(ast::PathExpr::cast)
        .filter(|expression| expression.syntax().text_range() == range)
        .and_then(|expression| ast::RecordExprField::cast(expression.syntax().parent()?))
        .is_some_and(|field| field.colon_token().is_none())
}

// Macro arguments stay unparsed, so `{ name }` or `, name,` may be a shorthand field there.
fn unparsed_field_position(node: &SyntaxNode, range: TextRange) -> bool {
    let neighbour = |token: Option<SyntaxToken>, step: fn(&SyntaxToken) -> Option<SyntaxToken>| {
        successors(token.as_ref().and_then(step), step)
            .find(|token| !token.kind().is_trivia())
            .map(|token| token.kind())
    };

    node.kind() == SyntaxKind::TOKEN_TREE
        && matches!(
            neighbour(
                node.token_at_offset(range.start()).right_biased(),
                SyntaxToken::prev_token
            ),
            Some(SyntaxKind::L_CURLY | SyntaxKind::COMMA)
        )
        && matches!(
            neighbour(node.token_at_offset(range.end()).left_biased(), SyntaxToken::next_token),
            Some(SyntaxKind::R_CURLY | SyntaxKind::COMMA)
        )
}

// Macros that parse their input as Rust expressions or patterns. Others may match
// tokens literally, where a longer path stops matching. Identified by name only.
const EXPRESSION_MACROS: &[&str] = &[
    "assert",
    "assert_eq",
    "assert_ne",
    "bail",
    "anyhow",
    "dbg",
    "debug",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "ensure",
    "eprint",
    "eprintln",
    "error",
    "format",
    "format_args",
    "info",
    "join",
    "json",
    "matches",
    "panic",
    "print",
    "println",
    "select",
    "todo",
    "trace",
    "try_join",
    "unimplemented",
    "unreachable",
    "vec",
    "warn",
    "write",
    "writeln",
];

fn expression_macro(call: &ast::MacroCall) -> bool {
    call.path()
        .and_then(|path| path.segment())
        .and_then(|segment| segment.name_ref())
        .is_some_and(|name| EXPRESSION_MACROS.contains(&name.text()))
}

fn scope_lookup_name(spelled: &str) -> Option<&str> {
    let spelled = spelled.strip_prefix("self::").unwrap_or(spelled);
    let first = spelled.split("::").next()?;
    (!first.is_empty() && !matches!(first, "crate" | "super")).then_some(first)
}

#[cfg(test)]
mod tests {
    use ra_ap_syntax::{
        TextRange,
        TextSize,
    };

    use crate::test_support::parse;

    #[test]
    fn a_span_matches_only_when_it_covers_exactly_the_spelled_tokens() {
        for (source, covered, expected) in [
            ("fn f() { proc::id(); }", "proc::id", Some(false)),
            ("fn f(_: proc<u8>) {}", "proc", Some(false)),
            ("fn f() { proc ::\n    id(); }", "proc ::\n    id", Some(false)),
            (
                "fn f() { /* 註解 */ proc /* origin */ ::id(); }",
                "proc /* origin */ ::id",
                Some(true),
            ),
            ("fn f() { other::id(); }", "other::id", None),
            ("fn f() { proc::id(); }", "roc::id", None),
            ("fn f() { proc::id(); }", "proc::id()", None),
        ] {
            let spelled = if covered == "proc" { "proc" } else { "proc::id" };
            let start = source.find(covered).and_then(|start| TextSize::try_from(start).ok());
            let range = TextRange::at(
                start.expect("the source contains the covered text"),
                TextSize::of(covered),
            );

            let matched = super::matching_node(&parse(source), range, spelled)
                .map(|spelling| matches!(spelling, super::Spelling::Commented));

            assert_eq!(matched, expected, "{source}");
        }
    }

    #[test]
    fn only_relative_paths_need_a_scope_lookup() {
        for (spelled, expected) in [
            ("Mutex", Some("Mutex")),
            ("sync::Mutex", Some("sync")),
            ("self::sync::Mutex", Some("sync")),
            ("crate::sync::Mutex", None),
            ("super::Mutex", None),
            ("::std::sync::Mutex", None),
        ] {
            assert_eq!(super::scope_lookup_name(spelled), expected, "{spelled}");
        }
    }
}
