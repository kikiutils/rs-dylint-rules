use rustc_hir::def::DefKind;
use rustc_span::Symbol;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Route {
    pub(super) module: &'static str,
    pub(super) suffix: Option<&'static str>,
    // Lower wins when several families reach the same definition.
    pub(super) priority: u8,
}

impl Route {
    pub(super) fn root(&self) -> &'static str {
        self.module.split_once("::").map_or(self.module, |(root, _)| root)
    }
}

pub(super) struct Family {
    pub(super) route: Route,
    pub(super) members: Members,
}

pub(super) enum Members {
    Functions { except: &'static [&'static str] },
    // A module sharing a listed name stays unmanaged.
    Named(&'static [&'static str]),
    FunctionsAndTypes,
    DefinedInCrate { constants: bool },
}

impl Members {
    pub(super) fn selects(&self, kind: DefKind, name: Symbol, owned: bool) -> bool {
        let data = matches!(
            kind,
            DefKind::Fn | DefKind::Struct | DefKind::Enum | DefKind::Union | DefKind::TyAlias
        );

        match self {
            Self::Functions { except } => kind == DefKind::Fn && !except.contains(&name.as_str()),
            Self::Named(names) => kind != DefKind::Mod && names.contains(&name.as_str()),
            Self::FunctionsAndTypes => data,
            Self::DefinedInCrate { constants } => owned && (data || (*constants && kind == DefKind::Const)),
        }
    }
}

impl Family {
    const fn short(module: &'static str, members: Members) -> Self {
        let mut start = module.len();
        while start > 0 && module.as_bytes()[start - 1] != b':' {
            start -= 1;
        }

        Self {
            route: Route {
                module,
                suffix: Some(module.split_at(start).1),
                priority: 0,
            },
            members,
        }
    }

    const fn full(module: &'static str, members: Members) -> Self {
        Self {
            route: Route {
                module,
                suffix: Some(module),
                priority: 0,
            },
            members,
        }
    }

    const fn fallback(mut self) -> Self {
        self.route.priority = 1;
        self
    }
}

const PRELUDE_FUNCTIONS: &[&str] = &["drop", "size_of", "size_of_val", "align_of", "align_of_val"];
const LOCK_TYPES: &[&str] = &["Mutex", "MutexGuard", "RwLock", "RwLockReadGuard", "RwLockWriteGuard"];

