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
    Members,
    Route,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Api {
    route: &'static Route,
    name: Symbol,
    pub(super) can_suggest_root: bool,
}

impl Api {
    const STANDARD_RESULT: Self = Self {
        route: &Route {
            module: "anyhow",
            suffix: None,
            priority: 0,
        },
        name: sym::Result,
        can_suggest_root: true,
    };

    pub(super) fn root(&self) -> &'static str {
        self.route.root()
    }

    pub(super) fn full(&self) -> String {
        format!("{}::{}", self.route.module, self.name)
    }

    pub(super) fn accepts(&self, mut from_end: impl Iterator<Item = Symbol>) -> bool {
        self.route.suffix.is_some_and(|suffix| {
            from_end.next() == Some(self.name)
                && suffix
                    .rsplit("::")
                    .all(|part| from_end.next().is_some_and(|symbol| symbol.as_str() == part))
        })
    }

    pub(super) fn message(&self) -> String {
        let module = self.route.module;
        let name = self.name.as_str();
        match self.route.suffix {
            None => format!("use `{module}::{name}` instead of the standard `Result`"),
            Some(suffix) if suffix == module => format!("write this API as `{module}::{name}`"),
            Some(suffix) => format!("write this API as `{suffix}::{name}` or `{module}::{name}`"),
        }
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    apis: HashMap<DefId, Selection>,
    owned: HashMap<CrateNum, Vec<&'static Family>>,
}

enum Selection {
    Resolved(Api),
    Ambiguous(u8),
}

impl Catalog {
    pub(super) fn build(cx: &LateContext<'_>, standard_result: Option<DefId>) -> Self {
        let mut catalog = Self::default();
        for &krate in cx.tcx.crates(()) {
            let name = cx.tcx.crate_name(krate);
            let name = name.as_str();
            for family in FAMILIES.iter().filter(|family| family.route.root() == name) {
                if matches!(family.members, Members::DefinedInCrate { .. }) {
                    catalog.owned.entry(krate).or_default().push(family);
                } else {
                    catalog.family(cx, krate, family);
                }
            }
        }

        if let Some(definition) = standard_result {
            catalog.select(definition, Api::STANDARD_RESULT);
        }

        catalog
    }

    pub(super) fn get(&self, definition: DefId) -> Option<&Api> {
        match self.apis.get(&definition)? {
            Selection::Resolved(api) => Some(api),
            Selection::Ambiguous(_) => None,
        }
    }

    pub(super) fn lookup(&mut self, cx: &LateContext<'_>, definition: DefId) -> Option<&Api> {
        // These families cannot change the policy of a definition owned by another crate.
        if let Some(families) = self.owned.remove(&definition.krate) {
            for family in families {
                self.family(cx, definition.krate, family);
            }
        }

        self.get(definition)
    }

    fn family(&mut self, cx: &LateContext<'_>, krate: CrateNum, family: &'static Family) {
        let root = DefId {
            krate,
            index: CRATE_DEF_INDEX,
        };

        let Some(module) = resolve(cx, root, family.route.module) else {
            return;
        };

        // Users can add a missing dependency, but a fix must respect a crate's choice of no_std.
        let can_suggest_root = cx.tcx.crate_name(krate) != sym::std
            || matches!(cx.tcx.extern_crate(krate), Some(entry) if entry.is_direct());

        for child in cx.tcx.module_children(module) {
            let Res::Def(kind, definition) = child.res else {
                continue;
            };

            let name = child.ident.name;
            if !child.vis.is_public() || !family.members.selects(kind, name, definition.krate == krate) {
                continue;
            }

            let api = Api {
                route: &family.route,
                name,
                can_suggest_root,
            };

            self.select(definition, api);
        }
    }

    fn select(&mut self, definition: DefId, api: Api) {
        self.apis
            .entry(definition)
            .and_modify(|selected| {
                let priority = match selected {
                    Selection::Resolved(previous) if *previous == api => return,
                    Selection::Resolved(previous) => previous.route.priority,
                    Selection::Ambiguous(priority) => *priority,
                };

                if api.route.priority < priority {
                    *selected = Selection::Resolved(api);
                } else if api.route.priority == priority {
                    *selected = Selection::Ambiguous(priority);
                }
            })
            .or_insert(Selection::Resolved(api));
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
            route: &FAMILIES
                .iter()
                .find(|family| family.route.module == module)
                .expect("test policy")
                .route,
            name: sym::forget,
            can_suggest_root: true,
        }
    }

    #[test]
    fn only_a_unique_highest_priority_route_is_selected() {
        let cases: &[(&[&str], Option<&str>)] = &[
            (&["std::mem", "core::mem"], Some("std::mem")),
            (&["core::mem", "std::mem"], Some("std::mem")),
            (&["std::mem", "std::mem"], Some("std::mem")),
            (&["std::mem", "std::ptr"], None),
            (&["std::mem", "std::ptr", "core::mem"], None),
            (&["core::mem", "core::ptr", "std::mem"], Some("std::mem")),
        ];

        for &(modules, expected) in cases {
            let mut catalog = Catalog::default();
            for &module in modules {
                catalog.select(DEFINITION, api(module));
            }

            assert_eq!(catalog.get(DEFINITION).copied(), expected.map(api), "{modules:?}");
        }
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
