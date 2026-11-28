use rustc_hir::def::DefKind;

pub(super) struct Family {
    pub(super) module: &'static str,
    // The trailing part of `module` that use sites must spell before a member.
    pub(super) spelling: &'static str,
    pub(super) members: Members,
    // Lower wins when several families reach the same definition.
    pub(super) priority: u8,
}

pub(super) enum Members {
    Functions(&'static [&'static str]),
    Named(&'static [&'static str]),
    // Functions and types, including those in the nested `error` module.
    Channel,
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
            Self::Named(names) => names.contains(&name),
            Self::Channel => data,
            Self::Owned { constants } => owned && (data || (*constants && kind == DefKind::Const)),
        }
    }
}

impl Family {
    const fn new(module: &'static str, spelling: &'static str, members: Members) -> Self {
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
}

// The prelude already exposes these without a namespace.
const PRELUDE: &[&str] = &["drop", "size_of", "size_of_val", "align_of", "align_of_val"];

pub(super) const FAMILIES: &[Family] = &[
    Family::new("std::process", "process", Members::Owned { constants: false }),
    Family::new("std::env", "env", Members::Functions(&[])),
    Family::new("std::mem", "mem", Members::Functions(PRELUDE)),
    Family::new("std::ptr", "ptr", Members::Functions(&[])),
    Family::new("std::thread", "thread", Members::Functions(&[])),
    Family::new("std::thread", "thread", Members::Named(&["JoinHandle", "Builder"])),
    Family::new("std::sync", "std::sync", Members::Named(&["Mutex", "RwLock"])),
    Family::new("std::time", "std::time", Members::Named(&["Instant"])),
    Family::new("std::io", "io", Members::Functions(&[])),
    Family::new("std::io", "io", Members::Named(&["Error", "ErrorKind", "Result"])),
    Family::new("std::fmt", "fmt", Members::Named(&["Error", "Result"])),
    Family::new("std::sync::mpsc", "std::sync::mpsc", Members::Channel),
    // std re-exports these definitions; core paths serve no_std crates.
    Family::new("core::mem", "mem", Members::Functions(PRELUDE)).fallback(),
    Family::new("core::ptr", "ptr", Members::Functions(&[])).fallback(),
    Family::new("core::fmt", "fmt", Members::Named(&["Error", "Result"])).fallback(),
    Family::new("anyhow", "anyhow", Members::Named(&["Error", "Result"])),
    Family::new("tokio::io", "tokio::io", Members::Owned { constants: false }),
    Family::new("tokio::task", "tokio::task", Members::Functions(&[])),
    Family::new(
        "tokio::task",
        "tokio::task",
        Members::Named(&["JoinHandle", "JoinError", "JoinSet"]),
    ),
    Family::new("tokio::process", "tokio::process", Members::Owned { constants: false }),
    Family::new("tokio::sync", "tokio::sync", Members::Named(&["Mutex", "RwLock"])),
    Family::new("tokio::time", "tokio::time", Members::Named(&["Instant"])),
    Family::new("tokio::sync::mpsc", "tokio::sync::mpsc", Members::Channel),
    Family::new("tokio::sync::oneshot", "tokio::sync::oneshot", Members::Channel),
    Family::new("tokio::sync::broadcast", "tokio::sync::broadcast", Members::Channel),
    Family::new("tokio::sync::watch", "tokio::sync::watch", Members::Channel),
    Family::new("parking_lot", "parking_lot", Members::Named(&["Mutex", "RwLock"])),
    // The root `tracing_subscriber::fmt()` re-export wins over `fmt::fmt()`.
    Family::new("tracing_subscriber", "tracing_subscriber", Members::Named(&["fmt"])),
    Family::new(
        "tracing_subscriber::fmt",
        "tracing_subscriber::fmt",
        Members::Owned { constants: false },
    )
    .fallback(),
    Family::new("rusqlite", "rusqlite", Members::Named(&["Error"])),
    Family::new("anstream", "anstream", Members::Named(&["stdout", "stderr"])),
    Family::new(
        "serde_json",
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
    Family::new(
        "serde_json::value",
        "serde_json::value",
        Members::Named(&["to_raw_value"]),
    ),
    Family::new(
        "toml",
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
    Family::new(
        "rmp_serde",
        "rmp_serde",
        Members::Named(&["from_read", "from_read_ref", "from_slice", "to_vec", "to_vec_named"]),
    ),
    Family::new(
        "rmp_serde::encode",
        "rmp_serde::encode",
        Members::Named(&["write", "write_named"]),
    ),
    Family::new(
        "postcard",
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
    Family::new(
        "ciborium",
        "ciborium",
        Members::Named(&["from_reader", "from_reader_with_buffer", "into_writer"]),
    ),
    Family::new(
        "hex",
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
    Family::new(
        "confique::toml",
        "confique::toml",
        Members::Named(&["template", "FormatOptions"]),
    ),
    Family::new(
        "confique::yaml",
        "confique::yaml",
        Members::Named(&["template", "FormatOptions"]),
    ),
    Family::new(
        "confique::json5",
        "confique::json5",
        Members::Named(&["template", "FormatOptions"]),
    ),
    Family::new("rustix::io", "rustix::io", Members::Owned { constants: false }),
    Family::new("libc", "libc", Members::Owned { constants: true }),
];
