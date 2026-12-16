use crate::support;

#[test]
fn hand_written_drop_types_gain_must_use() -> anyhow::Result<()> {
    let source = r#"pub struct Guard;
impl Drop for Guard { fn drop(&mut self) {} }
/// Docs stay above.
#[derive(Debug)]
pub(crate) struct Inner<T>(T);
impl<T> Drop for Inner<T> { fn drop(&mut self) {} }
#[must_use = "kept"]
pub struct Marked;
impl Drop for Marked { fn drop(&mut self) {} }
pub struct Plain(String);
pub struct Expanded;
macro_rules! drop_impl { ($name:ident) => { impl Drop for $name { fn drop(&mut self) {} } }; }
drop_impl!(Expanded);
macro_rules! declare { () => { pub struct Generated; }; }
declare!();
impl Drop for Generated { fn drop(&mut self) {} }
pub mod nested {
    enum Slot { Empty }
    impl Drop for Slot { fn drop(&mut self) {} }
}
pub fn local() {
    struct Probe;
    impl Drop for Probe { fn drop(&mut self) {} }
}
pub async fn nested_local() {
    struct Probe;
    impl Drop for Probe { fn drop(&mut self) {} }
}
"#;

    let directory = support::fixture(source)?;
    let output = support::run(&directory, false, "kiki_drop_must_use")?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        support::diagnostic_lines(&output, "kiki_drop_must_use"),
        [1, 5, 18],
        "{output:?}"
    );

    let output = support::run(&directory, true, "kiki_drop_must_use")?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        support::source(&directory)?,
        source
            .replace("pub struct Guard;", "#[must_use]\npub struct Guard;")
            .replace("pub(crate) struct Inner", "#[must_use]\npub(crate) struct Inner")
            .replace("    enum Slot", "    #[must_use]\n    enum Slot")
    );

    Ok(())
}

#[test]
fn let_underscore_flags_only_must_use_guards() -> anyhow::Result<()> {
    let source = r"#[must_use]
pub struct Guard;
impl Drop for Guard { fn drop(&mut self) {} }
pub struct Unmarked;
impl Drop for Unmarked { fn drop(&mut self) {} }
fn guard() -> Guard { Guard }
fn fallible() -> Result<Guard, std::io::Error> { Ok(Guard) }
fn maybe() -> Option<Guard> { None }
pub fn run(lock: &std::sync::Mutex<u8>) -> std::io::Result<()> {
    let _ = guard();
    let _ = fallible();
    let _ = fallible()?;
    let _ = maybe();
    _ = guard();
    let _ = Some(lock.lock());
    let _ = (guard(), 0).0;
    let kept = (guard(), 0);
    let _ = kept.0;
    let _guard = guard();
    let _ = Unmarked;
    let _ = std::fs::remove_file(String::new());
    let _ = Ok::<String, std::io::Error>(String::new());
    drop(guard());
    Ok(())
}
";

    let directory = support::fixture(source)?;
    let output = support::run(&directory, false, "kiki_let_underscore_guard")?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        support::diagnostic_lines(&output, "kiki_let_underscore_guard"),
        [10, 11, 12, 13, 14, 15, 16]
    );

    Ok(())
}
