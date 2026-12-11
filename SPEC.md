# MEGAfm Controller — 控制整合 SPEC

版本：0.3.7
日期：2026-09-10
狀態：開發提案。技術棧與平台已依 fmscope 的既有決策定案；硬體與宿主行為尚未驗證。
目標使用者：在 Bitwig 中創作並使用 MEGAfm 實機的音樂製作者

## 0. 與 fmscope 的關係（先讀這節）

fmscope 和 Controller 是**兩個獨立的 CLAP plugin**，不是同一個 plugin 的兩個模式。

| | fmscope | Controller |
|---|---|---|
| 在 Bitwig 鏈上的位置 | HW Instrument **之後**（音訊回傳軌） | HW Instrument **之前**（Note FX 插槽或前置 device） |
| 吃什麼 | 音訊 + 可有可無的 note | note + 宿主參數／調變事件 + 系統 MIDI IN 回傳 |
| 吐什麼 | 音訊 bit-exact pass-through + 畫面 | MIDI 事件給下游 device + 畫面 |
| process() 的性質 | 只寫 ring buffer | 排程 MIDI 輸出，有優先序和頻寬限制 |

一個 CLAP plugin 無法同時站在 HW Instrument 的兩側，所以這是硬體層級的分離，不是偏好。fmscope 的 process() 刻意只做三件事（fmscope SPEC §4.1），Controller 的即時邏輯不得混進去。

**共用的東西**只有 YM2612 知識層：MUL、DT、algorithm 等參數的定義、範圍、量化與音樂意義。fmscope 現在的 `analysis/music.rs` 就是這一層的一小部分。P0 通過後，這一層抽成獨立 crate（暫名 `ym2612-core`），fmscope repo 改成 workspace，Controller 進來當第二個 plugin。P0 之前不動 fmscope repo。

**兩個 plugin 之間不做即時通訊。** CLAP 沒有 plugin 對 plugin 的標準，Bitwig 又可能把它們放在不同程序。橋是檔案：fmscope v3 的 JSON snapshot 與 Controller 的音色快照放在一起，可以從 carrier MUL 與 algorithm 預測應出現的格點，跟 fmscope 量到的比對。這是離線功能，兩邊都有 JSON 之後再定義。

## 1. 目的與背景

建立 MEGAfm 專用控制 plugin，讓使用者在 Bitwig 內檢視、編輯與自動化硬體音色，使用 Bitwig modulators 控制合成參數，並在操作硬體面板時同步軟體狀態。

使用者的創作痛點是 MEGAfm 複雜音色難以與既有和聲基底融合。此專案解決參數的可見性、可重現性與控制整合；音色內容的分析由 fmscope 負責，本 plugin 不宣稱能判定和弦或解決音色融合。

## 2. 目標範圍

### 2.1 完整第一版目標

- MEGAfm 支援且**已在使用者實機韌體上驗證**的 CC／NRPN 合成參數，映射成具名 plugin 參數。
- Bitwig automation 與 modulators 控制，Base 值不因調變漂移。
- MIDI note、note-off、sustain、pitch bend 等演奏訊息原樣通過，每個事件只輸出一次。
- 透過 HW Instrument 輸出 MIDI，並由其接回音訊。
- 硬體旋鈕／fader 操作可回傳並更新 Controller，可通知宿主，在正確 automation 模式下錄製。
- 音色讀取、套用、專案狀態保存與還原。
- 清楚呈現未連線、已送出、硬體回報及同步不一致等狀態。

### 2.2 里程碑

| 階段 | 交付 | 退出條件 |
|---|---|---|
| **P0 可行性** | 一個參數 + note 通過的 spike，獨立小 repo | §14 的問題全部有實測答案，並記錄環境版本 |
| **P1 單向 MVP** | 已驗證參數 Registry、面板、節流排程、專案保存、手動套用 | A01–A04、A08 通過。硬體手動操作後軟體不同步，**明示**此限制 |
| **P2 雙向** | 系統 MIDI IN 回傳、宿主通知、讀取／套用、衝突與重連 | A05–A07、A09–A15 通過 |
| **P3 穩定化** | 壓力與生命週期測試、bundle、操作說明、Bitwig device preset | 連續 30 分鐘演奏 + 調變無卡音 |

