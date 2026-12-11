# P2 report — 雙向結案（2026-09-11）

SPEC §2.2 的 P2 退出條件 A05–A07、A09–A15 全部在實機（MEGAfm MKII、韌體 5.0、Bitwig 6.1 macOS）上走過。
證據在 BACKLOG 各條；決策 14、16–21 在 `ARCHITECTURE.md`。

## 退出條件

| 條件 | 結果 | 機制 |
|---|---|---|
| A05 實機手轉參數 → UI 更新、無回音 | 過（2026-09-10）：滑桿跟、`tx` 不增加 | Follow panel：midir 回報 → 排程器 hold → GUI 寫 Base → release（決策 18） |
| A06 錄製硬體操作 | 過：視窗開著與**關著**都錄到 automation 點（2026-09-11） | 宿主編輯手勢；GUI 關著走 fork 的 `GuiContext`（決策 14，(b)-lite） |
| A07 preset 切換／讀取 | 過：Read 0.3 秒回 dump 74/74；不完整的 dump 被 parser 拒絕、不動狀態 | `ym2612_core::dump`、midir 執行緒重組 SysEx（決策 17） |
| A09 套用／讀回 | 過：Apply 後自動 Read，differ 行顯示不一致；送不出去的值列在「not delivered」 | 決策 16、17 |
| A10 關 GUI／停播／重連 | 過：關 GUI 仍寫回宿主；停播 process() 持續（P0 Q6）；重連見 A13。bypass 未特別測（plugin 無音訊） | |
| A11 多 instance | 過：同 port 第二個 instance 顯示 in use；刪掉第一個後 1 秒接手（deactivate 放鎖） | 每 port 跨程序 lock file（決策 20） |
| A12 只接所選 endpoint | 過：以 midir id 開，名稱備援，不用索引 | 決策 19 |
| A13 拔插、重名、占用 | 過：拔線 2 秒內 waiting、插回 2 秒內 OPEN（macOS 要 pump run loop 才看得到裝置變更） | 背景 poll |
| A14 接收測試不冒充身分 | 過：狀態行分「msgs／NRPN from panel／no NRPN - is MIDI Thru on?」 | |
| A15 免 controller script | 過：全程無 Bitwig script | 設計使然 |

## P2 期間確立的事實（SPEC §14.1 之外）

- 被拒的 NRPN 會讓韌體接收狀態機停在 state 3，**吞掉後面所有 plain CC**，直到下一個 CC 99；所以無 CC 的被拒槽不送、每筆 CC 後援前送 `CC 99 = 127`。
- Bitwig 把刪掉的 device 留給 undo，instance 不會 drop：資源（port、鎖）要在 `deactivate` 放。
- CoreMIDI 的裝置變更通知走建立 client 那條執行緒的 run loop；長命的背景執行緒要先 `CFRunLoopRunInMode` 才看得到新清單。
- LFO 一個週期會穿過 Base 兩次，「此刻 Effective ≠ Base」不能當調變判定；改用 0.7 秒記憶。

## 工具與結構

- `crates/ym2612-core`：registry（74 個參數全 `Verified::Ok`）、nrpn、dump、music；fmscope 以 git 依賴使用（其決策 11）。
- nih-plug fork `ncn2o/nih-plug` `fmscope` 分支：`4884dad`（HiDPI）、`4fad0ba`（`InitContext::gui_context()`）；兩 repo 同 pin。
- 韌體 PR 草稿：`docs/firmware-pr-echo-filter.md`。

## 尾巴（不阻斷結案）

- MIDI In 診斷「MIDI Thru 開著」那半句未實測；4.1 profile 切換不 crash 未點過。
- 選項：中毒值一變就自動重送被拒的槽（SPEC §5.2 精神待對）。
- fmscope 決策 11 的後果：`ym2612-core` 要先公開，fmscope 才能公開。

## P3 從這裡開始

SPEC §2.2 P3 = 穩定化：連續 30 分鐘演奏 + 調變無卡音、生命週期測試、bundle、操作說明、Bitwig device preset。
A04 已有 117 分鐘的旁證（24–25 tx/s，queue 0–1）；剩下的是正式跑一次、寫使用說明、做 device preset。