pub(super) const FAMILIES: &[Family] = &[
    Family::short("std::process", Members::DefinedInCrate { constants: false }),
    Family::short("std::env", Members::Functions { except: &[] }),
    Family::short(
        "std::mem",
        Members::Functions {
            except: PRELUDE_FUNCTIONS,
        },
    ),
    Family::short("std::ptr", Members::Functions { except: &[] }),
    Family::short("std::thread", Members::Functions { except: &[] }),
    Family::short("std::thread", Members::Named(&["JoinHandle", "Builder"])),
    Family::full("std::sync", Members::Named(LOCK_TYPES)),
    Family::full("std::time", Members::Named(&["Instant"])),
    Family::short("std::io", Members::Functions { except: &[] }),
    Family::short("std::io", Members::Named(&["Error", "ErrorKind", "Result"])),
    Family::short("std::fmt", Members::Named(&["Error", "Result"])),
    Family::full("std::sync::mpsc", Members::FunctionsAndTypes),
    // std re-exports these definitions; core paths serve no_std crates.
    Family::short(
        "core::mem",
        Members::Functions {
            except: PRELUDE_FUNCTIONS,
        },
    )
    .fallback(),
    Family::short("core::ptr", Members::Functions { except: &[] }).fallback(),
    Family::short("core::fmt", Members::Named(&["Error", "Result"])).fallback(),
    Family::full("anyhow", Members::Named(&["Error", "Result"])),
    Family::full("tokio::io", Members::DefinedInCrate { constants: false }),
    Family::full("tokio::task", Members::Functions { except: &[] }),
    Family::full("tokio::task", Members::Named(&["JoinHandle", "JoinError", "JoinSet"])),
    Family::full("tokio::process", Members::DefinedInCrate { constants: false }),
    Family::full("tokio::sync", Members::Named(LOCK_TYPES)),
    Family::full("tokio::time", Members::Named(&["Instant"])),
    Family::full("tokio::sync::mpsc", Members::FunctionsAndTypes),
    Family::full("tokio::sync::oneshot", Members::FunctionsAndTypes),
    Family::full("tokio::sync::broadcast", Members::FunctionsAndTypes),
    Family::full("tokio::sync::watch", Members::FunctionsAndTypes),
    Family::full("tokio::sync::mpsc::error", Members::FunctionsAndTypes),
    Family::full("tokio::sync::oneshot::error", Members::FunctionsAndTypes),
    Family::full("tokio::sync::broadcast::error", Members::FunctionsAndTypes),
    Family::full("tokio::sync::watch::error", Members::FunctionsAndTypes),
    Family::full("parking_lot", Members::Named(LOCK_TYPES)),
    // The root `tracing_subscriber::fmt()` re-export wins over `fmt::fmt()`.
    Family::full("tracing_subscriber", Members::Named(&["fmt"])),
    Family::full("tracing_subscriber::fmt", Members::DefinedInCrate { constants: false }).fallback(),
    Family::full("rusqlite", Members::Named(&["Error"])),
    Family::full("anstream", Members::Named(&["stdout", "stderr"])),
    Family::full(
        "serde_json",
        Members::Named(&[
            "from_reader",
            "from_slice",
            "from_str",
            "from_value",
            "to_string",
            "to_string_pretty",
            "to_vec",
            "to_vec_pretty",
            "to_writer",
            "to_writer_pretty",
            "to_value",
            "Value",
            "Map",
            "Number",
            "Error",
            "Result",
        ]),
    ),
    Family::full("serde_json::value", Members::Named(&["to_raw_value"])),
    Family::full(
        "toml",
        Members::Named(&[
            "from_slice",
            "from_str",
            "to_string",
            "to_string_pretty",
            "Value",
            "Table",
        ]),
    ),
    Family::full(
        "rmp_serde",
        Members::Named(&["from_read", "from_read_ref", "from_slice", "to_vec", "to_vec_named"]),
    ),
    Family::full("rmp_serde::encode", Members::Named(&["write", "write_named"])),
    Family::full(
        "postcard",
        Members::Named(&[
            "from_bytes",
            "from_bytes_cobs",
            "from_bytes_crc32",
            "from_eio",
            "from_io",
            "serialize_with_flavor",
            "take_from_bytes",
            "take_from_bytes_cobs",
            "take_from_bytes_crc32",
            "to_allocvec",
            "to_allocvec_cobs",
            "to_allocvec_crc32",
            "to_eio",
            "to_extend",
            "to_io",
            "to_slice",
            "to_slice_cobs",
            "to_slice_crc32",
            "to_stdvec",
            "to_stdvec_cobs",
            "to_stdvec_crc32",
            "to_vec",
            "to_vec_cobs",
            "to_vec_crc32",
        ]),
    ),
    Family::full(
        "ciborium",
        Members::Named(&["from_reader", "from_reader_with_buffer", "into_writer"]),
    ),
    Family::full(
        "hex",
        Members::Named(&[
            "encode",
            "encode_upper",
            "encode_to_slice",
            "decode",
            "decode_to_slice",
            "serialize",
            "serialize_upper",
            "deserialize",
        ]),
    ),
    Family::full("confique::toml", Members::Named(&["template", "FormatOptions"])),
    Family::full("confique::yaml", Members::Named(&["template", "FormatOptions"])),
    Family::full("confique::json5", Members::Named(&["template", "FormatOptions"])),
    Family::full("rustix::io", Members::DefinedInCrate { constants: false }),
    Family::full("libc", Members::DefinedInCrate { constants: true }),
];
