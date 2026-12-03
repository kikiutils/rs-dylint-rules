use ra_ap_syntax::{
    AstNode,
    SyntaxKind,
    SyntaxNode,
    SyntaxToken,
    TextRange,
    TextSize,
    ast,
};

use crate::{
    diagnostic::{
        Edit,
        Issue,
    },
    syntax,
};

rustc_lint_defs::declare_lint! { pub KIKI_STATEMENT_PADDING, Warn, "separate multi-line statements and adjacent items with blank lines" }

// Purely syntactic: the whole module source, including cfg-disabled code.
pub(super) fn analyze(root: &SyntaxNode, source: &str, mut report: impl FnMut(Issue)) {
    // Each nested list opens with a brace. Jump past whole literals and comments
    // so their contents cannot become scopes.
    let mut offset = 0;
    let lists = std::iter::from_fn(|| {
        let start = offset + source[offset..].find('{')?;
        let range = TextRange::at(TextSize::of(&source[..start]), 1.into());
        let token = root.covering_element(range).into_token()?;
        offset = token.text_range().end().into();
        Some(token)
    })
    .filter(|token| token.kind() == SyntaxKind::L_CURLY)
    .filter_map(|token| token.parent())
    .filter(|scope| {
        matches!(
            scope.kind(),
            SyntaxKind::ITEM_LIST | SyntaxKind::ASSOC_ITEM_LIST | SyntaxKind::EXTERN_ITEM_LIST | SyntaxKind::STMT_LIST
        )
    });

    for scope in std::iter::once(root.clone()).chain(lists) {
        let mut current = None;

        for next in scope.children() {
            let next = is_padding_element(&next).then_some(next);
            if let (Some(current), Some(next)) = (&current, &next)
                && let Some(issue) = check_pair(source, current, next)
            {
                report(issue);
            }

            current = next;
        }
    }
}

fn check_pair(source: &str, current: &SyntaxNode, next: &SyntaxNode) -> Option<Issue> {
    let item = ast::Item::can_cast(current.kind());
    let needs_multiline = !item || (is_const_static_or_type_alias(current) && is_const_static_or_type_alias(next));
    if needs_multiline && !has_multiline_content(source, current) {
        return None;
    }

    // Splitting a line is a layout decision, so same-line neighbours are only diagnosed.
    let fix = if let Some((whitespace, newline)) = padding_whitespace(current) {
        let text = whitespace.text();
        if text[newline + 1..].contains('\n') {
            return None;
        }

        let offset = whitespace.text_range().start() + TextSize::of(&text[..=newline]);
        Some(Edit {
            range: TextRange::empty(offset),
            replacement: "\n".into(),
        })
    } else {
        None
    };

    // Do not highlight ordinary leading comments, which may actually trail the
    // previous element. Attributes and doc comments remain part of the item.
    let start = current
        .children_with_tokens()
        .find(|element| !matches!(element.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT))
        .map_or(current.text_range().start(), |element| element.text_range().start());

    let message = match (item, fix.is_some()) {
        (true, true) => "expected a blank line after this item",
        (false, true) => "expected a blank line after this multi-line statement",
        (true, false) => "expected a blank line after this item; the next element starts on the same line",
        (false, false) => {
            "expected a blank line after this multi-line statement; the next element starts on the same line"
        },
    };

    Some(Issue::new(
        TextRange::new(start, current.text_range().end()),
        message,
        fix,
    ))
}

// The parser may attach a trailing comment to the next item. Only whitespace tokens can separate elements.
fn padding_whitespace(node: &SyntaxNode) -> Option<(SyntaxToken, usize)> {
    let mut token = node.last_token()?.next_token()?;
    loop {
        match token.kind() {
            SyntaxKind::WHITESPACE => {
                if let Some(newline) = token.text().find('\n') {
                    return Some((token, newline));
                }
            },
            SyntaxKind::COMMENT => {},
            _ => return None,
        }

        token = token.next_token()?;
    }
}

