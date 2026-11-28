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
        Diagnostic,
        Edit,
        Issue,
        RuleOutput,
    },
    source::Source,
};

rustc_lint_defs::declare_lint! { pub KIKI_STATEMENT_PADDING, Warn, "separate multi-line statements and adjacent items with blank lines" }

// Purely syntactic: the whole module source, including cfg-disabled code.
pub(super) fn analyze(source: &Source) -> RuleOutput {
    analyze_syntax(source.parsed.syntax(), &source.text)
}

// Only layout is changed: trailing comments stay with the current element,
// while leading comments and attributes stay with the next one.
fn analyze_syntax(root: &SyntaxNode, source: &str) -> RuleOutput {
    let mut output = RuleOutput::default();

    for scope in root.descendants().filter(|node| {
        matches!(
            node.kind(),
            SyntaxKind::SOURCE_FILE
                | SyntaxKind::ITEM_LIST
                | SyntaxKind::ASSOC_ITEM_LIST
                | SyntaxKind::EXTERN_ITEM_LIST
                | SyntaxKind::STMT_LIST
        )
    }) {
        let children: Vec<_> = scope.children().collect();
        for pair in children.windows(2) {
            check_pair(source, &pair[0], &pair[1], &mut output);
        }
    }

    output
}

fn check_pair(source: &str, current: &SyntaxNode, next: &SyntaxNode, output: &mut RuleOutput) {
    if !is_element(current)
        || !is_element(next)
        || is_use_or_mod_declaration(current)
        || is_use_or_mod_declaration(next)
    {
        return;
    }

    // Do not highlight ordinary leading comments, which may actually trail the
    // previous element. Attributes and doc comments remain part of the item.
    let start = current
        .children_with_tokens()
        .find(|element| !matches!(element.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT))
        .map_or(current.text_range().start(), |element| element.text_range().start());

    let current_range = TextRange::new(start, current.text_range().end());
    let multiline = is_multiline(source, current);
    if is_const_static_or_type_alias(current) && !multiline && is_const_static_or_type_alias(next) {
        return;
    }

    let item = ast::Item::can_cast(current.kind());
    if !multiline && !item {
        return;
    }

    let message = if item {
        "expected a blank line after this item"
    } else {
        "expected a blank line after this multi-line statement"
    };

    // Splitting a line is a layout decision, so same-line neighbours are only diagnosed.
    let Some((whitespace, newline)) = padding_whitespace(current) else {
        output.report(Diagnostic {
            range: current_range,
            message: format!("{message}; the next element starts on the same line"),
        });

        return;
    };

    let text = whitespace.text();
    if text[newline + 1..].contains('\n') {
        return;
    }

    let offset = whitespace.text_range().start() + TextSize::of(&text[..=newline]);

    output.issues.push(Issue {
        diagnostics: vec![Diagnostic {
            range: current_range,
            message: message.to_owned(),
        }],
        fix: Some(vec![Edit {
            range: TextRange::empty(offset),
            replacement: "\n".to_owned(),
        }]),
    });
}

// Walk tokens rather than node ranges: the parser may attach a trailing comment
// to the next item. Only whitespace outside comments can separate elements.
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

// Attributes and comments belong to the element that follows them, so they do
// not make a single-line element multi-line.
fn is_multiline(source: &str, node: &SyntaxNode) -> bool {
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

    source[TextRange::new(start, node.text_range().end())].contains('\n')
}

fn is_element(node: &SyntaxNode) -> bool {
    !matches!(node.kind(), SyntaxKind::ATTR | SyntaxKind::DOC_COMMENT)
}

