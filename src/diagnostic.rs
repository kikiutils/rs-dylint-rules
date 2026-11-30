use std::borrow::Cow;

use ra_ap_syntax::TextRange;
use rustc_errors::{
    Applicability,
    DiagDecorator,
};
use rustc_hir::CRATE_HIR_ID;
use rustc_lint::LateContext;

use crate::source::Source;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub(crate) range: TextRange,
    pub(crate) replacement: Cow<'static, str>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Issue {
    pub(crate) range: TextRange,
    pub(crate) message: Cow<'static, str>,
    pub(crate) labels: Vec<TextRange>,
    pub(crate) fix: Option<Edit>,
}

impl Issue {
    pub(crate) fn new(range: TextRange, message: impl Into<Cow<'static, str>>, fix: Option<Edit>) -> Self {
        Self {
            range,
            message: message.into(),
            labels: Vec::new(),
            fix,
        }
    }

    pub(crate) fn emit(
        self,
        cx: &LateContext<'_>,
        source: &Source,
        lint: &'static rustc_lint_defs::Lint,
        help: &'static str,
        can_fix: bool,
    ) {
        cx.tcx.emit_node_span_lint(
            lint,
            CRATE_HIR_ID,
            source.span(self.range),
            DiagDecorator(|diag| {
                for range in self.labels {
                    diag.span_label(source.span(range), self.message.clone());
                }

                diag.primary_message(self.message);

                if let Some(edit) = self.fix.filter(|_| can_fix) {
                    diag.span_suggestion_verbose(
                        source.span(edit.range),
                        help,
                        edit.replacement,
                        Applicability::MachineApplicable,
                    );
                }
            }),
        );
    }
}
