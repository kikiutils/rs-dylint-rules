# TODO

- [ ] 新增規則：把手動折行的連續 `//` 註解合併成一行並提供自動修正，移植 eslint-config 的 `kikiutils/no-wrapped-comment`。目前命中：ECP 23、ws.io-server 11、pack-rs 6 處。優先度中低：主要問題是註解太多，折行是次要。
- [ ] 新增規則：`expr?; Ok(())` 改成直接回傳 `expr`。目前只有 ECP `apis.rs:44` 一處適用，收益低，不建議做。
- [ ] 新增規則 `prefer_pathkit_fs_ops`：只在相依 pathkit 的 crate 生效。對解析到 `std::fs::*`、`tokio::fs::*` 與會做 IO 的 `std::path::Path` 方法（`exists`、`is_file`、`metadata`、`read_dir` 等）的呼叫，以方法名到 pathkit 的 `SyncFsOps`（std）／`AsyncFsOps`（tokio）查找，有對應方法才報錯並提示改用。名稱不同的用對照表（`rename` → `rename_to`、`copy` → `copy_file`、`hard_link` → `hard_link_to`、`soft_link`／`symlink` → `symlink_to`）。pathkit 沒有的 API（如 `File`／`OpenOptions` 自訂 flag）不報，避免得先回頭補 pathkit；pathkit 補上後規則自動開始要求改用。不用 clippy `disallowed-methods`：靜態清單要跟 pathkit 手動同步、無法只對相依 pathkit 的 crate 生效，`tokio::fs` 路徑在無 tokio 的 crate 需 `allow-invalid`，會連打錯的路徑也一起靜音。目前命中 0，屬防再犯（曾被糾正兩次）。
- [ ] `qualified_apis`：`std::sync`、`tokio::sync`、`parking_lot` 的 Named 清單加入 `MutexGuard`、`RwLockReadGuard`、`RwLockWriteGuard`，與 `Mutex`／`RwLock` 一致（三者 guard 同名，同樣有歧義）。

# 待實作規則

## guard-must-use

- pub 型別若有本地手寫的 `impl Drop`，卻沒標 `#[must_use]`，就診斷；auto-fix 補上 `#[must_use]`。
- 原因：`init_logger(opts)?;` 會讓 guard 立刻 drop（例如 `LoggerGuard` 一 drop 日誌 worker 就停止）；型別沒標 `#[must_use]` 時 `unused_must_use` 不會報。rustc／clippy 沒有對應 lint，clippy 提案中的 `missing_must_use` 是針對所有 pub 型別的 restriction lint。
- 範圍：只看型別本身有手寫 `Drop` 的情況，欄位含 Drop 型別不算。不要求 `#[must_use = "..."]` 帶訊息，因為訊息無法自動產生。

## prefer-thiserror（僅診斷）

- 非 derive 展開產生、手寫的 `impl std::error::Error for T` 要診斷，改用 `thiserror::Error`；T 實作 `Error` 時，手寫的 `impl From<E> for T` 也診斷，改用 `#[from]`。
- 不提供修正：`Display` 的內容要改寫成 `#[error(...)]`，無法安全自動轉換。
- 範圍：只看實作 `Error` 的型別，只有 `Display` 的型別不納入；crate 沒有依賴 thiserror 也照樣診斷。

## no-sleep-in-tests（僅診斷）

- 測試範圍內呼叫 `std::thread::sleep`、`tokio::time::{sleep, sleep_until}` 就診斷，依 DefId 判定。測試範圍指 `#[test]`／`#[tokio::test]` 函式、`#[cfg(test)]` mod，以及整合測試 crate。
- 不提供修正：正確改法要看測試在等什麼（channel、`Notify`、有逾時的條件輪詢）。`start_paused = true` 需要 tokio 的 `test-util`、只能用在 current_thread，還會讓 `timeout` 在等真實 I/O 時提前觸發，因此只在診斷訊息中提及。
- 沿用 crate 層級診斷，不支援局部豁免：現有 repo 的測試中，sleep 只出現過一次，而且是可以拿掉的。

## blocking-in-async（僅診斷）

- 在 async fn、async block、async closure 的本體內，呼叫確定會阻塞的 std API 就診斷：`std::fs` 的函式、`std::thread::sleep`、`std::process::Command::{output, status}`、`std::net` 的連線與讀寫。依 DefId 判定。
- 不跨函式追蹤；`spawn_blocking`、`block_in_place` 等同步 closure 內不算。std `Mutex::lock` 與 `thread::spawn` 不列入：guard 不跨 await 時用 std Mutex 是預期的寫法。
- 自己實作，不採用 anti-slopr、li-kai/rust-lints：這兩個 lib 都無法只啟用單一 lint、各自 pin 不同的 nightly，預設清單也和上述政策衝突。

## select-discards-result（僅診斷，低優先度）

- 等 ws.io-server、rs-clip-bridge 改用 kikiutils 的 `TaskManager::shutdown_on_signal` 後，若仍出現同類寫法再實作：目前的案例都來自 `wait_for_shutdown_signal`。

- `tokio::select!` 的 `_ = <future> =>` 分支，future 的 Output 是 `Result` 時診斷：`Err` 也會進這個分支並被當成成功（例如 `_ = wait_for_shutdown_signal()`，signal handler 註冊失敗時直接走關機流程）。分支綁定到 `_` 時 `unused_must_use` 不會報。ws.io-server 與 rs-clip-bridge 的 client／server 都踩過。
- 不提供修正：`Err` 要傳遞、記錄或忽略，需要人判斷。
- 實作：用 CST 找出 `select!` 中 `_ =` 分支的 future 原文範圍；巨集參數保留原始 span，可對應 HIR 運算式的型別，再取 `IntoFuture::Output` 判斷是否為 `Result`。`Option`（例如 `recv()` 在 channel 關閉時回傳 `None`）不納入。
