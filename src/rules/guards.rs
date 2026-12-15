use rustc_attr_ir::find_attr;
use rustc_errors::{
    Applicability,
    DiagDecorator,
};
use rustc_hir::{
    self as hir,
    def::DefKind,
    def_id::DefId,
};
use rustc_lint::{
    LateContext,
    LintContext,
};
use rustc_middle::ty;
use rustc_span::sym;

// Without `#[must_use]`, `make_guard()?;` drops the guard silently.
rustc_lint_defs::declare_lint! {
    pub KIKI_DROP_MUST_USE,
    Warn,
    "mark types with a hand-written `Drop` as `#[must_use]`"
}

// `#[must_use]` does not cover `let _ =` or `_ =`, and rustc's `let_underscore_drop` also flags ignored errors.
rustc_lint_defs::declare_lint! {
    pub KIKI_LET_UNDERSCORE_GUARD,
    Warn,
    "bind `#[must_use]` values with a `Drop` impl instead of discarding them with `_`"
}

fn must_use(cx: &LateContext<'_>, definition: DefId) -> bool {
    find_attr!(cx.tcx, definition, MustUse { .. })
}

pub(super) fn check_item(cx: &LateContext<'_>, item: &hir::Item<'_>) {
    if !matches!(
        item.kind,
        hir::ItemKind::Struct(..) | hir::ItemKind::Enum(..) | hir::ItemKind::Union(..)
    ) || item.span.from_expansion()
    {
        return;
    }

    let definition = item.owner_id.to_def_id();
    // Types declared inside a body are local probes, mostly in tests.
    if cx.tcx.def_kind(cx.tcx.parent(definition)) != DefKind::Mod
        || must_use(cx, definition)
        // Derive-generated destructors, such as `ZeroizeOnDrop`, release nothing the caller holds.
        || cx
            .tcx
            .adt_def(definition)
            .destructor(cx.tcx)
            .is_none_or(|destructor| cx.tcx.def_span(destructor.did).from_expansion())
    {
        return;
    }

    let indent = cx.sess().source_map().indentation_before(item.span).unwrap_or_default();
    cx.tcx.emit_node_span_lint(
        KIKI_DROP_MUST_USE,
        item.hir_id(),
        cx.tcx.def_ident_span(definition).unwrap_or(item.span),
        DiagDecorator(|diag| {
            diag.primary_message("a type with a hand-written `Drop` is not `#[must_use]`");
            diag.span_suggestion_verbose(
                item.span.shrink_to_lo(),
                "add `#[must_use]`",
                format!("#[must_use]\n{indent}"),
                Applicability::MachineApplicable,
            );
        }),
    );
}

pub(super) fn check_let(cx: &LateContext<'_>, statement: &hir::LetStmt<'_>) {
    let (hir::PatKind::Wild, Some(init)) = (statement.pat.kind, statement.init) else {
        return;
    };

    // Binding a place to `_` neither moves nor drops it.
    if statement.span.from_expansion() || init.is_place_expr(|_| false) {
        return;
    }

    // Discarding a `Result` or an `Option` drops its value too.
    let mut value = cx.typeck_results().expr_ty(init);
    while let ty::Adt(adt, args) = value.kind()
        && matches!(cx.tcx.get_diagnostic_name(adt.did()), Some(sym::Result | sym::Option))
    {
        value = args.type_at(0);
    }

    let ty::Adt(adt, _) = value.kind() else {
        return;
    };

    if adt.destructor(cx.tcx).is_none() || !must_use(cx, adt.did()) {
        return;
    }

    cx.tcx.emit_node_span_lint(
        KIKI_LET_UNDERSCORE_GUARD,
        statement.hir_id,
        statement.pat.span,
        DiagDecorator(|diag| {
            diag.primary_message(format!("discarding this `{value}` with `_` drops it immediately"));
            diag.help(
                "bind it to a named variable such as `_guard`, or call `drop(...)` if the immediate drop is intended",
            );
        }),
    );
}
