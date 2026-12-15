use std::cell::LazyCell;

use ra_ap_syntax::AstNode;
use rustc_hir as hir;
use rustc_lint::{
    LateContext,
    LateLintPass,
};
use rustc_span::def_id::LocalModId;

mod guards;
mod import_module_order;
mod qualified_apis;
mod sleep_in_tests;
mod statement_padding;

use self::{
    guards::{
        KIKI_DROP_MUST_USE,
        KIKI_LET_UNDERSCORE_GUARD,
    },
    import_module_order::KIKI_IMPORT_MODULE_ORDER,
    qualified_apis::KIKI_QUALIFIED_APIS,
    sleep_in_tests::KIKI_NO_SLEEP_IN_TESTS,
    statement_padding::KIKI_STATEMENT_PADDING,
};
use crate::{
    diagnostic::Issue,
    source::Source,
    workspace::Workspace,
};

#[derive(Default)]
pub(crate) struct KikiRules {
    workspace: Workspace,
    qualified_apis: qualified_apis::collect::Collector,
    import_module_order: import_module_order::collect::Collector,
}

rustc_lint_defs::impl_lint_pass!(KikiRules => [KIKI_QUALIFIED_APIS, KIKI_IMPORT_MODULE_ORDER, KIKI_STATEMENT_PADDING, KIKI_DROP_MUST_USE, KIKI_LET_UNDERSCORE_GUARD, KIKI_NO_SLEEP_IN_TESTS]);

impl<'tcx> LateLintPass<'tcx> for KikiRules {
    fn check_mod(&mut self, cx: &LateContext<'tcx>, module: &'tcx hir::Mod<'tcx>, id: LocalModId) {
        self.workspace.record_module(cx, module.spans.inner_span, id);
    }

    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx hir::Item<'tcx>) {
        self.qualified_apis.check_item(cx, &mut self.workspace, item);
        self.import_module_order.check_item(cx, &mut self.workspace, item);
        guards::check_item(cx, item);
    }

    fn check_fn(
        &mut self,
        cx: &LateContext<'tcx>,
        kind: rustc_hir::intravisit::FnKind<'tcx>,
        _: &'tcx hir::FnDecl<'tcx>,
        body: &'tcx hir::Body<'tcx>,
        _: rustc_span::Span,
        function: rustc_span::def_id::LocalDefId,
    ) {
        sleep_in_tests::check_fn(cx, kind, body, function);
    }

    fn check_local(&mut self, cx: &LateContext<'tcx>, statement: &'tcx hir::LetStmt<'tcx>) {
        guards::check_let(cx, statement);
    }

    fn check_path(&mut self, cx: &LateContext<'tcx>, path: &hir::Path<'tcx>, id: hir::HirId) {
        self.qualified_apis.check_path(cx, &mut self.workspace, path, id);
    }

    fn check_crate_post(&mut self, cx: &LateContext<'tcx>) {
        for (path, file) in self.workspace.module_files() {
            let Ok(source) = Source::load(cx, path, file.anchor).inspect_err(|error| {
                cx.tcx.sess.dcx().span_warn(file.anchor, format!("{error:#}"));
            }) else {
                continue;
            };

            let can_fix = LazyCell::new(|| file.allows_semantic_fixes());
            let emit = |issue: Issue, lint, help| issue.emit(cx, &source, lint, help, *can_fix);
            self.qualified_apis.analyze(file, &source, |issue| {
                emit(issue, KIKI_QUALIFIED_APIS, "write the full API path");
            });

            self.import_module_order.analyze(file, &source, |issue| {
                emit(issue, KIKI_IMPORT_MODULE_ORDER, "reorder import/module sections");
            });

            statement_padding::analyze(source.parsed.syntax(), &source.text, |issue| {
                issue.emit(cx, &source, KIKI_STATEMENT_PADDING, "add a blank line", true);
            });
        }
    }
}
