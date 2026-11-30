use std::iter::successors;

use ra_ap_syntax::{
    AstNode,
    NodeOrToken,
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
    // From the path start to the end of the managed segment.
    pub(super) range: TextRange,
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
    accesses.sort_by_key(|access| access.range.start());
    let mut scopes = names::Scopes::new(
        accesses
            .iter()
            .map(|access| (access.api.root(), first_segment(access.spelled.as_str()))),
    );

    let mut protected = syntax::protected_by_attributes(|meta, attr| attributes::safe(meta, attr, derive));
    for access in &accesses {
        let spelled = access.spelled.as_str();
        let Some((node, commented)) = matching_node(root, access.range, spelled) else {
            continue;
        };

        let rewritable = access.api.root_available
            && !access.via_local_module
            && !commented
            && node.ancestors().all(|node| match node.kind() {
                SyntaxKind::ATTR | SyntaxKind::MACRO_RULES | SyntaxKind::MACRO_DEF => false,
                _ => ast::MacroCall::cast(node).is_none_or(|call| expression_macro(&call)),
            })
            && !protected(&node)
            && !scopes.blocks_rewrite(
                &node,
                access.api.root(),
                first_segment(spelled),
                type_import,
                local_module_segment,
            );

        report(Issue::new(
            access.range,
            access.api.message(),
            rewritable.then(|| Edit {
                range: access.range,
                replacement: access.api.full().into(),
            }),
        ));
    }
}

// Generated code can reuse a span for other tokens.
fn matching_node(root: &SyntaxNode, range: TextRange, spelled: &str) -> Option<(SyntaxNode, bool)> {
    let (node, first) = match root.covering_element(range) {
        NodeOrToken::Node(node) => {
            let first = node.token_at_offset(range.start()).right_biased();
            (node, first)
        },
        NodeOrToken::Token(token) => (token.parent()?, Some(token)),
    };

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

    expected.is_empty().then_some((node, commented))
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

// The name the use site resolves through its own scope; `crate::`, `super::` and
// `::` paths start elsewhere.
fn first_segment(spelled: &str) -> Option<&str> {
    let spelled = spelled.strip_prefix("self::").unwrap_or(spelled);
    let first = spelled.split("::").next()?;
    (!first.is_empty() && !matches!(first, "crate" | "super")).then_some(first)
}
