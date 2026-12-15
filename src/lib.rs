#![feature(default_field_values, rustc_private)]

extern crate rustc_ast;
extern crate rustc_attr_ir;
extern crate rustc_errors;
extern crate rustc_hir;
extern crate rustc_lint;
extern crate rustc_lint_defs;
extern crate rustc_middle;
extern crate rustc_session;
extern crate rustc_span;

mod diagnostic;
mod facts;
mod rules;
mod source;
mod syntax;
#[cfg(test)]
mod test_support;
mod workspace;

dylint_linting::dylint_library!();

#[unsafe(no_mangle)]
#[expect(
    unsafe_code,
    clippy::no_mangle_with_rust_abi,
    reason = "Dylint loads this symbol using the compiler's Rust ABI"
)]
pub fn register_lints(_session: &rustc_session::Session, store: &mut rustc_lint::LintStore) {
    store.register_lints(&rules::KikiRules::lint_vec());
    store.register_late_lint_pass(Box::new(|_| Box::<rules::KikiRules>::default()));
}