### 2.3 暫不納入

- FM 發聲引擎、晶片模擬、音高／和弦辨識或頻譜預測（後者是 fmscope 的事）。
- 自製音訊驅動、直接接管錄音介面，或取代 HW Instrument。
- VST3、跨 DAW、Windows、商業授權系統、雲端音色庫。
- 每聲部獨立參數調變或完整 MPE 編輯；第一版以 master channel 為基礎。
- 音訊速率的外部 MIDI 調變。
- 自動升級 MEGAfm 韌體或自動覆寫硬體非揮發性 preset 槽位。

## 3. 平台與技術棧（已定案，沿用 fmscope）

| 項目 | 決定 | 理由 |
|---|---|---|
| 語言 | Rust | 與 fmscope 同一套工具鏈、同一份 YM2612 知識層 |
| Plugin 框架 | nih-plug，pin 在 `ncn2o/nih-plug` fork 的同一個 commit | CLAP 參數調變原生支援；`unmodulated_plain_value()` / `plain_value()` 直接對應 §8 的 Base / Effective；MIDI CC 與 SysEx 輸出、無音訊 port 的 Note Effect 佈局都有現成路徑 |
| 格式 | CLAP only | 同 fmscope 決策 5；VST3 會把授權變 GPL 且 Bitwig 用不到 |
| GUI | `nih_plug_egui` | 同 fmscope；注意內建字型沒有 ♭♯ 和 CJK（fmscope BACKLOG） |
| 系統 MIDI IN | `midir` crate（Linux ALSA、macOS CoreMIDI） | P0 要驗證的正是它在 Bitwig plugin 程序裡能不能用 |
| OS | Linux 主要，macOS 次要 | 同 fmscope。**不是** v0.2 建議的 macOS 首發 |
| Bitwig | macOS 6.1 已知；Linux 版本待記錄 | |
| 硬體 | MEGAfm 韌體 **5.0**（2026-09-07 自 4.1 升級，開機 LED 確認）。型號 **MKII**（2026-09-09 使用者確認；晶片為 YM2612/YM3438 家族，暫存器模型相同，未開殼看絲印） | 5.0 = GitHub release `v5.0`（2026-06-14，社群 PR #51，原廠合併，CI 建 release；CHANGELOG 未更新、官網未公告、下載數個位數）。**協定文件以 tag `v5.0` 為準**。使用者是早期採用者：P0 遇到怪行為先懷疑韌體。4.1 沒有 NRPN／SysEx，回退檔 `MEGAfm 4.1.syx` 在原廠 repo；4.1 原始碼對應 commit `90c3b41`（**無 tag**，merge PR #48/#49） |
| MIDI 介面 | Mac：Blokas Midihub（4 DIN in／4 DIN out，USB 上顯示 Port 1–4，DIN 對應由 Midihub 的 routing patch 決定）。Linux：**待記錄** | Midihub 本身有 routing／filter，P0 要確認 USB↔DIN 的對應 |

韌體更新實錄（2026-09-07）：Midihub 路徑失敗（bootloader 全亮但 LED 不閃，資料未到；120 秒監聽 MEGAfm OUT 也無訊息，Midihub 目前 patch 疑似未把該對 DIN 接到 USB，P0 前用 Midihub Editor 確認）。成功路徑：RME Fireface UCX 的 DIN MIDI OUT 直接接 MEGAfm MIDI IN，macOS 上 UCX 的 MIDI 顯示為「USB MIDI Device Port 1/2」（Apple class-compliant 驅動），SysEx Librarian 間隔 301 ms，約 80 秒，完成後重開機 LED 顯示 5.0。199 ms 曾失敗過一次但當時資料也未到，無法歸因於間隔。

JUCE 不再考慮。v0.2 考慮它是因為需要系統 MIDI API，Rust 這邊由 `midir` 承擔。

