use crate::support;

const LINT: &str = "kiki_no_sleep_in_tests";
const TOKIO: &str = "tokio={version=\"=1.54.1\",features=[\"macros\",\"rt\",\"test-util\",\"time\"]}";

#[test]
fn real_time_sleeps_in_tests_are_flagged_unless_the_clock_is_paused() -> anyhow::Result<()> {
    let source = r#"pub fn production() { std::thread::sleep(std::time::Duration::ZERO); }
#[cfg(test)]
mod tests {
    use std::time::Duration;
    use tokio::time::sleep as nap;
    #[test]
    fn thread() { std::thread::sleep(Duration::ZERO); }
    #[tokio::test]
    async fn real() {
        tokio::spawn(async { nap(Duration::ZERO).await; });
        tokio::time::sleep_until(tokio::time::Instant::now()).await;
    }
    #[tokio::test(start_paused = true)]
    async fn paused() {
        tokio::spawn(async { nap(Duration::ZERO).await; });
        std::thread::sleep(Duration::ZERO);
    }
    #[tokio::test]
    async fn manual() {
        tokio::time::pause();
        nap(Duration::ZERO).await;
    }
    #[tokio::test]
    async fn expected() {
        #[expect(kiki_no_sleep_in_tests, reason = "measures real time")]
        nap(Duration::ZERO).await;
    }
    fn helper() { std::thread::sleep(Duration::ZERO); }
    #[test]
    fn uses_helper() {
        fn uses_helper() { std::thread::sleep(Duration::ZERO); }
        helper();
        uses_helper();
    }
}
"#;

    let directory = support::fixture(source)?;
    support::dependency(&directory, TOKIO)?;
    let output = support::run_with_args(&directory, false, &[LINT], &["--tests"])?;
    assert!(output.status.success(), "{output:?}");
    let mut lines: Vec<_> = support::diagnostics(&output, LINT)
        .map(|message| message["spans"][0]["line_start"].as_u64().expect("source line"))
        .collect();

    lines.sort_unstable();
    assert_eq!(lines, [7, 10, 11, 16], "{output:?}");
    assert!(
        !support::messages(&output).any(|message| message["code"]["code"] == "unfulfilled_lint_expectations"),
        "{output:?}"
    );

    Ok(())
}
