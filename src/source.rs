use std::sync::Arc;

use anyhow::{
    Context,
    anyhow,
};
use pathkit::{
    Path,
    sync_fs_ops::SyncFsOps,
};
use ra_ap_syntax::{
    Edition,
    SourceFile,
    TextRange,
};
use rustc_lint::{
    LateContext,
    LintContext,
};
use rustc_span::Span;

pub(crate) struct Source {
    pub(crate) parsed: SourceFile,
    pub(crate) text: Arc<String>,
    file: Arc<rustc_span::SourceFile>,
}

impl Source {
    pub(crate) fn load(cx: &LateContext<'_>, path: &Path, anchor: Span) -> anyhow::Result<Self> {
        let file = cx.sess().source_map().lookup_source_file(anchor.lo());
        let disk = path
            .read_to_string_sync()
            .with_context(|| format!("Failed to read {path}"))?;

        let text = file
            .src
            .as_ref()
            .and_then(|loaded| {
                if file.normalized_pos.is_empty() {
                    (loaded.as_str() == disk).then(|| Arc::clone(loaded))
                } else {
                    // rustc keeps normalized text but hashes the original bytes.
                    file.src_hash.matches(&disk).then(|| Arc::new(disk))
                }
            })
            .with_context(|| format!("Source changed since rustc loaded {path}"))?;

        let edition = cx
            .sess()
            .edition()
            .as_str()
            .parse()
            .map_err(|error| anyhow!("Unsupported Rust edition: {error}"))?;

        let parsed =
            parse(&text, edition).with_context(|| format!("Cannot parse {path} as a Rust item source file"))?;

        Ok(Self { parsed, text, file })
    }

    pub(crate) fn span(&self, range: TextRange) -> Span {
        Span::with_root_ctxt(
            self.file.normalized_byte_pos(range.start().into()),
            self.file.normalized_byte_pos(range.end().into()),
        )
    }
}

pub(crate) fn parse(text: &str, edition: Edition) -> anyhow::Result<SourceFile> {
    // Three ASCII spaces let the parser skip the UTF-8 BOM without shifting byte ranges.
    let padded;
    let input = if let Some(rest) = text.strip_prefix('\u{feff}') {
        padded = format!("   {rest}");
        &padded
    } else {
        text
    };

    SourceFile::parse(input, edition)
        .ok()
        .map_err(|errors| anyhow!("{errors:?}"))
}

#[cfg(test)]
mod tests {
    use ra_ap_syntax::{
        AstNode,
        Edition,
        SourceFile,
        ast,
    };

    #[test]
    fn bom_and_crlf_preserve_original_offsets() -> anyhow::Result<()> {
        for newline in ["\n", "\r\n"] {
            let text = format!("\u{feff}// 型別{newline}fn first() {{}}{newline}fn second() {{}}{newline}");
            let parsed = super::parse(&text, Edition::Edition2024)?;
            let functions: Vec<_> = parsed.syntax().children().filter_map(ast::Fn::cast).collect();
            assert_eq!(functions.len(), 2);
            for function in functions {
                let Some(keyword) = function.fn_token() else {
                    panic!("missing fn keyword")
                };

                assert_eq!(&text[keyword.text_range()], "fn");
            }
        }

        Ok(())
    }

    #[test]
    fn malformed_source_reports_the_parse_error() {
        let source = "fn () {}";
        let edition = Edition::Edition2024;
        let diagnostics = SourceFile::parse(source, edition).errors();
        let missing_name = diagnostics.first().expect("parser diagnostic for the unnamed function");
        let error = super::parse(source, edition).expect_err("function without a name");
        assert!(error.to_string().contains(&missing_name.to_string()), "{error}");
    }
}
