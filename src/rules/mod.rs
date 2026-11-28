use pathkit::Path;
use rustc_hir as hir;
use rustc_lint::LateContext;
use rustc_lint_defs::Lint;
use strum::VariantArray;

mod import_module_order;
mod qualified_apis;
mod statement_padding;

use crate::{
    diagnostic::RuleOutput,
    source::Source,
    workspace::Workspace,
};

// The order only sets diagnostic order and which overlapping fix applies first;
// `cargo fix` reruns until stable, so it never changes the final result.
#[derive(Clone, Copy, VariantArray)]
pub(crate) enum Rule {
    QualifiedApis,
    ImportModuleOrder,
    StatementPadding,
}

#[derive(Default)]
pub(crate) struct Collectors {
    qualified_apis: qualified_apis::collect::Collector,
    import_module_order: import_module_order::collect::Collector,
}

impl Collectors {
    pub(crate) fn check_item<'tcx>(
        &mut self,
        cx: &LateContext<'tcx>,
        workspace: &mut Workspace,
        item: &'tcx hir::Item<'tcx>,
    ) {
        self.qualified_apis.check_item(cx, workspace, item);
        self.import_module_order.check_item(cx, workspace, item);
    }

    pub(crate) fn check_path<'tcx>(
        &mut self,
        cx: &LateContext<'tcx>,
        workspace: &mut Workspace,
        path: &hir::Path<'tcx>,
        id: hir::HirId,
    ) {
        self.qualified_apis.check_path(cx, workspace, path, id);
    }
}

impl Rule {
    pub(crate) fn lint(self) -> &'static Lint {
        match self {
            Self::QualifiedApis => qualified_apis::KIKI_QUALIFIED_APIS,
            Self::ImportModuleOrder => import_module_order::KIKI_IMPORT_MODULE_ORDER,
            Self::StatementPadding => statement_padding::KIKI_STATEMENT_PADDING,
        }
    }

    // Semantic rules rely on compiler facts, so a source shared by several modules
    // cannot be fixed for one module without affecting the others.
    pub(crate) fn is_semantic(self) -> bool {
        !matches!(self, Self::StatementPadding)
    }

    pub(crate) fn help(self) -> &'static str {
        match self {
            Self::QualifiedApis => "write the full API path",
            Self::ImportModuleOrder => "reorder import/module sections",
            Self::StatementPadding => "add a blank line",
        }
    }

    pub(crate) fn analyze(
        self,
        collectors: &Collectors,
        cx: &LateContext<'_>,
        path: &Path,
        source: &Source,
        workspace: &Workspace,
    ) -> RuleOutput {
        match self {
            Self::QualifiedApis => collectors.qualified_apis.analyze(cx, path, source, workspace),
            Self::ImportModuleOrder => collectors.import_module_order.analyze(path, source, workspace),
            Self::StatementPadding => statement_padding::analyze(source),
        }
    }
}

pub(crate) fn lints() -> rustc_lint_defs::LintVec {
    Rule::VARIANTS.iter().map(|rule| rule.lint()).collect()
}
