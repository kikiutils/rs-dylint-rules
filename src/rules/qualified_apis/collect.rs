use foldhash::{
    HashMap,
    HashSet,
};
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
    derives,
    policy::Catalog,
};
use crate::{
    diagnostic::RuleOutput,
    facts::Facts,
    source::Source,
    workspace::{
        ModuleFile,
        Workspace,
    },
};

#[derive(Clone, Copy, PartialEq)]
struct Use {
    api: DefId,
    spelled: Symbol,
    via_local_module: bool,
}

#[derive(Default)]
pub(crate) struct Collector {
    catalog: Option<Catalog>,
    spelling: String,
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
        if let Some((span, helpers)) = derives::derive(cx, item) {
            self.derives.record(cx, workspace, span, item.hir_id(), helpers);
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
                self.type_imports.record(cx, workspace, segment.ident.span, id, types);
                for segment in path.segments.iter().filter(|segment| local_module(segment)) {
                    self.local_module_segments
                        .record(cx, workspace, segment.ident.span, id, ());
                }
            }

            return;
        }

        let catalog = self.catalog.get_or_insert_with(|| Catalog::build(cx));
        let last = path.segments.len().saturating_sub(1);
        let Some((index, definition, api)) = path.segments.iter().enumerate().find_map(|(index, segment)| {
            // rustc records segment resolutions only for modules and for a type followed
            // by an associated item, so a resolved final segment has none of its own.
            let resolution = if index == last { path.res } else { segment.res };
            let Res::Def(kind, definition) = resolution else {
                return None;
            };

            // Unit and tuple struct constructors are managed as their struct.
            let definition = if matches!(kind, DefKind::Ctor(..)) {
                cx.tcx.opt_parent(definition)?
            } else {
                definition
            };

            catalog.get(definition).map(|api| (index, definition, api))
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

        let spelled = &mut self.spelling;
        spelled.clear();
        for (index, segment) in segments.iter().enumerate() {
            if index > 0 {
                spelled.push_str("::");
            }

            if segment.ident.name != kw::PathRoot {
                spelled.push_str(segment.ident.as_str());
            }
        }

        if api.accepts(spelled) {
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
                spelled: Symbol::intern(spelled),
                via_local_module: segments[..index].iter().any(local_module),
            },
        );
    }

    pub(crate) fn analyze(&mut self, file: &ModuleFile, source: &Source) -> RuleOutput {
        let Some(catalog) = self.catalog.as_ref() else {
            return RuleOutput::default();
        };

        let uses = self.uses.resolve(file);
        let accesses: Vec<_> = uses
            .into_iter()
            .filter_map(|(range, value)| {
                let value = value?;
                let api = catalog.get(value.api)?;
                Some(Access {
                    range,
                    spelled: value.spelled,
                    api,
                    via_local_module: value.via_local_module,
                })
            })
            .collect();

        if accesses.is_empty() {
            return RuleOutput::default();
        }

        let derives = self.derives.resolve(file);
        let mut type_imports = HashMap::default();
        for fact in self.type_imports.take(file) {
            *type_imports.entry(fact.range).or_insert(false) |= fact.value;
        }

        let local_module_segments: HashSet<_> = self.local_module_segments.take(file).map(|fact| fact.range).collect();

        analysis::analyze(
            source.parsed.syntax(),
            accesses,
            &|range| derives.get(&range).copied().flatten(),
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
