use rustc_attr_ir::find_attr;
use rustc_hir::{
    self as hir,
    intravisit::{
        self,
        FnKind,
        Visitor,
    },
};
use rustc_lint::LateContext;
use rustc_middle::{
    hir::nested_filter,
    ty::TypeckResults,
};
use rustc_span::{
    Span,
    def_id::{
        DefId,
        LocalDefId,
    },
};

// Tests that wait on real time are slow and flaky; a paused tokio clock makes tokio sleeps virtual.
rustc_lint_defs::declare_lint! {
    pub KIKI_NO_SLEEP_IN_TESTS,
    Warn,
    "wait on an event instead of sleeping on real time in tests"
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Api {
    ThreadSleep,
    TokioSleep,
    TokioPause,
    StartPaused,
}

fn classify(cx: &LateContext<'_>, definition: DefId) -> Option<Api> {
    let path = cx.get_def_path(definition);
    let (Some(krate), Some(name)) = (path.first(), path.last()) else {
        return None;
    };

    let within = |module: &str| path.iter().any(|segment| segment.as_str() == module);
    match (krate.as_str(), name.as_str()) {
        ("std", "sleep") if within("thread") => Some(Api::ThreadSleep),
        ("tokio", "sleep" | "sleep_until") if within("time") => Some(Api::TokioSleep),
        ("tokio", "pause") if within("time") => Some(Api::TokioPause),
        ("tokio", "start_paused") if within("runtime") => Some(Api::StartPaused),
        _ => None,
    }
}

struct Calls<'a, 'tcx> {
    cx: &'a LateContext<'tcx>,
    results: &'tcx TypeckResults<'tcx>,
    sleeps: Vec<(hir::HirId, Span, Api)>,
    paused: bool,
}

impl<'tcx> Visitor<'tcx> for Calls<'_, 'tcx> {
    // Closures and async blocks, including spawned tasks, run within the test.
    type NestedFilter = nested_filter::OnlyBodies;

    fn maybe_tcx(&mut self) -> Self::MaybeTyCtxt {
        self.cx.tcx
    }

    fn visit_expr(&mut self, expr: &'tcx hir::Expr<'tcx>) {
        let (definition, arguments) = match expr.kind {
            hir::ExprKind::Call(
                callee @ hir::Expr {
                    kind: hir::ExprKind::Path(path),
                    ..
                },
                arguments,
            ) => (self.results.qpath_res(path, callee.hir_id).opt_def_id(), arguments),
            hir::ExprKind::MethodCall(_, _, arguments, _) => {
                (self.results.type_dependent_def_id(expr.hir_id), arguments)
            },
            _ => (None, [].as_slice()),
        };

        match definition.and_then(|definition| classify(self.cx, definition)) {
            Some(api @ (Api::ThreadSleep | Api::TokioSleep)) => self.sleeps.push((expr.hir_id, expr.span, api)),
            Some(Api::TokioPause) => self.paused = true,
            Some(Api::StartPaused) => {
                self.paused |= matches!(
                    arguments,
                    [
                        ..,
                        hir::Expr {
                            kind: hir::ExprKind::Lit(hir::Lit {
                                node: rustc_ast::LitKind::Bool(true),
                                ..
                            }),
                            ..
                        }
                    ]
                );
            },
            None => {},
        }

        intravisit::walk_expr(self, expr);
    }
}

// rustc pairs each `#[test]` function with a same-named marker static in its module.
fn is_test(cx: &LateContext<'_>, function: LocalDefId) -> bool {
    // A function nested in another body can share a test's name but is never itself a test.
    if cx.tcx.def_kind(cx.tcx.local_parent(function)) != hir::def::DefKind::Mod {
        return false;
    }

    let name = cx.tcx.item_name(function.to_def_id());
    cx.tcx
        .hir_module_free_items(cx.tcx.parent_module_from_def_id(function))
        .any(|item| {
            matches!(cx.tcx.def_kind(item.owner_id), hir::def::DefKind::Static { .. })
                && cx.tcx.item_name(item.owner_id.to_def_id()) == name
                && find_attr!(cx.tcx, item.owner_id, RustcTestMarker(..))
        })
}

pub(super) fn check_fn<'tcx>(
    cx: &LateContext<'tcx>,
    kind: FnKind<'tcx>,
    body: &'tcx hir::Body<'tcx>,
    function: LocalDefId,
) {
    if !matches!(kind, FnKind::ItemFn(..)) || !is_test(cx, function) {
        return;
    }

    // tokio's runtime setup follows the test body, so decide only after the whole function.
    let mut calls = Calls {
        cx,
        results: cx.tcx.typeck(function),
        sleeps: Vec::new(),
        paused: false,
    };

    calls.visit_body(body);
    for (id, span, api) in calls.sleeps {
        if api == Api::TokioSleep && calls.paused {
            continue;
        }

        cx.tcx.emit_node_span_lint(
            KIKI_NO_SLEEP_IN_TESTS,
            id,
            span,
            rustc_errors::DiagDecorator(|diag| {
                diag.primary_message("this test sleeps on real time");
                diag.help(
                    "wait on a channel, `Notify`, or a polled condition with a timeout; to test timing, use `#[tokio::test(start_paused = true)]`",
                );
            }),
        );
    }
}