### 3.1 nih-plug 的已知限制，影響本 spec

- **plugin 只能從 GUI thread 改宿主參數**（透過 `ParamSetter`）。nih-plug 沒有「從 process() 或背景執行緒送 param event 給宿主」的路徑。這直接影響 §8.1「硬體操作更新 Base 並通知宿主」：GUI 關閉時做不到。P0 必須決定：(a) 接受 v1 限制，GUI 關閉時硬體回報只存在 plugin 內部的 Last Reported，GUI 打開才寫回；或 (b) 擴充 fork，在 process() 的輸出事件加 `CLAP_EVENT_PARAM_VALUE`。(b) 是比 HiDPI 修正大得多的 fork 變更。**裁決（2026-09-09）：(b)-lite**——P0-REPORT Q8 讀原始碼後發現 `GuiContext` 本身可跨執行緒、寫參數走 lock-free 佇列與 `request_flush`，fork 只需在 activate 時把 context 交給 plugin（20–40 行）。P2 與回讀路徑一起實作（ARCHITECTURE 決策 14）。**已實作（2026-09-10）**：fork commit `4fad0ba`，GUI 關閉時面板值由 midir 執行緒經該 context 寫回宿主。
- 調變只作用在連續參數（FloatParam / IntParam）。BoolParam / EnumParam 不可調變，離散參數的調變需自行以 IntParam 量化。
- Note 事件要在 process() 裡逐一 `next_event()` 再 `send_event()`，不會自動通過。A01 就是在驗這件事。

## 4. 使用者工作流程

1. 在 Bitwig 載入 MEGAfm device preset，含 Controller 與 HW Instrument。
2. HW Instrument 選擇 MIDI OUT、channel、音訊輸入與延遲設定。
3. Controller 選擇回傳 MIDI IN 接口、接收 channel 與韌體 profile；轉動硬體旋鈕執行接收測試。
4. 使用面板調音，或讓 Bitwig automation／modulators 控制參數。
5. P2 起可「讀取硬體」載入實機狀態，或「套用到硬體」送出軟體狀態。
6. 儲存 Bitwig 專案，保留 plugin 參數與音色快照。
7. 重開專案先還原軟體；依使用者選項手動或自動套用硬體。

## 5. 宿主與 MIDI 路由

### 5.1 預設單向路徑

```
Bitwig note / 參數事件 → Controller → HW Instrument → MIDI OUT → MEGAfm
MEGAfm 音訊 OUT → 錄音介面 IN → HW Instrument → fmscope → 後續效果
```

Controller 的 MIDI 輸出是交給宿主下一個 device 的事件，不自己開實體 MIDI OUT。HW Instrument 是唯一的實體 MIDI／clock 輸出者。兩者串接不得重複發送。

優先測試 Controller 放在 HW Instrument 的 Note FX 插槽（nih-plug `ClapFeature::NoteEffect`、無音訊 port）；若 Bitwig 不接受，測試放在 HW Instrument 前當一般 device。這是 P0 待驗證路徑。

### 5.2 硬體回傳路徑

```
MEGAfm MIDI OUT → 介面 MIDI IN → midir callback thread → SPSC queue → 解碼 → State Store → UI / 宿主通知
```

不要求 Bitwig controller script／extension。Plugin 名稱裡的 Controller 不等於 Bitwig 的 controller script。直接接收繞過的是宿主軌道 MIDI 路由；automation 通知與錄製仍走 plugin 參數介面。

HW Instrument 不會把硬體回傳交給前置 plugin。輸入接口在 Controller 選，輸出接口在 HW Instrument 選。回傳接口不再同時經 Bitwig 軌道轉送至 Controller，避免重複接收。

P0 須確認：plugin 程序允許系統 MIDI 存取；接口可開啟；不播放及 GUI 關閉時仍可接收；midir callback 到 plugin 狀態的執行緒安全。只有此方案不適用時才評估宿主回傳路由或 extension。

直接接收 SysEx 不保證宿主輸出路徑也支援 SysEx。若音色套用需要直連 MIDI OUT，需另行決定訊息所有權、發送排序與 clock 分工，不得與 HW Instrument 重複發送。