fn has_multiline_content(source: &str, node: &SyntaxNode) -> bool {
    let range = node.text_range();
    let Some((before, _)) = source[range].rsplit_once('\n') else {
        return false;
    };

    // Expression-statement attributes are stored on the expression itself.
    let expression = ast::ExprStmt::cast(node.clone()).and_then(|statement| statement.expr());
    let content = expression.as_ref().map_or(node, AstNode::syntax);
    let start = content
        .children_with_tokens()
        .find(|element| {
            !matches!(
                element.kind(),
                SyntaxKind::ATTR | SyntaxKind::WHITESPACE | SyntaxKind::COMMENT | SyntaxKind::DOC_COMMENT
            )
        })
        .map_or(content.text_range().start(), |element| element.text_range().start());

    start <= range.start() + TextSize::of(before)
}

fn is_padding_element(node: &SyntaxNode) -> bool {
    match node.kind() {
        SyntaxKind::ATTR | SyntaxKind::DOC_COMMENT | SyntaxKind::USE | SyntaxKind::EXTERN_CRATE => false,
        SyntaxKind::MODULE => syntax::has_child(node, SyntaxKind::ITEM_LIST),
        _ => true,
    }
}

fn is_const_static_or_type_alias(node: &SyntaxNode) -> bool {
    matches!(
        node.kind(),
        SyntaxKind::CONST | SyntaxKind::STATIC | SyntaxKind::TYPE_ALIAS
    )
}

#[cfg(test)]
mod tests {
    use ra_ap_syntax::{
        TextRange,
        TextSize,
    };

    use crate::{
        diagnostic::{
            Edit,
            Issue,
        },
        test_support::parse,
    };

    fn check(source: &str) -> Vec<Issue> {
        let mut issues = Vec::new();
        super::analyze(&parse(source), source, |issue| issues.push(issue));
        issues
    }

    fn apply_fixes(source: &str) -> String {
        let mut edits: Vec<_> = check(source).into_iter().filter_map(|issue| issue.fix).collect();
        edits.sort_by_key(|edit| std::cmp::Reverse(edit.range.start()));
        let mut fixed = source.to_owned();
        for edit in edits {
            fixed.replace_range(std::ops::Range::<usize>::from(edit.range), &edit.replacement);
        }

        fixed
    }