fn is_use_or_mod_declaration(node: &SyntaxNode) -> bool {
    match node.kind() {
        SyntaxKind::USE | SyntaxKind::EXTERN_CRATE => true,
        SyntaxKind::MODULE => ast::Module::cast(node.clone()).is_some_and(|module| module.item_list().is_none()),
        _ => false,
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
            Diagnostic,
            Edit,
            Issue,
            RuleOutput,
        },
        test_support::{
            apply,
            parse,
        },
    };

    fn check(source: &str) -> RuleOutput {
        let root = parse(source);
        super::analyze_syntax(&root, source)
    }

    fn assert_fixed(source: &str, expected: &str) {
        assert_eq!(apply(source, &check(source)), expected, "{source}");
        assert_eq!(check(expected), RuleOutput::default(), "{expected}");
    }

    #[test]
    fn pads_multiline_statements_and_items_in_nested_scopes_and_is_idempotent() {
        for (source, expected) in [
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
        ] {
            assert_fixed(source, expected);
        }
    }

    #[test]
    fn keeps_comments_and_attributes_with_the_following_element() {
        let source =
            "fn a() {\n    work(\n        1,\n    );\n    // about b\n    #[allow(unused)]\n    let b = 2;\n}\n";

        assert_fixed(
            source,
            "fn a() {\n    work(\n        1,\n    );\n\n    // about b\n    #[allow(unused)]\n    let b = 2;\n}\n",
        );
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
                RuleOutput {
                    issues: vec![Issue {
                        diagnostics: vec![Diagnostic {
                            range: TextRange::at(start.into(), 11.into()),
                            message: message.to_owned(),
                        }],
                        fix: offset.map(|offset| vec![Edit {
                            range: TextRange::empty(TextSize::from(offset)),
                            replacement: "\n".to_owned(),
                        }]),
                    }],
                },
                "{source}"
            );
        }
    }

    #[test]
    fn pads_outside_comments_and_preserves_trailing_and_leading_comments() {
        for (source, expected) in [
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
        ] {
            assert_fixed(source, expected);
        }
    }

    #[test]
    fn leaves_existing_blank_lines_outside_comments_alone() {
        for newline in ["\n", "\r\n"] {
            for source in [
                "fn a() {}\n\nfn b() {}\n",
                "fn a() {}\n \t\nfn b() {}\n",
                "fn a() {} // trailing\n\n/// about b\nfn b() {}\n",
                "fn a() {} /* trailing\n\ncomment */\n \t\nfn b() {}\n",
                "fn f() {\n    work(\n        1,\n    ); /* trailing\n    comment */\n\n    next();\n}\n",
            ] {
                let source = source.replace('\n', newline);
                assert_eq!(check(&source), RuleOutput::default(), "{source}");
            }
        }
    }

    #[test]
    fn pads_after_complete_control_flow_and_method_chains() {
        assert_fixed(
            "fn run(value: Option<u8>) {\n    if ready() {\n        work();\n    } else if waiting() {\n        wait();\n    } else {\n        stop();\n    }\n    finish();\n    let Some(value) = value else {\n        return;\n    };\n    let output = value\n        .method()\n        .finish();\n    consume(output);\n}\n",
            "fn run(value: Option<u8>) {\n    if ready() {\n        work();\n    } else if waiting() {\n        wait();\n    } else {\n        stop();\n    }\n\n    finish();\n    let Some(value) = value else {\n        return;\n    };\n\n    let output = value\n        .method()\n        .finish();\n\n    consume(output);\n}\n",
        );
    }

    #[test]
    fn leaves_declarations_and_adjacent_single_line_constants_alone() {
        let source = "use a::B;\nfn one() {}\nuse c::D;\nconst X: u8 = 1;\nconst Y: u8 = 2;\nmod m;\n";
        assert_eq!(check(source), RuleOutput::default());
    }

    #[test]
    fn single_line_macro_statements_are_not_items() {
        let source = "fn f() {\n    println!(\"a\");\n    work();\n}\n";
        assert_eq!(check(source), RuleOutput::default());
    }

    #[test]
    fn inner_doc_comments_are_not_elements() {
        assert_eq!(check("/*!\n docs\n*/\nfn a() {}\n"), RuleOutput::default());
    }

    #[test]
    fn ignores_macro_rules_bodies() {
        let source = "macro_rules! m {\n    () => {\n        fn a() {}\n        fn b() {}\n    };\n}\n";
        assert_eq!(check(source), RuleOutput::default());
    }

    #[test]
    fn attributes_and_doc_comments_do_not_make_a_single_line_element_multiline() {
        for source in [
            "#[allow(dead_code)]\nconst A: u8 = 1;\nconst B: u8 = 2;\n",
            "/// doc for C\nconst C: u8 = 3;\nconst D: u8 = 4;\n",
            "pub fn f() -> u8 {\n    #[allow(unused)]\n    let x = 1;\n    let y = 2;\n    x + y\n}\n",
        ] {
            assert_eq!(check(source), RuleOutput::default(), "{source}");
        }

        let source = "#[allow(dead_code)]\nconst A: &[u8] = &[\n    1,\n];\nconst B: u8 = 2;\n";
        assert_fixed(
            source,
            "#[allow(dead_code)]\nconst A: &[u8] = &[\n    1,\n];\n\nconst B: u8 = 2;\n",
        );
    }

    #[test]
    fn single_line_constants_do_not_require_padding_before_multiline_constants() {
        for source in [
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
        ] {
            assert_eq!(check(source), RuleOutput::default(), "{source}");
        }
    }

    #[test]
    fn expression_attributes_do_not_make_single_line_statements_multiline() {
        for source in [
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
            assert_eq!(check(source), RuleOutput::default(), "{source}");
        }

        let source = "fn run() {\n    #[allow(unused)]\n    work(\n        1,\n    );\n    finish();\n}\n";
        assert_fixed(
            source,
            "fn run() {\n    #[allow(unused)]\n    work(\n        1,\n    );\n\n    finish();\n}\n",
        );
    }
}
