mod analysis;
mod attributes;
pub(super) mod collect;
mod derives;
mod names;
mod policy;

rustc_lint_defs::declare_lint! {
    pub KIKI_QUALIFIED_APIS,
    Warn,
    "write selected APIs with the namespace that identifies them"
}
