# 提案：電腦端 preset 庫、preset 名稱、plugin 自己的 undo（2026-11-08，未裁定）

起因：Follow 每收到一步硬體旋鈕就對 Bitwig 發一次參數 gesture，Bitwig 每次記一筆 undo，
使用者自己的編輯被洗掉（fmscope 同問題已在其決策 12 修掉）。使用者想連 preset 一起想：
電腦上維護 preset 資料、至少能給 preset 取名、undo 只在 plugin 內、不關 Bitwig 的事。

## 1. 韌體事實（讀 v5.0 原始碼，tag `v5.0` = `bc034f3`；**尚未上機驗**）

| # | 事實 | 出處 |
|---|---|---|
| F1 | 600 個槽：6 bank × 100。選槽：`NRPN 20` = 0–599（`bank = v/100, preset = v%100`），或 CC 0（bank）+ Program Change | `nrpn.cpp` `NRPN_CHANGE_PROGRAM`、`midi.cpp` `handleProgramChange` |
| F2 | 每次載入 preset 都會吐 `5C` dump，**dump 裡沒有槽號**；面板切 preset 也**不送** Program Change | `preset.cpp` `loadPreset()` → `dumpPresetAsSysEx()` |
| F3 | 機器**收** SysEx 命令 `91`（`0x5B`）＝整包音色，格式跟 `5C` dump 一樣（arp 長度 + 音符 + N × NRPN 編號/值），逐筆交給 `handleNRPN()` | `sysex.cpp` `handleIncomingSysEx()` |
| F4 | `91` 走 `handleNRPN()`，**不經過 CC 回音過濾**（`lastSentCC` 的比對只在 CC 路徑）→ 用 `91` 送整包，理論上不會再有「被拒的值」 | `midi.cpp:921` vs `sysex.cpp` |
| F5 | 只寫 RAM。**存進槽只能按面板**（`savePreset()` 只被按鈕與 target-preset 計時呼叫），MIDI 沒有任何存檔命令 | `buttons.cpp:904`、`loop.cpp:328` |
| F6 | dump 含裝置設定 200–207（`EEPROM.update`，決策 7）與 208（`resetVoices()`）→ 我們送 `91` 時必須剔掉這些 | 決策 7 |
| F7 | 一包約 900 bytes，31250 baud 約 0.3 秒：夠用來叫音色，不能拿來做連續 automation | — |

## 2. 提案

### A. 電腦端 preset 庫

- 全域一份，不綁專案：Linux `~/.local/share/megafm-ctl/library/`，Mac `~/Library/Application Support/megafm-ctl/library/`。
  一個 preset 一個 `.syx`（就是收到的 `5C` dump，原封不動，其他 SysEx 工具也讀得懂）＋ 一個 `index.json`（名稱、標籤、備註、來源槽號、指紋）。
  兩台機器要共用就把這個資料夾放進 git 或雲端資料夾。
- **叫出**：從清單選 → 剔掉 F6 那些 → 改命令位元組成 `91` 送出 → 機器馬上變成那個音色（RAM）。
  要存進機器的槽，照舊按面板 save（F5，做不到自動，也符合 SPEC §2「不自動覆寫硬體 preset 槽位」）。
- **存入**：「Save to library」把目前這包 dump 存成新 preset，問名字。

### B. 給槽取名

- 因為 F2，機器不會告訴我們現在是幾號槽。所以**用內容認，不用號碼認**：音色部分（74 參數 + LFO link + arp）算指紋，
  收到任何 dump 就查庫；查到了，headline 顯示名稱，例如 `Glass Bell (B2-37)`；調過之後顯示 `Glass Bell (edited)`。
- **整機備份**：「Back up all 600」用 `NRPN 20` 依序叫 0–599、收 dump、存進庫（名稱先用 `B0-00`，之後慢慢改）。
  估計 3–5 分鐘。結束時用 `91` 把備份前的音色送回去（不知道原槽號，但有它的內容）。
  有了這份，機器的槽號就都有名字了；你在面板上轉到某一槽，plugin 就能認出來。

### C. plugin 自己的 undo

- plugin 內部維護一份音色快照歷史（每份 < 1 KB），一個「動作」記一筆：
  一次轉旋鈕（停手 0.5 秒才算結束）、一次叫 preset、一次 Take from MEGAfm。
- 介面放 Undo / Redo 按鈕（Linux 上 plugin 視窗的鍵盤快捷鍵常被 Bitwig 先吃掉，不靠 Ctrl+Z）。
  Undo 就是把那份快照用 `91` 送回機器。歷史不存進專案。

### D. 關鍵：讓 Bitwig 不在迴路裡

C 要成立，硬體旋鈕和叫 preset **都不能再對 Bitwig 發 gesture**，否則 Bitwig 照樣記 undo。做法：

- 音色改由 plugin 自己的 state 持有（`#[persist]`，跟專案一起存），host 參數只是它的鏡像：
  plugin 改了音色，就更新參數值並通知 Bitwig「值變了，重讀」（CLAP `rescan(VALUES)`，fork 裡 nih-plug 已有這條 `Task::RescanParamValues`，
  `GuiContext::set_state` 就是走這條）——**不是** gesture。
