# qualified-apis

狀態：**已實作**。lint：`kiki_qualified_apis`。

## 目的

只讀到使用點的那一段程式碼時，也要看得出指定 API 的來源，例如同步或 async 的 `Mutex`、`io::Error` 或 `anyhow::Error`、`thread::spawn` 或 `tokio::task::spawn`。本規則只禁止讓來源看不出來的寫法（裸名稱、任意 alias、不完整的 namespace），不要求寫成固定的段數，也不要求以 import 引入。這是本 repo 的風格政策，不是 Rust 語意要求。

## 適用範圍

- 檢查下表 API 在型別、運算式、模式與關聯項目路徑中的使用點；`use` 宣告本身（包含公開 re-export）不檢查。
- 遵守[共用分析範圍](../architecture.md#分析範圍)，涵蓋檔案頂層、各層 module、函式、方法、closure、async block 與其他巢狀區塊；依啟用中的 compiler facts 分析，不檢查 cfg 停用的程式碼。
- API 依 rustc 解析出的定義辨識，不依名稱判斷；re-export 或 alias 不改變其身分，其他來源的同名項目不受影響。struct constructor 視同其 struct；enum variant 本身不列管，透過列管的 enum 存取時（例如 `ErrorKind::NotFound`）檢查 enum 那一段。
- 巨集參數中的路徑，只有在原文 tokens 與 rustc 解析的路徑一致時才檢查；巨集定義本體與展開產物不檢查。

## 規則

使用點從路徑開頭到列管項目為止的部分，必須以表列的「最短寫法」結尾。前面可以再接任何前綴，因此完整路徑（例如 `std::io::Error`、`::std::io::Error`）一律符合。修正時改寫成表列的「完整路徑」。

| API／家族 | 最短寫法 | 完整路徑 |
| --- | --- | --- |
| `std::process` 自有的函式與型別 | `process::id()`、`process::Command` | `std::process::…` |
| `std::env` 函式 | `env::var()` | `std::env::…` |
| `std::mem` 函式（prelude 的除外） | `mem::take()` | `std::mem::…` |
| `std::ptr` 函式 | `ptr::null()` | `std::ptr::…` |
| `std::thread` 函式與 `JoinHandle`、`Builder` | `thread::spawn()`、`thread::JoinHandle<T>` | `std::thread::…` |
| `std::io` 函式與 `Error`、`ErrorKind`、`Result` | `io::stdin()`、`io::Error` | `std::io::…` |
| `std::fmt::{Error, Result}` | `fmt::Result` | `std::fmt::…` |
| `std::sync::{Mutex, RwLock}`、`std::time::Instant` | `std::sync::Mutex<T>`、`std::time::Instant` | 同左 |
| `std::sync::mpsc` 函式與型別 | `std::sync::mpsc::channel()` | 同左 |
| `anyhow::{Error, Result}` | `anyhow::Error`、`anyhow::Result<T>` | 同左 |
| `tokio::io`、`tokio::process` 自有的函式與型別 | `tokio::io::BufReader`、`tokio::process::Command` | 同左 |
| `tokio::task` 函式與 `JoinHandle`、`JoinError`、`JoinSet` | `tokio::task::spawn()` | 同左 |
| `tokio::sync::{Mutex, RwLock}`、`tokio::time::Instant` | `tokio::sync::Mutex<T>` | 同左 |
| `tokio::sync` 的 `mpsc`、`oneshot`、`broadcast`、`watch` 函式與型別，含 `error` 子 module | `tokio::sync::oneshot::channel()`、`tokio::sync::mpsc::error::TryRecvError` | 同左 |
| `parking_lot::{Mutex, RwLock}` | `parking_lot::Mutex<T>` | 同左 |
| `tracing_subscriber::fmt()` 入口函式、`tracing_subscriber::fmt` 自有的函式與型別 | `tracing_subscriber::fmt()`、`tracing_subscriber::fmt::layer()` | 同左 |
| `rusqlite::Error` | `rusqlite::Error` | 同左 |
| `anstream::{stdout, stderr}` | `anstream::stdout()` | 同左 |
| `serde_json`、`toml`、`rmp_serde`、`postcard`、`ciborium`、`hex` 的序列化／轉換函式與值型別，以及 `serde_json::{Error, Result}` | `serde_json::from_str()`、`toml::Value` | 同左 |
| `confique::{toml, yaml, json5}::{template, FormatOptions}` | `confique::toml::template::<T>()` | 同左 |
| `rustix::io` 自有的函式與型別、`libc` 自有的函式、型別與常數 | `rustix::io::write()`、`libc::EINVAL` | 同左 |

- 「自有」指定義在該 crate 本身，不含 re-export 進來的項目。
- 依名稱列管的項目只含函式與型別，同名的 module 不列管：`use tracing_subscriber::fmt;` 之後的 `fmt::format::Pretty` 不違規，`fmt::layer()` 仍須寫成 `tracing_subscriber::fmt::layer()`。
- namespace 段必須是表列的名稱；`use std::process as proc;` 之後的 `proc::id()` 違規。
- 標準函式庫的 `Result`（prelude 的 `Result`、`std::result::Result`、`core::result::Result`）一律違規，修正成 `anyhow::Result<T, E>`，保留原本的型別參數。`Ok`／`Err` 的一般使用不受限制。
- 同一個定義可由多個家族到達時（例如 std 與 core 共用的 `fmt::Result`），以 std 路徑為準；本次編譯沒有載入 std 時改用 core 路徑。以 feature 切換 `no_std` 的 crate 在啟用 std 的編譯下會修成 std 路徑；同優先級的家族互相衝突時該定義不列管。
- imports 分區由 `import-module-order` 處理，排版交給 rustfmt。

## 正確範例

```rust
use std::{fmt, io, process};

pub fn spawn(lock: &tokio::sync::Mutex<u8>) -> io::Result<u32> {
    let _ = std::mem::take(&mut 0);
    let _ = tokio::task::spawn(async {});
    Ok(process::id())
}

pub fn render() -> anyhow::Result<(), fmt::Error> {
    Ok(())
}
```

## 錯誤範例

```rust
use std::io::Error;
use std::process as proc;
use tokio::sync::Mutex;

pub fn spawn(lock: &Mutex<u8>) -> Result<u32, Error> {
    Ok(proc::id())
}
```

- `Mutex` 看不出是 std 還是 tokio，改成 `tokio::sync::Mutex`。
- 標準 `Result` 改成 `anyhow::Result`。
- 裸 `Error` 改成 `std::io::Error`。
- `proc::id()` 用了任意 alias，改成 `std::process::id()`。

## 政策例外

- prelude 的 `drop()`、`size_of()`、`size_of_val()`、`align_of()`、`align_of_val()` 不列管。

## 實作限制

- glob import 與巨集產生的項目不納入遮蔽判斷；這類遮蔽會讓修正後無法編譯，由 rustc 回報。
- 巨集參數依巨集名稱判斷是否會以運算式或模式解析，不確認巨集的實際來源。

## Auto-fix

沿用[共用自動修正機制](../architecture.md#自動修正)與[安全邊界](../architecture.md#安全邊界)：

- 其他 crate 開頭的完整路徑一律提供修正：未宣告、只經由 re-export 使用或已改名的依賴，修正後須自行在 `Cargo.toml` 直接宣告為原名，例如沒有 anyhow 依賴時改成 `anyhow::Result` 後須加入 anyhow。
- 每個違規使用點各自修正：把從路徑開頭到列管項目的範圍替換成完整路徑，保留後面的泛型參數與關聯路徑。不新增、不修改、不刪除 `use`；改寫後留下的未使用 import 交給 rustc。
- 下列情況只診斷、不修正：
  - 完整路徑開頭是 `std`，但目前 crate 沒有直接依賴 std（例如 `no_std` 且未宣告 `extern crate std;`）。
  - 使用點所在的 block 或 module 有同名的型別項目、型別命名空間的 import 或 `extern crate` 遮蔽該 crate；只匯入巨集或值的 import（例如 `use anyhow::anyhow;`）不算，cfg 停用而無法確認命名空間的 import 視為遮蔽。
  - 使用點的第一段名稱來自帶 `#[cfg]`／`cfg_attr` 的 `use`（包含這類 `use` 的 glob）；其他設定下同一名稱可能對應另一個 API，寫成完整路徑會固定成目前的選擇。
  - 經由本地 module 取得 API：使用點路徑在列管項目前有一段是本地 module（例如 `facade::Mutex`、`super::Mutex`、`crate::facade::Mutex`），或第一段名稱的 `use` 路徑經過本地 module（例如 `use facade::Mutex;`、`use facade::{Mutex, RwLock};`、`use super::Mutex;`；`a::{self}` 不算經過）。本地 module 可能依 cfg 轉出不同 API；glob import（例如 `use super::*;`）不納入這項判斷。
  - 路徑中間夾有註解。
  - 位於 attribute 輸入、`macro_rules!` 定義，或受未知 attribute macro／未知 derive 保護的 item 內；已知 derive 與其 helpers 不構成屏障，但 `cfg_attr` 停用而未展開的 derive 無法確認來源，仍構成屏障。
  - 位於名稱不在已知運算式巨集清單（`format!`、`println!`、`assert!`、`matches!`、`vec!`、`write!`、`anyhow!`、`bail!`、`tracing` 的 log 巨集、`json!`、`select!` 等）中的巨集參數內。

## 驗證與安全性依據

- 標準庫 [prelude](https://doc.rust-lang.org/std/prelude/v1/index.html)：用於核對不列管的 prelude 函式與標準 `Result` 的來源。
- Rust Reference 的 [paths](https://doc.rust-lang.org/reference/paths.html) 與 [names](https://doc.rust-lang.org/reference/names/name-resolution.html)：同一作用域的項目與 import 優先於 extern prelude，因此修正前需檢查遮蔽。
