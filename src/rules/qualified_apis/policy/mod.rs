use kikiutils::types::fx_collections::FxHashMap;
use rustc_hir::def::{
    DefKind,
    Res,
};
use rustc_lint::LateContext;
use rustc_span::{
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
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Api {
    // Written by fixes.
    pub(super) full: String,
    // Trailing path that use sites must spell; `None` rejects every spelling.
    pub(super) tail: Option<String>,
    pub(super) root: Root,
}

// The crate that `full` starts with; `krate` is the loaded crate, when known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Root {
    pub(super) name: &'static str,
    pub(super) krate: Option<CrateNum>,
}

impl Api {
    pub(super) fn accepts(&self, spelled: &str) -> bool {
        let spelled = spelled.strip_prefix("::").unwrap_or(spelled);
        self.tail.as_deref().is_some_and(|tail| {
            spelled == tail || spelled.strip_suffix(tail).is_some_and(|prefix| prefix.ends_with("::"))
        })
    }

    pub(super) fn message(&self) -> String {
        match self.tail.as_deref() {
            None => format!("use `{}` instead of the standard `Result`", self.full),
            Some(tail) if tail == self.full => format!("write this API as `{tail}`"),
            Some(tail) => format!("write this API as `{tail}` or `{}`", self.full),
        }
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    apis: FxHashMap<DefId, Selection>,
}

struct Selection {
    priority: u8,
    api: Option<Api>,
}

impl Catalog {
    pub(super) fn build(cx: &LateContext<'_>) -> Self {
        let mut catalog = Self::default();
        for family in FAMILIES {
            let name = family.module.split("::").next().unwrap_or_default();
            for &krate in cx.tcx.crates(()) {
                if cx.tcx.crate_name(krate).as_str() == name {
                    catalog.family(cx, krate, family);
                }
            }
        }

        catalog.standard_result(cx);
        catalog
    }

    // A struct constructor is managed as its struct; enum variants are not managed.
    pub(super) fn get(&self, cx: &LateContext<'_>, definition: DefId) -> Option<(DefId, &Api)> {
        let definition = if matches!(cx.tcx.def_kind(definition), DefKind::Ctor(..)) {
            cx.tcx.opt_parent(definition)?
        } else {
            definition
        };

        self.apis.get(&definition)?.api.as_ref().map(|api| (definition, api))
    }

    fn standard_result(&mut self, cx: &LateContext<'_>) {
        let Some(definition) = cx.tcx.get_diagnostic_item(sym::Result) else {
            return;
        };

        let api = Api {
            full: "anyhow::Result".to_owned(),
            tail: None,
            root: Root {
                name: "anyhow",
                krate: None,
            },
        };

        self.select(definition, api, 0);
    }

    fn family(&mut self, cx: &LateContext<'_>, krate: CrateNum, family: &'static Family) {
        let root = DefId {
            krate,
            index: CRATE_DEF_INDEX,
        };

        if let Some(module) = resolve(cx, root, family.module) {
            self.members(cx, krate, module, family, "");
        }
    }

    fn members(&mut self, cx: &LateContext<'_>, krate: CrateNum, module: DefId, family: &'static Family, nested: &str) {
        for child in cx.tcx.module_children(module) {
            let Res::Def(kind, definition) = child.res else {
                continue;
            };

            if !child.vis.is_public() {
                continue;
            }

            let name = child.ident.name.as_str();
            if matches!(family.members, Members::Channel)
                && kind == DefKind::Mod
                && name == "error"
                && nested.is_empty()
            {
                self.members(cx, krate, definition, family, "error::");
                continue;
            }

            if !family.members.selects(kind, name, definition.krate == krate) {
                continue;
            }

            let api = Api {
                full: format!("{}::{nested}{name}", family.module),
                tail: Some(format!("{}::{nested}{name}", family.spelling)),
                root: Root {
                    name: family.module.split("::").next().unwrap_or_default(),
                    krate: Some(krate),
                },
            };

            self.select(definition, api, family.priority);
        }
    }

    fn select(&mut self, definition: DefId, api: Api, priority: u8) {
        self.apis
            .entry(definition)
            .and_modify(|selected| {
                if priority < selected.priority {
                    selected.priority = priority;
                    selected.api = Some(api.clone());
                } else if priority == selected.priority && selected.api.as_ref() != Some(&api) {
                    // Ambiguous policies must never depend on family iteration order.
                    selected.api = None;
                }
            })
            .or_insert(Selection {
                priority,
                api: Some(api),
            });
    }
}

fn resolve(cx: &LateContext<'_>, root: DefId, path: &str) -> Option<DefId> {
    let mut definition = root;
    for segment in path.split("::").skip(1) {
        definition = cx.tcx.module_children(definition).iter().find_map(|child| {
            if !child.vis.is_public() || child.ident.name.as_str() != segment {
                return None;
            }

            match child.res {
                Res::Def(DefKind::Mod, definition) => Some(definition),
                _ => None,
            }
        })?;
    }

    Some(definition)
}

#[cfg(test)]
mod tests {
    use rustc_span::def_id::LOCAL_CRATE;

    use super::*;

    impl Catalog {
        fn selected(&self) -> Option<&Api> {
            self.apis.get(&DEFINITION)?.api.as_ref()
        }
    }

    const DEFINITION: DefId = DefId {
        krate: LOCAL_CRATE,
        index: CRATE_DEF_INDEX,
    };

    fn api(module: &'static str) -> Api {
        Api {
            full: format!("{module}::take"),
            tail: Some("mem::take".to_owned()),
            root: Root {
                name: "std",
                krate: None,
            },
        }
    }

    #[test]
    fn priority_decides_the_route_regardless_of_insertion_order() {
        for reversed in [false, true] {
            let mut entries = vec![(api("std::mem"), 0), (api("core::mem"), 1)];
            if reversed {
                entries.reverse();
            }

            let mut catalog = Catalog::default();
            for (api, priority) in entries {
                catalog.select(DEFINITION, api, priority);
            }

            assert_eq!(catalog.selected(), Some(&api("std::mem")));
        }
    }

    #[test]
    fn conflicting_policies_of_equal_priority_manage_nothing() {
        let mut catalog = Catalog::default();
        catalog.select(DEFINITION, api("one::mem"), 0);
        catalog.select(DEFINITION, api("two::mem"), 0);
        assert!(catalog.selected().is_none());
    }

    #[test]
    fn spellings_must_end_with_the_whole_tail() {
        let api = api("std::mem");
        for spelled in ["mem::take", "std::mem::take", "::std::mem::take", "crate::mem::take"] {
            assert!(api.accepts(spelled), "{spelled}");
        }

        for spelled in ["take", "imem::take", "mem::take::inner", "memory::take"] {
            assert!(!api.accepts(spelled), "{spelled}");
        }
    }
}
