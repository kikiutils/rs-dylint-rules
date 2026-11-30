use foldhash::HashMap;
use ra_ap_syntax::TextRange;
use rustc_hir::HirId;
use rustc_lint::LateContext;
use rustc_span::{
    Span,
    def_id::LocalModId,
};

use crate::workspace::{
    ModuleFile,
    Workspace,
};

pub(crate) struct Fact<T> {
    pub(crate) range: TextRange,
    module: LocalModId,
    pub(crate) value: T,
}

pub(crate) struct Facts<T> {
    files: HashMap<usize, Vec<Fact<T>>>,
}

impl<T> Default for Facts<T> {
    fn default() -> Self {
        Self {
            files: HashMap::default(),
        }
    }
}

impl<T> Facts<T> {
    pub(crate) fn record(&mut self, cx: &LateContext<'_>, workspace: &mut Workspace, span: Span, id: HirId, value: T) {
        let Some((file_id, range)) = workspace.locate(cx, span) else {
            return;
        };

        self.files.entry(file_id).or_default().push(Fact {
            range,
            module: cx.tcx.parent_module(id),
            value,
        });
    }

    // One value per range, or None when facts recorded at the same range disagree.
    pub(crate) fn resolve(&mut self, file: &ModuleFile) -> HashMap<TextRange, Option<T>>
    where
        T: Copy + PartialEq,
    {
        let mut values = HashMap::default();
        for fact in self.take(file) {
            values
                .entry(fact.range)
                .and_modify(|value: &mut Option<T>| {
                    if *value != Some(fact.value) {
                        *value = None;
                    }
                })
                .or_insert(Some(fact.value));
        }

        values
    }

    pub(crate) fn take(&mut self, file: &ModuleFile) -> impl Iterator<Item = Fact<T>> {
        self.files
            .remove(&file.id)
            .into_iter()
            .flatten()
            .filter(move |fact| file.contains(fact.module))
    }
}
