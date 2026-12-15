# TODO

- [ ] 新增規則：把手動折行的連續 `//` 註解合併成一行並提供自動修正，移植 eslint-config 的 `kikiutils/no-wrapped-comment`。目前命中：ECP 23、ws.io-server 11、pack-rs 6 處。優先度中低：主要問題是註解太多，折行是次要。
- [ ] 新增規則：`expr?; Ok(())` 改成直接回傳 `expr`。目前只有 ECP `apis.rs:44` 一處適用，收益低，不建議做。
- [ ] 新增規則 `prefer_pathkit_fs_ops`：只在相依 pathkit 的 crate 生效。對解析到 `std::fs::*`、`tokio::fs::*` 與會做 IO 的 `std::path::Path` 方法（`exists`、`is_file`、`metadata`、`read_dir` 等）的呼叫，以方法名到 pathkit 的 `SyncFsOps`（std）／`AsyncFsOps`（tokio）查找，有對應方法才報錯並提示改用。名稱不同的用對照表（`rename` → `rename_to`、`copy` → `copy_file`、`hard_link` → `hard_link_to`、`soft_link`／`symlink` → `symlink_to`）。pathkit 沒有的 API（如 `File`／`OpenOptions` 自訂 flag）不報，避免得先回頭補 pathkit；pathkit 補上後規則自動開始要求改用。不用 clippy `disallowed-methods`：靜態清單要跟 pathkit 手動同步、無法只對相依 pathkit 的 crate 生效，`tokio::fs` 路徑在無 tokio 的 crate 需 `allow-invalid`，會連打錯的路徑也一起靜音。目前命中 0，屬防再犯（曾被糾正兩次）。
