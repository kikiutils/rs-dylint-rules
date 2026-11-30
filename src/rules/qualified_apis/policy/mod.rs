use std::collections::hash_map::Entry;

use foldhash::HashMap;
use rustc_hir::def::{
    DefKind,
    Res,
};
use rustc_lint::LateContext;
use rustc_span::{
    Symbol,
    def_id::{
        CRATE_DEF_INDEX,
        CrateNum,
        DefId,
    },
    sym,
};

mod families;

use self::families::{
    FAMILIES,
    Family,
};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Api {
    module: &'static str,
    name: Symbol,
    // The required suffix of the module path. `None` rejects every spelling.
    tail: Option<&'static str>,
    // Whether a fix may start with `root::`.
    pub(super) root_available: bool,
}

impl Api {
    pub(super) fn root(&self) -> &'static str {
        self.module.split_once("::").map_or(self.module, |(root, _)| root)
    }

    pub(super) fn full(&self) -> String {
        format!("{}::{}", self.module, self.name)
    }

    pub(super) fn accepts(&self, mut from_end: impl Iterator<Item = Symbol>) -> bool {
        self.tail.is_some_and(|tail| {
            from_end.next() == Some(self.name)
                && tail
                    .rsplit("::")
                    .all(|part| from_end.next().is_some_and(|symbol| symbol.as_str() == part))
        })
    }

    pub(super) fn message(&self) -> String {
        let module = self.module;
        let name = self.name.as_str();
        match self.tail {
            None => format!("use `{module}::{name}` instead of the standard `Result`"),
            Some(tail) if tail == module => format!("write this API as `{module}::{name}`"),
            Some(tail) => format!("write this API as `{tail}::{name}` or `{module}::{name}`"),
        }
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    apis: HashMap<DefId, Selection>,
}

struct Selection {
    priority: u8,
    api: Option<Api>,
}

impl Catalog {
    pub(super) fn build(cx: &LateContext<'_>) -> Self {
        let mut catalog = Self::default();
        for &krate in cx.tcx.crates(()) {
            let name = cx.tcx.crate_name(krate);
            // Fixes can be used after declaring a missing dependency directly.
            // std must already be a direct dependency.
            let root_available =
                name != sym::std || matches!(cx.tcx.extern_crate(krate), Some(entry) if entry.is_direct());

            let name = name.as_str();
            for family in FAMILIES.iter().filter(|family| family.krate() == name) {
                catalog.family(cx, krate, family, root_available);
            }
        }

        catalog.standard_result(cx);
        catalog
    }

    pub(super) fn get(&self, definition: DefId) -> Option<&Api> {
        self.apis.get(&definition)?.api.as_ref()
    }

    fn standard_result(&mut self, cx: &LateContext<'_>) {
        let Some(definition) = cx.tcx.get_diagnostic_item(sym::Result) else {
            return;
        };

        let api = Api {
            module: "anyhow",
            name: sym::Result,
            tail: None,
            root_available: true,
        };

        self.select(definition, api, 0);
    }

    fn family(&mut self, cx: &LateContext<'_>, krate: CrateNum, family: &'static Family, root_available: bool) {
        let root = DefId {
            krate,
            index: CRATE_DEF_INDEX,
        };

        let Some(module) = resolve(cx, root, family.module) else {
            return;
        };

        let tail = Some(family.spelling());
        for child in cx.tcx.module_children(module) {
            let Res::Def(kind, definition) = child.res else {
                continue;
            };

            let name = child.ident.name;
            if !child.vis.is_public() || !family.members.selects(kind, name, definition.krate == krate) {
                continue;
            }

            let api = Api {
                module: family.module,
                name,
                tail,
                root_available,
            };

            self.select(definition, api, family.priority);
        }
    }

    fn select(&mut self, definition: DefId, api: Api, priority: u8) {
        let candidate = Selection {
            priority,
            api: Some(api),
        };

        match self.apis.entry(definition) {
            Entry::Vacant(entry) => {
                entry.insert(candidate);
            },
            Entry::Occupied(mut entry) => {
                let selected = entry.get_mut();
                if priority < selected.priority {
                    *selected = candidate;
                } else if priority == selected.priority && selected.api != candidate.api {
                    // Ambiguous policies must never depend on family iteration order.
                    selected.api = None;
                }
            },
        }
    }
}

fn resolve(cx: &LateContext<'_>, root: DefId, path: &str) -> Option<DefId> {
    let mut definition = root;
    for segment in path.split("::").skip(1) {
        definition = cx
            .tcx
            .module_children(definition)
            .iter()
            .find_map(|child| match child.res {
                Res::Def(DefKind::Mod, definition) if child.vis.is_public() && child.ident.name.as_str() == segment => {
                    Some(definition)
                },
                _ => None,
            })?;
    }

    Some(definition)
}

#[cfg(test)]
mod tests {
    use rustc_span::{
        create_default_session_globals_then,
        def_id::LOCAL_CRATE,
    };

    use super::*;

    const DEFINITION: DefId = DefId {
        krate: LOCAL_CRATE,
        index: CRATE_DEF_INDEX,
    };

    fn api(module: &'static str) -> Api {
        Api {
            module,
            name: sym::forget,
            tail: Some("mem"),
            root_available: true,
        }
    }

    #[test]
    fn priority_decides_the_route_regardless_of_insertion_order() {
        for reversed in [false, true] {
            let mut entries = [(api("std::mem"), 0), (api("core::mem"), 1)];
            if reversed {
                entries.reverse();
            }

            let mut catalog = Catalog::default();
            for (api, priority) in entries {
                catalog.select(DEFINITION, api, priority);
            }

            assert_eq!(catalog.get(DEFINITION), Some(&api("std::mem")));
        }
    }

    #[test]
    fn conflicting_policies_of_equal_priority_manage_nothing() {
        let mut catalog = Catalog::default();
        catalog.select(DEFINITION, api("std::one::mem"), 0);
        catalog.select(DEFINITION, api("std::two::mem"), 0);
        assert!(catalog.get(DEFINITION).is_none());
    }

    #[test]
    fn spellings_must_end_with_the_whole_tail() {
        create_default_session_globals_then(|| {
            let api = api("std::mem");
            for spelled in [
                "mem::forget",
                "std::mem::forget",
                "::std::mem::forget",
                "crate::mem::forget",
            ] {
                assert!(api.accepts(spelled.rsplit("::").map(Symbol::intern)), "{spelled}");
            }

            for spelled in ["forget", "imem::forget", "mem::forget::inner", "memory::forget"] {
                assert!(!api.accepts(spelled.rsplit("::").map(Symbol::intern)), "{spelled}");
            }
        });
    }
}