### 5.2.1 輸入接口選擇與保存

- MIDI IN 下拉選單列出系統可見接口；提供「停用回傳」與重新整理。
- 第一次由使用者選擇；不預設開啟所有輸入，不把唯一接口直接認作 MEGAfm。
- 保存 midir 提供的 port 識別資訊與顯示名稱。優先依識別資訊重連；名稱只作提示，不依列表索引配對。
- 識別資訊的穩定性（ALSA client:port 會變、CoreMIDI unique ID 較穩）需實測。無法唯一配對時請使用者重新指定，不靜默切換。
- 預設依設定的 master channel 解碼 channel 訊息；可提供診斷用 All Channels。SysEx 依實際格式辨識。

### 5.2.2 自動重連與接收測試

- 目標行為：第一次手動選，之後找回原接口。拔除時停止讀取、清理半完成的 NRPN／SysEx、保留音色並標示中斷。
- 偵測到原 endpoint 回來可嘗試重開；成功開啟不等於音色已同步，不自動送整組快照。
- 「測試接收」：顯示訊息計數、類型與最近接收時間；不向接口廣播探測。
- 區分「接口已開啟」「收到 MIDI」「收到符合 MEGAfm 格式的資料」「已取得音色快照」。CC／NRPN 本身不能證明裝置身分。
- 第一版不承諾硬體自動辨識，但韌體 4.1 原始碼有一個原廠 web tool 用的身分協定（`src/midi.cpp` `handleControlChange`）：
  在 channel 16 連送兩次 `CC 19 = 82`，MEGAfm 以 channel 16 的 Note Off 回傳 `note 0 vel 3`（3 = MEGAfm）、
  `note 82 / 83` = 版本主／次號，接著是 20 個全域設定值。**副作用**：同一訊號把裝置切進 tool mode，之後
  channel 16 的 CC 1–20 會被當成全域設定寫入 EEPROM，直到重新上電。P0 要評估這個協定能不能安全地當身分確認用
  （例如只在使用者按「辨識」時送，並提示重新上電），不得在背景自動送。

### 5.2.3 多 instance 與來源隔離

同一實機預設只有一個 active Controller。Bitwig 可能把 plugin 放在不同程序，process-local singleton 不夠；P0 必須選擇跨程序協調方式（例如 lock file）或明確單 instance 限制。

midir callback 只進入回傳解析佇列，不直接加入下游 MIDI 輸出。保留來源標記，避免把回傳當作新的演奏訊息。

### 5.3 不取代 HW Instrument

僅在宿主路徑無法可靠完成協定、替代路徑驗證後仍不足時，另立架構決策。

## 6. 核心模組

| 模組 | Rust 對應 | 責任 |
|---|---|---|
| Parameter Registry | `ym2612-core`（P0 後抽出，與 fmscope 共用） | 固定參數 ID、型別、範圍、顯示、協定、韌體能力 |
| Host Adapter | nih-plug `Params` derive | 宿主參數、automation、modulation、note 事件、專案狀態 |
| State Store | plugin 內部，atomics + GUI 端結構 | Base、Effective、Last Sent、Last Reported 及同步狀態 |
| Protocol Codec | `ym2612-core::midi` | CC／NRPN／SysEx 編碼解碼、有效性檢查；純函式，可離線測試 |
| MIDI Scheduler | process() 內，預配置佇列 | 量化、去重、節流、NRPN 交易排序、演奏訊息優先序 |
| Transport | nih-plug 事件輸出 + `midir` 輸入 | endpoint 管理與重連 |
| Sync Manager | GUI thread / nih-plug BackgroundTask | 讀取／套用、回音辨識、衝突、逾時 |
| UI | `nih_plug_egui` | 四組 operator、全域區、同步狀態、診斷 |

UI 不開 MIDI port、不拼協定。Codec 與 Registry 不依賴 nih-plug 型別，離線 `cargo test` 要能跑（同 fmscope `analysis/` 的原則）。

