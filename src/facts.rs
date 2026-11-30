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

    // A range observed with conflicting values remains present with no resolved value.
    pub(crate) fn take_resolved(&mut self, file: &ModuleFile) -> HashMap<TextRange, Option<T>>
    where
        T: Copy + Eq,
    {
        let mut values = HashMap::default();
        for fact in self.take(file) {
            let value = values.entry(fact.range).or_insert(Some(fact.value));
            if *value != Some(fact.value) {
                *value = None;
            }
        }

        values
    }

    pub(crate) fn take(&mut self, file: &ModuleFile) -> impl Iterator<Item = Fact<T>> {
        self.files
            .remove(&file.id)
            .unwrap_or_default()
            .into_iter()
            .filter(move |fact| file.contains(fact.module))
    }
}
