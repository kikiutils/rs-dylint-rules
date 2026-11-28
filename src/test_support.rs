use ra_ap_syntax::{
    AstNode,
    Edition,
    SyntaxNode,
    ast,
};

use crate::diagnostic::RuleOutput;

pub(crate) fn parse(source: &str) -> SyntaxNode {
    match crate::source::parse(source, Edition::Edition2024) {
        Ok(parsed) => parsed.syntax().clone(),
        Err(error) => panic!("{error}"),
    }
}

// The first name reference spelled `name`; the returned node keeps the tree alive.
pub(crate) fn name_ref(source: &str, name: &str) -> SyntaxNode {
    parse(source)
        .descendants()
        .filter_map(ast::NameRef::cast)
        .find(|reference| reference.text() == name)
        .unwrap_or_else(|| panic!("missing {name} in {source}"))
        .syntax()
        .clone()
}

pub(crate) fn apply(source: &str, output: &RuleOutput) -> String {
    let mut edits: Vec<_> = output
        .issues
        .iter()
        .filter_map(|issue| issue.fix.as_ref())
        .flatten()
        .collect();

    edits.sort_by_key(|edit| std::cmp::Reverse(edit.range.start()));
    let mut fixed = source.to_owned();
    for edit in edits {
        fixed.replace_range(std::ops::Range::<usize>::from(edit.range), &edit.replacement);
    }

    fixed
}
