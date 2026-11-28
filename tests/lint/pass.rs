use std::process;

use crate::support;

const SOURCE: &str = r"pub mod nested {
    use crate::nested::Value as Local;
    use std::fmt;
    pub struct Value;
    pub fn error() -> Result<(), fmt::Error> { Ok(()) }
}
";

// All rules share one lint pass; enabling them together must not change any rule's output.
#[test]
fn inline_module_diagnostics_match_when_rules_are_enabled_together() -> anyhow::Result<()> {
    let directory = support::fixture(SOURCE)?;
    support::dependency(&directory, support::ANYHOW)?;
    let combined = support::run_lints(&directory, false, support::LINTS)?;
    assert!(combined.status.success(), "{combined:?}");
    for lint in support::LINTS {
        let single = support::run(&directory, false, lint)?;
        assert!(single.status.success(), "{single:?}");
        let signature = |output: &process::Output| {
            support::diagnostics(output, lint)
                .into_iter()
                .map(|message| {
                    (
                        message["message"]["message"].clone(),
                        message["message"]["spans"].clone(),
                    )
                })
                .collect::<Vec<_>>()
        };

        let expected = signature(&single);
        assert!(!expected.is_empty(), "{lint}: {single:?}");
        assert_eq!(signature(&combined), expected, "{lint}");
    }

    Ok(())
}

#[test]
fn combined_fixes_converge_and_are_idempotent() -> anyhow::Result<()> {
    let directory = support::fixture(SOURCE)?;
    support::dependency(&directory, support::ANYHOW)?;
    for _ in 0..4 {
        let output = support::run_lints(&directory, true, support::LINTS)?;
        assert!(output.status.success(), "{output:?}");
        let checked = support::run_lints(&directory, false, support::LINTS)?;
        assert!(checked.status.success(), "{checked:?}");
        if support::LINTS.iter().all(|lint| !support::has_lint(&checked, lint)) {
            break;
        }
    }

    let fixed = support::source(&directory)?;
    assert_eq!(
        fixed,
        r"pub mod nested {
    use std::fmt;

use crate::nested::Value as Local;
    pub struct Value;

    pub fn error() -> anyhow::Result<(), fmt::Error> { Ok(()) }
}
"
    );

    let output = support::run_lints(&directory, false, support::LINTS)?;
    assert!(output.status.success(), "{output:?}");
    for lint in support::LINTS {
        assert!(!support::has_lint(&output, lint), "{lint}: {output:?}");
    }

    let output = support::run_lints(&directory, true, support::LINTS)?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(support::source(&directory)?, fixed);
    Ok(())
}
