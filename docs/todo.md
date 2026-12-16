# TODO

- [ ] Add `prefer_pathkit_fs_ops` only for crates that depend on pathkit. Flag resolved `std::fs`, `tokio::fs` and `std::path::Path` I/O calls only when a matching pathkit method exists. Suggest `SyncFsOps` (`_sync` suffix) for std and `AsyncFsOps` for Tokio. Map `rename` → `rename_to`, `copy` → `copy_file`, `hard_link` → `hard_link_to` and `soft_link`/`symlink` → `symlink_to` before adding the suffix. Query the traits directly. Clippy's static list cannot track available methods or scope the rule to pathkit users.
