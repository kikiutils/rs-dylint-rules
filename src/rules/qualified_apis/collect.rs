use std::cell::OnceCell;

use kikiutils::types::fx_collections::FxHashMap;
use pathkit::Path;
use ra_ap_syntax::AstNode;
use rustc_hir::{
    self as hir,
    def::{
        Namespace,
        Res,
    },
};
use rustc_lint::LateContext;
use rustc_span::{
    Symbol,
    def_id::DefId,
    kw,
};

use super::{
    analysis::{
        self,
        Access,
    },
    attributes,
    names,
    policy::Catalog,
};
use crate::{
    diagnostic::RuleOutput,
    facts::Facts,
    source::Source,
    workspace::Workspace,
};

#[derive(Clone, Copy, PartialEq)]
struct Use {
    api: DefId,
    spelled: Symbol,
    fixable: bool,
}

#[derive(Default)]
pub(crate) struct Collector {
    catalog: OnceCell<Catalog>,
    uses: Facts<Use>,
    derives: Facts<&'static [&'static str]>,
    // Whether an import binds its last segment in the type namespace.
    imports: Facts<bool>,
}

impl Collector {
    pub(crate) fn check_item(&mut self, cx: &LateContext<'_>, workspace: &mut Workspace, item: &hir::Item<'_>) {
        if let Some((span, id, helpers)) = attributes::derive(cx, item) {
            self.derives.record(cx, workspace, span, id, helpers);
        }
    }

    pub(crate) fn check_path(
        &mut self,
        cx: &LateContext<'_>,
        workspace: &mut Workspace,
        path: &hir::Path<'_>,
        id: hir::HirId,
    ) {
        if path.span.from_expansion() {
            return;
        }

        // Imports, including nested use trees owned by the use item, are not use sites;
        // they become unused once their uses are rewritten. Each namespace an import
        // binds is visited separately.
        if matches!(cx.tcx.hir_owner_node(id.owner), hir::OwnerNode::Item(item) if matches!(item.kind, hir::ItemKind::Use(..)))
        {
            if let Some(segment) = path.segments.last() {
                let types = path.res.ns() == Some(Namespace::TypeNS);
                self.imports.record(cx, workspace, segment.ident.span, id, types);
            }

            return;
        }

        let catalog = self.catalog.get_or_init(|| Catalog::build(cx));
        let last = path.segments.len().saturating_sub(1);
        let Some((index, definition, api)) = path.segments.iter().enumerate().find_map(|(index, segment)| {
            let resolution = if index == last { path.res } else { segment.res };
            let Res::Def(_, definition) = resolution else {
                return None;
            };

            catalog
                .get(cx, definition)
                .map(|(definition, api)| (index, definition, api))
        }) else {
            return;
        };

        let segments = &path.segments[..=index];
        let mut spelled = String::new();
        for segment in segments {
            if segment.ident.name == kw::PathRoot {
                spelled.push_str("::");
                continue;
            }

            if segment.ident.span.from_expansion() {
                return;
            }

            if !spelled.is_empty() && !spelled.ends_with("::") {
                spelled.push_str("::");
            }

            spelled.push_str(segment.ident.name.as_str());
        }

        if api.accepts(&spelled) {
            return;
        }

        let fixable = names::available(cx, &api.root);
        let span = path.span.with_hi(segments[index].ident.span.hi());
        self.uses.record(
            cx,
            workspace,
            span,
            id,
            Use {
                api: definition,
                spelled: Symbol::intern(&spelled),
                fixable,
            },
        );
    }

    pub(crate) fn analyze(
        &self,
        cx: &LateContext<'_>,
        path: &Path,
        source: &Source,
        workspace: &Workspace,
    ) -> RuleOutput {
        let Some(catalog) = self.catalog.get() else {
            return RuleOutput::default();
        };

        let uses = self.uses.resolved(path, &workspace.modules);
        let accesses = uses
            .iter()
            .filter_map(|(range, value)| {
                let value = value.as_ref()?;
                let (_, api) = catalog.get(cx, value.api)?;
                Some(Access {
                    range: *range,
                    spelled: value.spelled.as_str(),
                    api,
                    fixable: value.fixable,
                })
            })
            .collect();

        let derives = self.derives.resolved(path, &workspace.modules);
        let mut imports = FxHashMap::default();
        for fact in self.imports.file(path, &workspace.modules) {
            *imports.entry(fact.range).or_insert(false) |= fact.value;
        }

        analysis::analyze(
            source.parsed.syntax(),
            accesses,
            &|node| attributes::protected(node, &|range| derives.get(&range).copied().flatten()),
            &|range| imports.get(&range).copied(),
        )
    }
}
