# 規則索引

本專案是主要供作者個人 repositories 使用的特製 linter；規則與擴充取捨遵循[專案定位](../../AGENTS.md#專案定位)。

以下區分已實作規則與設計草案；草案尚未註冊 lint，不會產生診斷或自動修正。已實作規則以 [`Rule`](../../src/rules/mod.rs) 的註冊為準。

| 規則 | lint 名稱 | 狀態 | Auto-fix |
| --- | --- | --- | --- |
| [qualified-apis](qualified-apis.md) | `kiki_qualified_apis` | 已實作 | 改寫成完整路徑（缺少的依賴由使用者補上）；被遮蔽、受屏障保護、含註解、cfg import 或位於非運算式巨集內時僅診斷 |
| [import-module-order](import-module-order.md) | `kiki_import_module_order` | 已實作 | 可安全重排的連續區段；其餘違規僅診斷 |
| [statement-padding](statement-padding.md) | `kiki_statement_padding` | 已實作 | 補上缺少的空行；同一行相鄰元素僅診斷 |
| [prefer-imported-paths](prefer-imported-paths.md) | —（未註冊） | 草案，尚未實作 | 尚未提供 |
| [prefer-pathkit](prefer-pathkit.md) | —（未註冊） | 草案，尚未實作 | 尚未提供 |

共用的[分析範圍](../architecture.md#分析範圍)、[診斷層級](../architecture.md#診斷層級)、[安全邊界](../architecture.md#安全邊界)與[自動修正機制](../architecture.md#自動修正)集中在架構文件，各規則只補充自身政策與限制。

[template.md](template.md) 是撰寫規則文件的模板，不是已註冊或規劃中的規則。
