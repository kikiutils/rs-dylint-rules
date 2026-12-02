use std::collections::BTreeMap;

use foldhash::HashSet;
use ra_ap_syntax::{
    AstNode,
    SyntaxKind,
};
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
    diagnostic::Issue,
    facts::{
        self,
        Facts,
    },
    source::Source,
    syntax,
    workspace::{
        ModuleFile,
        Workspace,
    },
};

fn origin(resolution: Res) -> Option<Group> {
    resolution
        .opt_def_id()
        .map(|id| if id.is_local() { Group::Local } else { Group::External })
}

// Module entries mark active ranges even though only imports need a resolved group.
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

    pub(crate) fn analyze(&mut self, file: &ModuleFile, source: &Source, report: impl FnMut(Issue)) {
        let root = source.parsed.syntax();
        let resolved = facts::resolved(self.facts.take(file));
        let mut active = HashSet::default();
        let mut scopes = BTreeMap::new();
        for &range in resolved.keys() {
            for node in root
                .covering_element(range)
                .ancestors()
                .filter(|node| matches!(node.kind(), SyntaxKind::USE | SyntaxKind::MODULE))
            {
                let parent = node.parent();
                if !active.insert(node) {
                    break;
                }

                if let Some(scope) = parent.filter(syntax::is_scope) {
                    // In an item source file each nested scope has its own opening brace.
                    scopes.insert(scope.text_range().start(), scope);
                }
            }
        }

        analysis::analyze(
            scopes.into_values(),
            &source.text,
            &|segment| {
                let range = segment.name_ref()?.syntax().text_range();
                resolved.get(&range).copied().flatten().flatten()
            },
            &|node| active.contains(node),
            report,
        );
    }
}