    #[test]
    fn inserts_missing_blank_lines() {
        for (source, expected) in [
            (
                "/* 左 { */ const TEXT: &str = r\"字 {{\";\n\nfn outer() {\n    fn a() {}\n    fn b() {}\n}\n",
                "/* 左 { */ const TEXT: &str = r\"字 {{\";\n\nfn outer() {\n    fn a() {}\n\n    fn b() {}\n}\n",
            ),
            (
                "unsafe extern \"C\" {\n    fn a();\n    fn b();\n}\n",
                "unsafe extern \"C\" {\n    fn a();\n\n    fn b();\n}\n",
            ),
            (
                "trait T {\n    fn a(&self) {\n        work();\n    }\n    fn b(&self) {}\n}\n",
                "trait T {\n    fn a(&self) {\n        work();\n    }\n\n    fn b(&self) {}\n}\n",
            ),
            (
                "fn f() {\n    let a = unsafe {\n        1\n    };\n    let b = async {\n        2\n    };\n    let c = const {\n        3\n    };\n    let _ = (a, b, c);\n}\n",
                "fn f() {\n    let a = unsafe {\n        1\n    };\n\n    let b = async {\n        2\n    };\n\n    let c = const {\n        3\n    };\n\n    let _ = (a, b, c);\n}\n",
            ),
            (
                "fn f(x: u8) -> u8 {\n    match x {\n        0 => {\n            let y = g(\n                1,\n            );\n            y\n        }\n        _ => 2,\n    }\n}\n",
                "fn f(x: u8) -> u8 {\n    match x {\n        0 => {\n            let y = g(\n                1,\n            );\n\n            y\n        }\n        _ => 2,\n    }\n}\n",
            ),
            (
                "#[cfg(any())]\nfn inactive() {\n    let v = vec![\n        1,\n    ];\n    drop(v);\n}\n",
                "#[cfg(any())]\nfn inactive() {\n    let v = vec![\n        1,\n    ];\n\n    drop(v);\n}\n",
            ),
            (
                "fn run(value: Option<u8>) {\n    if ready() {\n        work();\n    } else if waiting() {\n        wait();\n    } else {\n        stop();\n    }\n    finish();\n    let Some(value) = value else {\n        return;\n    };\n    let output = value\n        .method()\n        .finish();\n    consume(output);\n}\n",
                "fn run(value: Option<u8>) {\n    if ready() {\n        work();\n    } else if waiting() {\n        wait();\n    } else {\n        stop();\n    }\n\n    finish();\n    let Some(value) = value else {\n        return;\n    };\n\n    let output = value\n        .method()\n        .finish();\n\n    consume(output);\n}\n",
            ),
            (
                "fn a() {\n    work(\n        1,\n    );\n    // about b\n    #[allow(unused)]\n    let b = 2;\n}\n",
                "fn a() {\n    work(\n        1,\n    );\n\n    // about b\n    #[allow(unused)]\n    let b = 2;\n}\n",
            ),
            (
                "fn a() {} // trailing\nfn b() {}\n",
                "fn a() {} // trailing\n\nfn b() {}\n",
            ),
            (
                "fn a() {} /* trailing\n\ncomment */\nfn b() {}\n",
                "fn a() {} /* trailing\n\ncomment */\n\nfn b() {}\n",
            ),
            (
                "fn a() {} /* trailing\ncomment */ /* last */ // final\n// about b\n#[allow(unused)]\nfn b() {}\n",
                "fn a() {} /* trailing\ncomment */ /* last */ // final\n\n// about b\n#[allow(unused)]\nfn b() {}\n",
            ),
            (
                "fn a() {}\n/* about\n\nb */\nfn b() {}\n",
                "fn a() {}\n\n/* about\n\nb */\nfn b() {}\n",
            ),
            (
                "fn f() {\n    work(\n        1,\n    ); /* trailing\n    comment */\n    next();\n}\n",
                "fn f() {\n    work(\n        1,\n    ); /* trailing\n    comment */\n\n    next();\n}\n",
            ),
            (
                "fn f() {\n    work(\n        1,\n    ); /* trailing\n\n    comment */\n    next();\n}\n",
                "fn f() {\n    work(\n        1,\n    ); /* trailing\n\n    comment */\n\n    next();\n}\n",
            ),
            (
                "fn f() {\n    work(\n        1,\n    ); // trailing\n    // about next\n    next();\n}\n",
                "fn f() {\n    work(\n        1,\n    ); // trailing\n\n    // about next\n    next();\n}\n",
            ),
            (
                "#[allow(dead_code)]\nconst A: &[u8] = &[\n    1,\n];\nconst B: u8 = 2;\n",
                "#[allow(dead_code)]\nconst A: &[u8] = &[\n    1,\n];\n\nconst B: u8 = 2;\n",
            ),
            (
                "fn run() {\n    #[allow(unused)]\n    work(\n        1,\n    );\n    finish();\n}\n",
                "fn run() {\n    #[allow(unused)]\n    work(\n        1,\n    );\n\n    finish();\n}\n",
            ),
        ] {
            assert_eq!(apply_fixes(source), expected, "{source}");
            assert!(check(expected).is_empty(), "{expected}");
        }
    }

    #[test]
    fn reports_exact_item_diagnostics_and_fixes() {
        for (source, start, offset) in [
            ("fn one() {} fn two() {}\n", 0, None),
            ("fn one() {} /* trailing */ fn two() {}\n", 0, None),
            ("fn one() {} /* trailing\n*/ fn two() {}\n", 0, None),
            ("fn one() {} /// about two\nfn two() {}\n", 0, None),
            ("fn one() {} /** about two */ fn two() {}\n", 0, None),
            ("fn one() {}\nfn two() {}\n", 0, Some(12)),
            ("fn one() {} // trailing\nfn two() {}\n", 0, Some(24)),
            ("// about one\nfn one() {}\nfn two() {}\n", 13, Some(25)),
        ] {
            let message = if offset.is_some() {
                "expected a blank line after this item"
            } else {
                "expected a blank line after this item; the next element starts on the same line"
            };

            assert_eq!(
                check(source),
                [Issue {
                    range: TextRange::at(start.into(), 11.into()),
                    message: message.into(),
                    labels: vec![],
                    fix: offset.map(|offset| Edit {
                        range: TextRange::empty(TextSize::from(offset)),
                        replacement: "\n".into(),
                    }),
                }],
                "{source}"
            );
        }
    }