## 7. 參數規格

每個參數定義至少含：stable ID（如 `op1.mul`）、名稱、群組、型別、預設值、邏輯範圍、步進、顯示轉換、原始傳輸範圍、CC／NRPN 對應、韌體支援、可 automation／modulation 標記、收發方向。

- 固定 ID 不隨 UI 排列或 CC 編號更動；加入 schema version 與 migration。
- UI 邏輯值與原始傳輸值分離。MUL 是 0.5 與 1–15 的 16 個離散值（4-bit 暫存器），algorithm 0–7，feedback 0–7；量化規則以 fmscope §5.1 的格點定義為準。
- NRPN 容器的位元數不代表每個參數有相同解析度。
- 連續參數允許有界調變；離散參數以 IntParam 承載、明確量化，避免邊界抖動。
- MIDI channel、連線設定、讀取命令不作可調變音色參數。
- 「完整」定義為指定實機韌體中已確認可遠端控制的參數。能力表標記：已驗證、文件記載但未驗證、不可用。
- 本文件不附未核實的 CC 表；實作前由**固定 commit** 的原廠文件建立 Registry，逐項核對。

## 8. 狀態與 automation 語意

| 狀態 | 定義 | nih-plug 對應 |
|---|---|---|
| Base | UI／宿主 automation 所設的基礎值 | `param.unmodulated_plain_value()` |
| Effective | Base 加宿主 modulation，經範圍限制與量化 | `param.plain_value()` 再量化 |
| Last Sent | 最近交給輸出的值；不代表硬體已套用 | plugin 內部 |
| Last Reported | 硬體最近回報值及時間／來源；未收到則未知 | plugin 內部 |

不把 Effective 或回音寫回 Base。硬體回傳若只是回音，不產生新的宿主編輯手勢。

### 8.1 硬體操作與宿主控制衝突

- 無 automation／modulation：硬體操作更新 Base 與 UI，以 `ParamSetter` 的 begin／set／end 回報宿主。**僅在 GUI 開啟時可行**（§3.1）；GUI 關閉時只更新 Last Reported。
- automation 播放中：宿主後續事件可能覆蓋硬體操作；依 Bitwig 錄製模式測試，不宣稱 plugin 能改變 Bitwig touch／latch 模式。
- modulation 進行中：維持 Base 穩定，更新硬體觀測值並顯示差異；第一版不從硬體有效值反推 Base。
- 若硬體訊息無法區分手動操作、內部 LFO 與命令回音，記錄實測限制；時間窗／值比對只是啟發式。
- 回傳錄 automation 是獨立驗收項目（A06），不以「UI 有更新」判定完成。

### 8.2 同步動作

- Read from Hardware：解析完成後以一致快照更新，半包資料不污染現有音色。
- Apply to Hardware：套用可還原參數，與寫入硬體 preset 槽位分開。初版不寫入儲存槽。
- 讀取／套用時暫停音色參數批次輸出，完成後恢復宿主有效值，顯示操作狀態。
- 斷線保留軟體狀態；重連不無條件覆蓋硬體。

## 9. MIDI 排程與即時限制（硬性要求）

process() 允許做的事：

1. 讀取 note 事件並原樣 `send_event()`，每個事件恰好一次。
2. 讀取參數的 Effective 值，經量化後與 Last Sent 比較，變了才排進輸出。
3. 依優先序與頻寬預算，從預配置佇列送出 CC／NRPN 事件。
4. 從 midir 的 SPSC queue 取回傳訊息交給解碼（解碼本身可在 process() 做，前提是無配置、有界時間；否則移到 GUI thread）。

禁止：heap allocation、Mutex、logging、檔案或系統 MIDI 呼叫。`assert_process_allocs` feature 必開，同 fmscope。