- Bitwig 裡的 automation／modulation 照舊作用在 host 參數上，不受影響。

代價（要你決定能不能接受）：

1. **不能再把硬體旋鈕錄成 Bitwig automation**（A06）。若你會用到，就做成一個開關「Record knobs to Bitwig」，打開時才走 gesture（也才會記 Bitwig undo）。
2. Bitwig 的 Ctrl+Z 從此不管 plugin 裡的音色變化，兩邊各自 undo。
3. ~~待驗：Bitwig 收到 rescan 會不會**也**記 undo~~ → **2026-11-10 實測：會**（見 §3 結果）。D 的「rescan 取代 gesture」不成立。

### E. Lock tuning（2026-11-08 使用者要求記入）

- 事實：Fine Tune（NRPN 220，0–255）**存在每個 preset 裡**（`preset.cpp` `store(fine)` / `fine = getByte()`），
  不是整機設定；音高 = 原頻率 × `(1 + fine/255)`，128 是名義中心，每格約 4.5¢。換 preset 音高可能整體跳幾十 cents。
- 提案：專案層級的「Lock tuning」開關 + 校準值。開著時，不管機器載入哪個 preset（收到 dump），Controller 都把 Fine Tune 送回校準值；
  Follow 收到的 Fine Tune 不寫進 Base（避免被 preset 的值帶走）。不需要等 A–D，可以單獨先做。
- 校準法：一個 op 正弦、MUL 1、Detune ±0，用 fmscope 看 cents 調到 0。待量：128 實際偏多少（記進 BACKLOG）。
- 介面：registry 的 group `Global` 讓 Fine Tune 看起來像整機設定，順手改標示（例如 Patch-wide）。

### F. Scene（2026-11-08 已實作，決策 25）

同一個 preset 內、用一條 automation 一次切很多值。不靠切 preset、不寫 host 參數，所以不洗 Bitwig undo、不需要等實驗。詳見 ARCHITECTURE 決策 25。

## 3. 先做三個小實驗（約 30 分鐘，要你在場）——三個都做完了（2026-11-11）

1. **`91` 叫音色**：把收到的 dump 改成 `91` 送回去，機器是否變成那個音色；故意包含一個「會被拒」的值，看是否照樣生效（F3/F4）。
2. **rescan 記不記 undo**：做一個測試版，按鈕觸發「改參數值 + rescan」，看 Bitwig 的 undo 歷史多不多一筆（D-3）。
3. **dirty 旗標**：同一個測試版，改完直接關 Bitwig，看會不會問要不要存檔（D-3）。

**結果（2026-11-10，Linux Bitwig，測試 branch `exp/rescan` `e12a99e`：按鈕走 `GuiContext::set_state` → `rescan(VALUES)`，無 gesture）**

- 實驗 2：**每按一次 Bitwig undo 歷史就多一筆**，跟手拉滑桿一樣。→ rescan 不能用來躲 Bitwig undo。
- 實驗 3：改完直接關 Bitwig，**有問要不要存檔**（fork 沒有呼叫 `mark_dirty`，推測是 Bitwig 把 rescan 當成參數變更記帳）。
- 結論：走下一段的備案——D 改成「只合併 gesture」，C（plugin 自己的 undo）不做。
  連帶：Scene 不能用 rescan 讓滑桿跟著跳（clip automation 每切一次 scene 就會記一筆 undo），改在滑桿旁標示機器實際的值。
- 實驗 1（2026-11-11，Linux，UCX Port 1，Bitwig 關著，腳本用 `amidi` 直接送；每步都用 `5C` dump 驗）：
  - 1a：Octave Offset（NRPN 209）1 → 0 → 1。當時沒有中毒值，平常的 CC 路徑也進得去；`91` 送 0 → dump 是 0，arp 原封不動，再用 `91` 送回 1 → 1。
  - 1b（重現被拒）：使用者轉一顆面板旋鈕，機器最後送出的 CC 是 `38 / 98`。用 CC 路徑送 Fine Tune（NRPN 220）= 98（LSB 正是 98）→ **被拒**，dump 仍是 150；
    同一個值包進 `91` → **dump 變成 98**，arp 不變；再用 `91` 還原 150 → 150。
  - **結論：F3、F4 成立。`91` 會套用 CC 回音過濾擋下的值**，只送一兩筆（不是整包）也行。
    `91` 一定會覆寫 arp 音序，所以要帶入最近一次 dump 的 arp。

順序建議：實驗 1 過 → 先做 A + B（不碰 undo 問題，自己就有用）；實驗 2、3 過 → 再做 C + D。
實驗 2 不過（rescan 也記 undo）→ D 改成「只合併 gesture」：一次轉旋鈕／一次叫 preset 只記一筆 Bitwig undo，C 就不做。

## 4. 要你決定的

- 硬體旋鈕錄 Bitwig automation（A06）你實際會用嗎？決定 D-1 要不要那個開關。
- preset 庫要不要 Mac / Linux 共用（決定放 git repo 還是各自本機）。
