use rustc_hir::def::DefKind;

pub(super) struct Family {
    pub(super) module: &'static str,
    spelling: Spelling,
    pub(super) members: Members,
    // Lower wins when several families reach the same definition.
    pub(super) priority: u8,
}

// How much of `module` use sites must spell before a member.
enum Spelling {
    Last,
    Whole,
}

pub(super) enum Members {
    Functions(&'static [&'static str]),
    // Named functions and types; a module with the same name stays unmanaged.
    Named(&'static [&'static str]),
    // Every public function and type.
    Data,
    // Items defined by the family's own crate rather than re-exported into it.
    Owned { constants: bool },
}

impl Members {
    pub(super) fn selects(&self, kind: DefKind, name: &str, owned: bool) -> bool {
        let data = matches!(
            kind,
            DefKind::Fn | DefKind::Struct | DefKind::Enum | DefKind::Union | DefKind::TyAlias
        );

        match self {
            Self::Functions(excluded) => kind == DefKind::Fn && !excluded.contains(&name),
            Self::Named(names) => kind != DefKind::Mod && names.contains(&name),
            Self::Data => data,
            Self::Owned { constants } => owned && (data || (*constants && kind == DefKind::Const)),
        }
    }
}

impl Family {
    const fn short(module: &'static str, members: Members) -> Self {
        Self::new(module, Spelling::Last, members)
    }

    const fn full(module: &'static str, members: Members) -> Self {
        Self::new(module, Spelling::Whole, members)
    }

    const fn new(module: &'static str, spelling: Spelling, members: Members) -> Self {
        Self {
            module,
            spelling,
            members,
            priority: 0,
        }
    }

    const fn fallback(mut self) -> Self {
        self.priority = 1;
        self
    }

    pub(super) fn krate(&self) -> &'static str {
        self.module.split("::").next().unwrap_or_default()
    }

    pub(super) fn spelling(&self) -> &'static str {
        match self.spelling {
            Spelling::Last => self.module.rsplit("::").next().unwrap_or_default(),
            Spelling::Whole => self.module,
        }
    }
}

// The prelude already exposes these without a namespace.
const PRELUDE: &[&str] = &["drop", "size_of", "size_of_val", "align_of", "align_of_val"];

pub(super) const FAMILIES: &[Family] = &[
    Family::short("std::process", Members::Owned { constants: false }),
    Family::short("std::env", Members::Functions(&[])),
    Family::short("std::mem", Members::Functions(PRELUDE)),
    Family::short("std::ptr", Members::Functions(&[])),
    Family::short("std::thread", Members::Functions(&[])),
    Family::short("std::thread", Members::Named(&["JoinHandle", "Builder"])),
    Family::full("std::sync", Members::Named(&["Mutex", "RwLock"])),
    Family::full("std::time", Members::Named(&["Instant"])),
    Family::short("std::io", Members::Functions(&[])),
    Family::short("std::io", Members::Named(&["Error", "ErrorKind", "Result"])),
    Family::short("std::fmt", Members::Named(&["Error", "Result"])),
    Family::full("std::sync::mpsc", Members::Data),
    // std re-exports these definitions; core paths serve no_std crates.
    Family::short("core::mem", Members::Functions(PRELUDE)).fallback(),
    Family::short("core::ptr", Members::Functions(&[])).fallback(),
    Family::short("core::fmt", Members::Named(&["Error", "Result"])).fallback(),
    Family::full("anyhow", Members::Named(&["Error", "Result"])),
    Family::full("tokio::io", Members::Owned { constants: false }),
    Family::full("tokio::task", Members::Functions(&[])),
    Family::full("tokio::task", Members::Named(&["JoinHandle", "JoinError", "JoinSet"])),
    Family::full("tokio::process", Members::Owned { constants: false }),
    Family::full("tokio::sync", Members::Named(&["Mutex", "RwLock"])),
    Family::full("tokio::time", Members::Named(&["Instant"])),
    Family::full("tokio::sync::mpsc", Members::Data),
    Family::full("tokio::sync::oneshot", Members::Data),
    Family::full("tokio::sync::broadcast", Members::Data),
    Family::full("tokio::sync::watch", Members::Data),
    Family::full("tokio::sync::mpsc::error", Members::Data),
    Family::full("tokio::sync::oneshot::error", Members::Data),
    Family::full("tokio::sync::broadcast::error", Members::Data),
    Family::full("tokio::sync::watch::error", Members::Data),
    Family::full("parking_lot", Members::Named(&["Mutex", "RwLock"])),
    // The root `tracing_subscriber::fmt()` re-export wins over `fmt::fmt()`.
    Family::full("tracing_subscriber", Members::Named(&["fmt"])),
    Family::full("tracing_subscriber::fmt", Members::Owned { constants: false }).fallback(),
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
    Family::full("rustix::io", Members::Owned { constants: false }),
    Family::full("libc", Members::Owned { constants: true }),
];