- 量化後值未變不發送；排隊中的同參數舊值合併。
- NRPN 選擇（CC 99/98）與資料（CC 6/38）作有序交易，不與其他 NRPN 來源交錯。
- note-off／panic 優先於參數更新；完整快照傳輸不得卡音。
- 全域頻寬上限與每參數更新限制由實機測試決定；MIDI DIN 31250 baud 是硬上限。
- 區塊內事件時間戳不等於硬體有 sample-accurate automation。
- 停止播放、bypass、刪除 device、重新載入與關閉 GUI 都要有明確行為。
- clock 僅由 HW Instrument 送出。

## 10. 專案與音色保存

保存 schema version、韌體 profile、Base 值、音色快照、同步偏好與 MIDI IN 識別資訊。不保存 LFO 暫時 Effective 值。

載入專案先還原 plugin。Auto Apply 預設關閉。未知欄位與不同韌體設定不得默默錯套；顯示不相容項目。記住的 MIDI endpoint 需檢查存在性。

快照 JSON 格式與 fmscope v3 的 snapshot 對齊欄位命名（root note、operator MUL 等），供 §0 說的離線比對。

## 11. UI 最低需求

- 四欄 operator：MUL、DT、level、包絡等依能力表呈現。
- 全域區：algorithm、feedback、LFO、voice／fat 等。
- 明確區分原始值與有音樂意義的顯示值；未校準數值不假裝為 Hz／秒。MUL 的音程顯示直接用 `ym2612-core` 的 MUL→cents。
- 同步區：MIDI IN 選單、接收 channel、重新整理、測試接收、讀取、套用、連線／未知／不同步／逾時狀態。
- 調變指示與 Base 可同時辨識。
- 基本 MIDI 診斷：方向、channel、CC／NRPN、發送速率、解析錯誤。
- 字形：只用 egui 內建字型有的字元（ASCII、⏴⏵、⚠），同 fmscope 的處理。

## 12. 估算

一名熟悉 Rust、nih-plug 與 MIDI 的開發者，可取得實機，單一 OS／Bitwig 版本：

| 階段 | 人日 |
|---|---|
| P0 可行性 | 2–4 |
| P1 單向 MVP | 4–8 |
| P2 雙向與音色同步 | 6–12 |
| P3 穩定化 | 3–6 |

累計：單向 MVP 約 6–12 人日；完整約 15–30 人日。P1 比 v0.2 略低是因為 nih-plug 把參數與宿主介面吃掉了；P2 不變，因為硬體驗證與 midir 在宿主程序內的行為跟語言無關。若 P0 發現 §3.1 需要走 (b) 擴充 fork，P2 加 2–4 人日。

## 13. 驗收標準

| ID | 情境 | 通過條件 |
|---|---|---|
| A01 | 單音及和弦通過 Controller | 每個 note 只輸出一次，正常 note-off |
| A02 | 已支援參數端點與中間值 | 實機變化與 Registry 範圍／步進相符 |
| A03 | Bitwig automation／modulators | 有效值正確輸出，Base 不漂移 |
| A04 | 多參數調變 + 演奏 | 選定更新預算下無卡音、NRPN 不串錯；記錄延遲與最大可用速率 |
| A05 | 實機手轉參數 | 支援回傳的參數更新 UI；無回音循環 |
| A06 | 錄製硬體操作 | 指定 Bitwig automation 模式錄到對應參數，重播得到對應控制 |
| A07 | 硬體 preset 切換／讀取 | 可取得完整快照；逾時或不完整不破壞既有狀態 |
| A08 | 儲存、關閉、重開專案 | Base 與快照正確還原；未啟用 Auto Apply 不覆寫實機 |
| A09 | 套用／讀回 | 可讀參數量化後一致；無回報能力者標記未確認 |
| A10 | 關 GUI／停止播放／bypass／重連 | 行為符合定義，無卡音；未連線不冒充同步 |
| A11 | 多 instance | 含分程序設定；同一實機不被多份 Controller 競爭；限制明示 |
| A12 | 多接口及列表順序變更 | 只接所選 endpoint |
| A13 | 拔插、重名、接口占用 | 重連原接口或明示失敗；不自動覆寫硬體 |
| A14 | 接收測試 | 一般 MIDI 活動不冒充身分確認 |
| A15 | 免專用 script | 未安裝 controller script 時完成直接回傳、UI 同步與宿主通知 |
| A16 | process() 即時安全 | `assert_process_allocs` 開啟下 A04 全程無 panic；clap-validator 的 process 類全過 |

