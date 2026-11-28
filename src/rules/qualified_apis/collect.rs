use std::cell::OnceCell;

use kikiutils::types::fx_collections::{
    FxHashMap,
    FxHashSet,
};
use pathkit::Path;
use ra_ap_syntax::AstNode;
use rustc_hir::{
    self as hir,
    def::{
        DefKind,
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
    derives,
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
    via_local_module: bool,
}

#[derive(Default)]
pub(crate) struct Collector {
    catalog: OnceCell<Catalog>,
    uses: Facts<Use>,
    derives: Facts<&'static [&'static str]>,
    // Keyed by the range of the import's last path segment.
    type_imports: Facts<bool>,
    // Use-tree path segments that name a local module, keyed by segment range.
    // A nested tree's prefix is a separate HIR path, so each segment is recorded on its own.
    local_module_segments: Facts<()>,
}

impl Collector {
    pub(crate) fn check_item(&mut self, cx: &LateContext<'_>, workspace: &mut Workspace, item: &hir::Item<'_>) {
        if let Some((span, id, helpers)) = derives::derive(cx, item) {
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
            if let Some((segment, prefix)) = path.segments.split_last() {
                let types = path.res.ns() == Some(Namespace::TypeNS);
                self.type_imports.record(cx, workspace, segment.ident.span, id, types);
                for segment in prefix.iter().chain([segment]).filter(|segment| local_module(segment)) {
                    self.local_module_segments
                        .record(cx, workspace, segment.ident.span, id, ());
                }
            }

            return;
        }

        let catalog = self.catalog.get_or_init(|| Catalog::build(cx));
        let last = path.segments.len().saturating_sub(1);
        let Some((index, definition, api)) = path.segments.iter().enumerate().find_map(|(index, segment)| {
            // rustc records segment resolutions only for modules and for a type followed
            // by an associated item, so a resolved final segment has none of its own.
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
        if segments
            .iter()
            .any(|segment| segment.ident.name != kw::PathRoot && segment.ident.span.from_expansion())
        {
            return;
        }

        let spelled = segments
            .iter()
            .map(|segment| {
                if segment.ident.name == kw::PathRoot {
                    ""
                } else {
                    segment.ident.as_str()
                }
            })
            .collect::<Vec<_>>()
            .join("::");

        if api.accepts(&spelled) {
            return;
        }

        let span = path.span.with_hi(segments[index].ident.span.hi());
        self.uses.record(
            cx,
            workspace,
            span,
            id,
            Use {
                api: definition,
                spelled: Symbol::intern(&spelled),
                via_local_module: segments[..index].iter().any(local_module),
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
                    via_local_module: value.via_local_module,
                })
            })
            .collect();

        let derives = self.derives.resolved(path, &workspace.modules);
        let mut type_imports = FxHashMap::default();
        for fact in self.type_imports.file(path, &workspace.modules) {
            *type_imports.entry(fact.range).or_insert(false) |= fact.value;
        }

        let local_module_segments: FxHashSet<_> = self
            .local_module_segments
            .file(path, &workspace.modules)
            .map(|fact| fact.range)
            .collect();

        analysis::analyze(
            source.parsed.syntax(),
            accesses,
            &|node| attributes::protected(node, &|range| derives.get(&range).copied().flatten()),
            &|range| type_imports.get(&range).copied(),
            &|range| local_module_segments.contains(&range),
        )
    }
}

// rustc leaves `super` and `self` segments unresolved in paths.
fn local_module(segment: &hir::PathSegment<'_>) -> bool {
    matches!(segment.ident.name, kw::Crate | kw::SelfLower | kw::Super)
        || matches!(segment.res, Res::Def(DefKind::Mod, definition) if definition.is_local())
}
