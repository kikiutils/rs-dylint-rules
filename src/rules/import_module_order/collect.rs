use kikiutils::types::fx_collections::FxHashSet;
use pathkit::Path;
use ra_ap_syntax::AstNode;
use rustc_hir::{
    self as hir,
    def::Res,
};
use rustc_lint::LateContext;
use rustc_span::kw;

use super::analysis::{
    self,
    Group,
};
use crate::{
    diagnostic::RuleOutput,
    facts::Facts,
    source::Source,
    workspace::Workspace,
};

fn origin(resolution: Res) -> Option<Group> {
    resolution
        .opt_def_id()
        .map(|id| if id.is_local() { Group::Local } else { Group::External })
}

// Imports record their group, or None when it is unknown; modules are recorded
// only to mark their source range as active.
#[derive(Default)]
pub(crate) struct Collector {
    facts: Facts<Option<Group>>,
}

impl Collector {
    pub(crate) fn check_item(&mut self, cx: &LateContext<'_>, workspace: &mut Workspace, item: &hir::Item<'_>) {
        match item.kind {
            hir::ItemKind::Use(tree) => self.import(cx, workspace, &tree, item.hir_id()),
            hir::ItemKind::Mod(name, _) => self.facts.record(cx, workspace, name.span, item.hir_id(), None),
            _ => {},
        }
    }

    fn import(&mut self, cx: &LateContext<'_>, workspace: &mut Workspace, tree: &hir::UseTree<'_>, id: hir::HirId) {
        let mut segments = tree
            .prefix
            .segments
            .iter()
            .filter(|segment| segment.ident.name != kw::PathRoot);

        if let Some(segment) = segments.next() {
            let group = match origin(segment.res) {
                Some(group) => Some(group),
                // A single-segment import may resolve in several namespaces.
                None if segments.next().is_none() => {
                    let mut groups = tree
                        .prefix
                        .res
                        .iter()
                        .filter_map(|resolution| resolution.and_then(origin));

                    groups.next().filter(|group| groups.all(|other| other == *group))
                },
                None => None,
            };

            self.facts.record(cx, workspace, segment.ident.span, id, group);
        }

        if let hir::UseKind::Nested { items } = tree.kind {
            for (tree, hir_id, _) in items {
                self.import(cx, workspace, tree, *hir_id);
            }
        }
    }

    pub(crate) fn analyze(&self, path: &Path, source: &Source, workspace: &Workspace) -> RuleOutput {
        let root = source.parsed.syntax();
        let imports = self.facts.resolved(path, &workspace.modules);
        let active: FxHashSet<_> = self
            .facts
            .file(path, &workspace.modules)
            .flat_map(|fact| root.covering_element(fact.range).ancestors())
            .collect();

        analysis::analyze(
            root,
            &|path| {
                let range = path.segment()?.name_ref()?.syntax().text_range();
                imports.get(&range).copied().flatten().flatten()
            },
            &|node| active.contains(node),
        )
    }
}