測試分三層：codec／狀態的離線單元測試、Bitwig 整合測試、實機驗收。實測 MIDI capture 作為 regression fixture。編譯成功或畫面可用不算完成。

## 14. P0 必須回答的問題

1. Linux 上的 Bitwig 版本、Linux 端 MIDI 介面。~~MEGAfm 型號~~ **MKII**（2026-09-09）；韌體與 Mac 端介面已記錄於 §3。
2. ~~原廠 GitHub main 的協定文件是否已存在於該實機韌體？~~ **已結案：已升級到 5.0**（2026-09-07），以 tag `v5.0` 為固定版本。待驗：5.0 的 clock rate 分階 11→13，既有 preset 的 LFO／arp 同步速度需重聽；面板旋鈕現在送 NRPN 不送 CC（PR #51 明寫），Bitwig 端舊的 CC mapping 會失效。
3. 面板操作實際回傳 CC、NRPN 或其他？是否需啟用設定？（5.0 原始碼 `nrpn.cpp`／`sysex.cpp`：SysEx 處理期間會抑制 NRPN 回傳以避免回音；4.1 無 SysEx，無此行為）
4. preset 切換是否主動回傳完整音色？dump 請求的行為與格式？
5. Bitwig 是否接受 nih-plug 的 NoteEffect 佈局放在 HW Instrument 的 Note FX 插槽？CLAP 參數調變事件是否到達？
6. 宿主不播放時是否呼叫 process()？停播時能否調音？
7. `midir` 在 Bitwig plugin 程序中能否開啟接口？識別資訊穩定性？多 client 共用？跨 instance 協調用什麼？
8. §3.1 的 GUI 關閉寫回問題選 (a) 還是 (b)？
9. MUL、DT、algorithm、包絡的原始值與邏輯值量化規則。

### 14.1 實機事實（P1 期間確立，2026-09-09／10，韌體 5.0，MKII）

| 事實 | 影響 | 出處 |
|---|---|---|
| 韌體 `handleControlChange()` 丟掉任何與本機**上一次自己送出的 CC**（編號＋值）相同的 CC（防回音）。面板 NRPN 最後一筆永遠是 `CC 38 = 值的低 7 位`，所以該低 7 位的值從此送不進去，直到面板再動 | plugin 從 MIDI In 追蹤「中毒值」；撞到時走舊 CC（46 個有 CC 的參數）；其餘在 UI 明示未送達。ARCHITECTURE 決策 16 | `midi.cpp` 第 921 行；實機 2026-09-10（中毒 0 時 128 被吃、面板掃到 109 後 0 通、109 被吃、110 通） |
| 5.0 接受 4.1 的 CC 路徑，且 CC 不受上述過濾 | 決策 8 的 CC profile 是 5.0 上的第二條通道 | 實機 `CC 21` 0/50/96 全過 |
| `5C` dump：`F0 00 21 44 5C` + arp 長度 + arp 音符 + 221 × (NRPN, 值) + `F7`；74 個 patch 參數全在；`NRPN 10` 可主動要，值須非零且不能是中毒值 | 讀取路徑的唯一完整來源；A02 自動化 | `sysex.cpp`；`fixtures/dump-5c-2026-09-09.syx` |
| 送值後要等約 150 ms 才要 dump，否則 dump 落後一步 | 工具與讀取路徑的時序 | `a02_verify` 2026-09-10 |
| NRPN 208/209 只寫 RAM；208 每收一次 `resetVoices()` | 決策 7 縮為 200–207；`voice_mode` 不可自動化 | `nrpn.cpp` |
| `volume` 存 `128 - (raw >> 1)`、`glide` 存 `raw >> 4` | 決策 15：128／16 階 | `pots.cpp`、`sysex.cpp` |
| Bitwig HW Instrument 改寫送出事件的 channel | plugin 的 channel 參數不到達硬體；只影響 MIDI In 解碼與決策 9。P2 重定其意義 | 實機：plugin ch 13、硬體 ch 7 正常 |
| macOS 原地覆蓋 mmap 中的 bundle → plugin host 崩在 dyld，plugin 被踢出索引 | 安裝一律先關 Bitwig、`rm -rf` 後 `cp -R` | crash report in `fixtures/` |

