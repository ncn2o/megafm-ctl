# P1 report — 單向 MVP 結案（2026-09-10）

SPEC §2.2 的 P1 退出條件全部在實機（MEGAfm MKII、韌體 5.0、Bitwig 6.1 macOS）上收掉。證據在 BACKLOG 各條與 `fixtures/`。

## 退出條件

| 條件 | 結果 | 證據 |
|---|---|---|
| A01 單音與和弦通過 | 過（P0 場） | P0-REPORT |
| A02 參數端點與中間值 | **過**：74/74 參數、211 個值全部 `exact`，0 個 quantised | `fixtures/a02-2026-09-10.txt`，`examples/a02_verify.rs` |
| A03 automation／modulator | 過：LFO 掛 OP1 MUL，音高跟著走、note 不延遲 | 2026-09-09 實機 |
| A04 多參數調變 + 演奏 | 過：LFO 到 15 Hz 無延遲；117 分鐘 169,177 筆穩定 24–25 tx/s，queue 0–1 | log |
| A08 儲存、關閉、重開 | 過：參數與視窗還原；載入後 `tx_total = 0` 持續 20 秒；面板送 50 個 NRPN 進來 `tx` 仍 0；按 Apply 才同步 | log |
| Apply 送出端 | 過：74 筆 = `PATCH_LEN`，1.05 秒送完，峰值 66 tx/s，無 drop | log |
| GUI 目測 | 過：三區都在，調變時版面不動（jitter v3 + 離線版面測試） | Bitwig 目測 |

**P1 尾巴（不阻斷結案）**：MIDI In 診斷「MIDI Thru 開著」那半句未實測；4.1 profile 切換不 crash 未點過。

## P1 期間確立的硬體事實（詳見 SPEC §14.1）

1. **韌體 5.0 的防回音過濾會吃掉我們的 NRPN**：本機丟掉任何「跟它上一次自己送出的 CC 相同」的 CC；面板 NRPN 最後一筆永遠是 `CC 38 = 值的低 7 位`，所以那個低 7 位的值從此送不進去，直到面板再動。plugin 從診斷 MIDI In 追蹤該值，撞到時走舊 CC（有 CC 的 46 個參數），沒有 CC 的在 UI 明示「未送達」。根治是韌體一行。
2. **5.0 接受舊 CC 路徑**，且 CC 路徑沒有那道過濾——決策 8 的 4.1 profile 因此成了 5.0 上的第二條通道。
3. **SysEx `5C` dump 格式完全解開**（`ym2612_core::dump`）：5-byte header、可變長 arp 前綴、221 組 (NRPN, 值)；74 個 patch 參數一個不缺；`NRPN 10`（值需非零、且不能是中毒值）可主動要 dump。這讓 A02 從耳測變成自動比對，也是 P2「拉」的基礎。
4. NRPN 208/209 不寫 EEPROM（決策 7 改 200–207）；208 每收一次 `resetVoices()`，故 `voice_mode` 不可自動化。
5. `volume` 只有 128 階、`glide` 只有 16 階（決策 15）。
6. **Apply 之後「音色爆掉」的成因**：74 個值裡 32 個是使用者沒選過的 registry 預設值，再加上被過濾器吃掉的值——盲送整份 patch 本來就會毀掉音色。修法是 P2 的讀取，不是調預設值。
7. **Bitwig HW Instrument 會改寫 channel**：plugin 顯示 ch 13、硬體在 ch 7 一切正常。plugin 的 channel 參數不會到達硬體，只影響 MIDI In 解碼與決策 9——P2 要重定它的意義。

## 工作方式上的教訓

- macOS 安裝**先關 Bitwig、`rm -rf` 再 `cp -R`**；原地覆蓋 mmap 中的 bundle 會讓 plugin host 崩在 dyld、plugin 被踢出索引。曾誤判為 editor 缺陷。
- 從 Dock 開 Bitwig 拿不到環境變數，log 靜默不寫——改用開關檔 `~/.cache/megafm-ctl/enable-log`。
- **讀碼推出的觸發條件，寫進工具前先用實機打一次**（NRPN 10 = 0 沒回應，追了一晚接線）。
- **對硬體的「還原」沒有 dump 驗證就不算還原**；送值後要等 150 ms 再要 dump，否則 dump 落後一步。
- 診斷靠 log 判定，不靠目測：`tx_total`、每秒一行、Apply 時整份值。

## 工具

- `examples/a02_verify.rs`：送 min/mid/max → dump 比對，NO-OP 判定，還原並驗證，`--restore <syx>` 回放。
- `examples/midi_probe.rs`：找路（port × channel × 值）、`--poke`、`--read`、`--listen`。
- `examples/megafm_sim.rs`：硬體替身，回應 NRPN 10 真 dump，可模擬拒收（`MEGAFM_SIM_REFUSE_LSB`）。

## P2 從這裡開始

手動 **Read from hardware / Load into plugin** 已進 code（2026-09-10，待 Mac 驗）：dump 在 midir 執行緒解析進 `Shared`，GUI 顯示與 plugin 差幾個、一鍵載入。剩下：宿主通知（(b)-lite fork）、MIDI In 下拉與重連、衝突、多 instance——見 BACKLOG「P2」。
