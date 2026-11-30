use rustc_hir as hir;
use rustc_lint::{
    LateContext,
    LateLintPass,
};
use rustc_lint_defs::LintId;
use rustc_span::def_id::LocalModId;

mod import_module_order;
mod qualified_apis;
mod statement_padding;

use self::{
    import_module_order::KIKI_IMPORT_MODULE_ORDER,
    qualified_apis::KIKI_QUALIFIED_APIS,
    statement_padding::KIKI_STATEMENT_PADDING,
};
use crate::{
    source::Source,
    workspace::Workspace,
};

#[derive(Default)]
pub(crate) struct KikiRules {
    workspace: Workspace,
    qualified_apis: qualified_apis::collect::Collector,
    import_module_order: import_module_order::collect::Collector,
}

rustc_lint_defs::impl_lint_pass!(KikiRules => [KIKI_QUALIFIED_APIS, KIKI_IMPORT_MODULE_ORDER, KIKI_STATEMENT_PADDING]);

impl<'tcx> LateLintPass<'tcx> for KikiRules {
    fn check_mod(&mut self, cx: &LateContext<'tcx>, module: &'tcx hir::Mod<'tcx>, id: LocalModId) {
        self.workspace.record_module(cx, module.spans.inner_span, id);
    }

    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx hir::Item<'tcx>) {
        self.qualified_apis.check_item(cx, &mut self.workspace, item);
        self.import_module_order.check_item(cx, &mut self.workspace, item);
    }

    fn check_path(&mut self, cx: &LateContext<'tcx>, path: &hir::Path<'tcx>, id: hir::HirId) {
        self.qualified_apis.check_path(cx, &mut self.workspace, path, id);
    }

    fn check_crate_post(&mut self, cx: &LateContext<'tcx>) {
        let skippable = cx.tcx.skippable_lints(());
        // rustc can include allowed lints in its future-incompatibility test report.
        let enabled =
            |lint| cx.tcx.sess.opts.unstable_opts.future_incompat_test || !skippable.contains(&LintId::of(lint));

        let mut qualified_apis = enabled(KIKI_QUALIFIED_APIS).then_some(std::mem::take(&mut self.qualified_apis));
        let mut import_order =
            enabled(KIKI_IMPORT_MODULE_ORDER).then_some(std::mem::take(&mut self.import_module_order));

        let padding = enabled(KIKI_STATEMENT_PADDING);

        for (path, file) in self.workspace.module_files() {
            let Some(source) = Source::load(cx, path, file.anchor) else {
                continue;
            };

            let can_fix = file.allows_semantic_fixes();
            if let Some(collector) = &mut qualified_apis {
                collector.analyze(file, &source, |issue| {
                    issue.emit(cx, &source, KIKI_QUALIFIED_APIS, "write the full API path", can_fix);
                });
            }

            if let Some(collector) = &mut import_order {
                collector.analyze(file, &source, |issue| {
                    issue.emit(
                        cx,
                        &source,
                        KIKI_IMPORT_MODULE_ORDER,
                        "reorder import/module sections",
                        can_fix,
                    );
                });
            }

            if padding {
                statement_padding::analyze(&source, |issue| {
                    issue.emit(cx, &source, KIKI_STATEMENT_PADDING, "add a blank line", true);
                });
            }
        }
    }
}