## 15. 參考資料

- [nih-plug](https://github.com/robbert-vdh/nih-plug)：plugin 框架；本專案 pin 在 `ncn2o/nih-plug` fork。
- [midir](https://github.com/Boddlnagg/midir)：跨平台系統 MIDI；plugin 程序內行為待驗證。
- [Bitwig HW Instrument](https://www.bitwig.com/userguide/latest/hardware/)：MIDI 輸出、音訊回收、clock、延遲、Note FX 插槽。
- [Bitwig MIDI devices](https://www.bitwig.com/userguide/latest/midi/)。
- [Bitwig CLAP 說明](https://www.bitwig.com/stories/clap-the-new-audio-plug-in-standard-201/)：MIDI 事件與調變能力。
- [MEGAfm 原廠韌體](https://github.com/twistedelectrons/MEGAfm)、[NRPN 文件](https://github.com/twistedelectrons/MEGAfm/blob/main/NRPN.md)、[SysEx 文件](https://github.com/twistedelectrons/MEGAfm/blob/main/SYSEX.md)。
- fmscope repo：`SPEC.md`、`ARCHITECTURE.md`（決策表、thread 邊界、nih-plug 限制）、`BACKLOG.md`。

## 16. 下一步

1. fmscope v2 先做完。
2. 記錄 §14 第 1 題的環境資訊。
3. 開獨立 repo 做 P0 spike：一個 IntParam（建議 `op1.mul`）經 NRPN 送到實機、note 通過、一個 modulator 掛上去、midir 開一個 IN 印出收到的訊息。不建 Registry、不做面板。
4. P0 報告出來後決定 §3.1 的 (a)/(b)、repo 合併方式，再重估 P1–P3。

## 17. 版本紀錄

- v0.3.7：新增 §14.1 實機事實表（防回音過濾、CC 路徑、dump 格式、channel 改寫等）；P1 結案（`P1-REPORT.md`）。
- v0.3.6：§3.1 第一題裁決 (b)-lite；§0 的 `ym2612-core` 已抽出（先住本 repo 的 workspace，跨 repo 合併待定）。
- v0.3.5：§3 與 §14 第 1 題記錄機型 MKII；第 1 題剩 Linux 端 Bitwig 版本與 MIDI 介面。
- v0.3.4：勘誤 §14 第 3 題括號——SysEx 期間抑制回傳是 5.0（`nrpn.cpp`／`sysex.cpp`）的行為，4.1 無 SysEx；§3 補 4.1 原始碼 commit `90c3b41`（無 tag）。
- v0.3.3：韌體升級至 5.0，§14 第 2 題結案；記錄更新路徑與 Midihub 待查事項。
- v0.3.2：查明 4.1 無 NRPN／SysEx，兩者自 v5.0（2026-06-14）起；§3 與 §14 第 2 題改為「是否升級」的裁決。
- v0.3.1：記錄韌體 4.1 與 Mac 端 Midihub；§5.2.2 補韌體內建的身分協定及其 tool mode 副作用；§14 第 1、3 題更新。
- v0.3：技術棧改為 Rust + nih-plug + CLAP，沿用 fmscope 的 fork pin 與平台決策；新增 §0 與 fmscope 的關係與檔案層級的橋；新增 §3.1 nih-plug 限制與 GUI 關閉寫回問題；process() 規則改為硬性允許清單；估算依框架調整；新增 A16 與 §14 第 8 題；JUCE 移除。
- v0.2：系統 MIDI IN 直接回傳改為優先方案；補接口選擇、識別保存、重連、測試接收、來源隔離、A12–A15。
- v0.1：建立範圍、里程碑、協定與狀態架構、估算與驗收。
