use std::{
    cell::OnceCell,
    collections::BTreeMap,
};

use foldhash::{
    HashMap,
    HashMapExt,
    HashSet,
    HashSetExt,
};
use pathkit::{
    Path,
    path,
    sync_fs_ops::SyncFsOps,
};
use ra_ap_syntax::TextRange;
use rustc_lint::{
    LateContext,
    LintContext,
};
use rustc_span::{
    BytePos,
    FileName,
    Span,
    def_id::LocalModId,
};

pub(crate) struct ModuleFile {
    pub(crate) id: usize,
    pub(crate) anchor: Span,
    modules: HashMap<LocalModId, TextRange>,
}

impl ModuleFile {
    pub(crate) fn contains(&self, module: LocalModId) -> bool {
        self.modules.contains_key(&module)
    }

    // Distinct inline modules can be fixed independently. Equal source ranges
    // in different modules refer to the same physical source.
    pub(crate) fn can_fix(&self) -> bool {
        if self.modules.len() < 2 {
            return true;
        }

        let mut seen = HashSet::with_capacity(self.modules.len());
        self.modules.values().all(|range| seen.insert(range))
    }
}

#[derive(Default)]
pub(crate) struct Workspace {
    root: OnceCell<Option<Path>>,
    by_start: HashMap<BytePos, Option<usize>>,
    by_path: BTreeMap<Path, usize>,
    files: Vec<ModuleFile>,
}

impl Workspace {
    pub(crate) fn locate(&mut self, cx: &LateContext<'_>, span: Span) -> Option<(usize, TextRange)> {
        if span.is_dummy() {
            return None;
        }

        let map = cx.sess().source_map();
        let file = map.lookup_source_file(span.lo());
        if !file.contains(span.hi()) {
            return None;
        }

        let id = (*self.by_start.entry(file.start_pos).or_insert_with(|| {
            let FileName::Real(name) = &file.name else { return None };
            let root = self
                .root
                .get_or_init(|| path!(map.working_dir().local_path()?).canonicalize_sync().ok())
                .as_ref()?;

            let path = path!(name.local_path()?).canonicalize_sync().ok()?;
            if !path.starts_with(root) {
                return None;
            }

            // rustc can load the same file through more than one path.
            Some(*self.by_path.entry(path).or_insert_with(|| {
                let id = self.files.len();
                self.files.push(ModuleFile {
                    id,
                    anchor: span,
                    modules: HashMap::new(),
                });

                id
            }))
        }))?;

        Some((
            id,
            TextRange::new(
                file.original_relative_byte_pos(span.lo()).0.into(),
                file.original_relative_byte_pos(span.hi()).0.into(),
            ),
        ))
    }

    pub(crate) fn module(&mut self, cx: &LateContext<'_>, span: Span, module: LocalModId) {
        if let Some((id, range)) = self.locate(cx, span) {
            self.files[id].modules.insert(module, range);
        }
    }

    pub(crate) fn module_files(&self) -> impl Iterator<Item = (&Path, &ModuleFile)> {
        // Keep diagnostic order deterministic and exclude include! fragments.
        self.by_path
            .iter()
            .map(|(path, &id)| (path, &self.files[id]))
            .filter(|(_, file)| !file.modules.is_empty())
    }
}
