use std::{
    cell::OnceCell,
    iter::once,
};

use foldhash::HashMap;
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
    sym,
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
    diagnostic::Issue,
    facts::{
        self,
        Facts,
    },
    source::Source,
    workspace::{
        ModuleFile,
        Workspace,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Use {
    api: DefId,
    spelled: Symbol,
    via_local_module: bool,
}

#[derive(Default)]
struct ImportSegment {
    // Only the last segment records the import's namespace.
    type_import: Option<bool>,
    local_module: bool,
}

#[derive(Default)]
pub(crate) struct Collector {
    standard_result: OnceCell<Option<DefId>>,
    catalog: Option<Catalog>,
    spelling: String,
    uses: Facts<Use>,
    derives: Facts<&'static [&'static str]>,
    import_segments: Facts<ImportSegment>,
}

impl Collector {
    pub(crate) fn check_item(&mut self, cx: &LateContext<'_>, workspace: &mut Workspace, item: &hir::Item<'_>) {
        // A generated impl belongs to the same module as the deriving item.
        if let Some((span, helpers)) = derives::call_site_and_helpers(cx, item) {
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

        // rustc visits each namespace bound by an import separately, including nested use trees.
        if cx.tcx.def_kind(id.owner) == DefKind::Use {
            if let Some((last, prefix)) = path.segments.split_last() {
                // The prefix of a nested use tree is a separate HIR path.
                let binding = (last, Some(path.res.ns() == Some(Namespace::TypeNS)));
                for (segment, type_import) in once(binding).chain(prefix.iter().map(|segment| (segment, None))) {
                    let local_module = local_module(segment);
                    if type_import.is_some() || local_module {
                        let fact = ImportSegment {
                            type_import,
                            local_module,
                        };

                        self.import_segments.record(cx, workspace, segment.ident.span, id, fact);
                    }
                }
            }

            return;
        }

        // Keep rustc's duplicate diagnostic-item check at the first non-import path.
        let result = *self
            .standard_result
            .get_or_init(|| cx.tcx.get_diagnostic_item(sym::Result));

        let last = path.segments.len().saturating_sub(1);
        let Some((index, definition, accepted)) = path.segments.iter().enumerate().find_map(|(index, segment)| {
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

            // External dependencies cannot re-export this crate's definitions; the
            // diagnostic Result is the only policy that can select a local item.
            if (definition.is_local() || kind == DefKind::Mod) && Some(definition) != result {
                return None;
            }

            let catalog = self.catalog.get_or_insert_with(|| Catalog::build(cx, result));
            let api = catalog.lookup(cx, definition)?;
            let from_end = path.segments[..=index].iter().rev().map(|segment| segment.ident.name);
            Some((index, definition, api.accepts(from_end)))
        }) else {
            return;
        };

        if accepted {
            return;
        }

        let segments = &path.segments[..=index];
        let spelled = &mut self.spelling;
        spelled.clear();
        for (index, segment) in segments.iter().enumerate() {
            if index > 0 {
                spelled.push_str("::");
            }

            if segment.ident.name == kw::PathRoot {
                continue;
            }

            if segment.ident.span.from_expansion() {
                return;
            }

            spelled.push_str(segment.ident.as_str());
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

    pub(crate) fn analyze(&mut self, file: &ModuleFile, source: &Source, report: impl FnMut(Issue)) {
        let derives = self.derives.take(file);
        let segments = self.import_segments.take(file);
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };

        let uses = facts::resolved(self.uses.take(file));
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
            return;
        }

        let derives = facts::resolved(derives);
        let mut import_segments = HashMap::<_, ImportSegment>::default();
        for fact in segments {
            let segment = import_segments.entry(fact.range).or_default();
            segment.type_import = segment.type_import.max(fact.value.type_import);
            segment.local_module |= fact.value.local_module;
        }

        analysis::analyze(
            source.parsed.syntax(),
            accesses,
            &|range| derives.get(&range).copied().flatten(),
            &|range| import_segments.get(&range).and_then(|segment| segment.type_import),
            &|range| import_segments.get(&range).is_some_and(|segment| segment.local_module),
            report,
        );
    }
}

// rustc leaves `super` and `self` segments unresolved in paths.
fn local_module(segment: &hir::PathSegment<'_>) -> bool {
    matches!(segment.ident.name, kw::Crate | kw::SelfLower | kw::Super)
        || matches!(segment.res, Res::Def(DefKind::Mod, definition) if definition.is_local())
}