    #[test]
    fn a_multiline_statement_with_a_same_line_successor_is_diagnostic_only() {
        let prefix = "fn run() {\n    ";
        let statement = "work(\n        1,\n    );";
        let source = format!("{prefix}{statement} finish();\n}}\n");
        assert_eq!(
            check(&source),
            [Issue {
                range: TextRange::at(TextSize::of(prefix), TextSize::of(statement)),
                message:
                    "expected a blank line after this multi-line statement; the next element starts on the same line"
                        .into(),
                labels: vec![],
                fix: None,
            }],
        );
    }

    #[test]
    fn accepts_padded_single_line_and_exempt_elements() {
        for newline in ["\n", "\r\n"] {
            for source in [
                "fn a() {}\n\nfn b() {}\n",
                "fn a() {}\n \t\nfn b() {}\n",
                "fn a() {} // trailing\n\n/// about b\nfn b() {}\n",
                "fn a() {} /* trailing\n\ncomment */\n \t\nfn b() {}\n",
                "fn f() {\n    work(\n        1,\n    ); /* trailing\n    comment */\n\n    next();\n}\n",
                "use a::B;\nfn one() {}\nuse c::D;\nconst X: u8 = 1;\nconst Y: u8 = 2;\nmod m;\n",
                "fn f() {\n    println!(\"a\");\n    work();\n}\n",
                "/*!\n docs\n*/\nfn a() {}\n",
                "macro_rules! m {\n    () => {\n        fn a() {}\n        fn b() {}\n    };\n}\n",
                "#[allow(dead_code)]\nconst A: u8 = 1;\nconst B: u8 = 2;\n",
                "/// doc for C\nconst C: u8 = 3;\nconst D: u8 = 4;\n",
                "pub fn f() -> u8 {\n    #[allow(unused)]\n    let x = 1;\n    let y = 2;\n    x + y\n}\n",
                r#"pub static CONFIG_DIR: LazyLock<Path> = LazyLock::new(|| path!("/etc/{COMPANY_DIR_NAME}/{APP_DIR_NAME}"));
pub static DATA_DIR: LazyLock<Path> = LazyLock::new(|| path!("/var/lib/{COMPANY_DIR_NAME}/{APP_DIR_NAME}"));
pub static ENROLLMENT_CONTEXT_FILE: LazyLock<Path> =
    LazyLock::new(|| path!("/run/{COMPANY_DIR_NAME}/{APP_DIR_NAME}/{ENROLLMENT_CONTEXT_FILE_NAME}"));
"#,
                r#"pub(crate) const MINIMAL_EXECUTION: [(&str, &str); 2] = [("LC_ALL", "C"), ("PATH", MINIMAL_EXECUTION_PATH)];
pub(crate) const MINIMAL_EXECUTION_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
pub(crate) const PACKAGE_MANAGER_EXECUTION: [(&str, &str); 3] = [
    MINIMAL_EXECUTION[0],
    MINIMAL_EXECUTION[1],
    ("DEBIAN_FRONTEND", "noninteractive"),
];
"#,
                "type A = u8;\ntype B = (\n    u8,\n    u16,\n);\n",
                r#"fn run() {
    #[cfg(target_os = "linux")]
    process.process_group(0);
    let mut child = process
        .spawn()
        .map_err(|error| format!("failed to execute {}: {error}", command.display()))?;
}
"#,
                "fn run() {\n    #[allow(\n        unused\n    )]\n    process.process_group(0);\n    finish();\n}\n",
                "fn run() {\n    /// About the call.\n    work();\n    finish();\n}\n",
            ] {
                let source = source.replace('\n', newline);
                assert!(check(&source).is_empty(), "{source}");
            }
        }
    }
}
