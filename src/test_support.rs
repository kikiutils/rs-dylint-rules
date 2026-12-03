use ra_ap_syntax::{
    AstNode,
    Edition,
    SyntaxNode,
};

pub(crate) fn parse(source: &str) -> SyntaxNode {
    match crate::source::parse(source, Edition::Edition2024) {
        Ok(parsed) => parsed.syntax().clone(),
        Err(error) => panic!("{error}"),
    }
}
