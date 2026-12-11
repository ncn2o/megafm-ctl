# P0 report

實測答案累積於此。SPEC §14 的題號對照。標「pre-P0」的是 P0 spike 開始前在 Mac 上用獨立工具（midir，非 plugin 程序）量到的；標「桌面」的是從韌體與 nih-plug 原始碼讀出來、還沒在實機或 Bitwig 驗的；標 ⏳ 的待測。

## 環境（§14 Q1）

| 項目 | 值 | 來源 |
|---|---|---|
| MEGAfm 韌體 | 5.0（2026-09-07 自 4.1 升級） | 開機 LED |
| MEGAfm MIDI channel | **7** | NRPN 輸出全在 ch7；`sendNRPN` 用 `inputChannel` |
| MEGAfm 型號 | 待記錄 | |
| Mac MIDI 介面 | RME Fireface UCX，macOS CoreMIDI 名稱「USB MIDI Device Port 1/2」（vendor 0x2a39 product 0x3fc9） | CoreMIDI USBVendorProduct 對照 |
| Midihub | Blokas，目前 patch 未把 MEGAfm 那對 DIN 接到 USB（雙向皆無訊息） | 120 s 監聽 + SysEx 送不到 |
| Linux 介面 | 待記錄 | |
| Bitwig（Linux） | **6.1**（revision 162652，build 2026-08-25），音訊 ALSA `sof-hda-dsp` 48 kHz / 1024，MIDI 走 ALSA seq | `~/.BitwigStudio/last-run-info.txt` |
| Bitwig（macOS） | 6.1 | SPEC §3 |
| Linux 開發機 | Linux 7.0.0-30-generic x86-64，rustc 1.98.1 | |
| nih-plug | fork `ncn2o/nih-plug` @ `4884dad`（base upstream `de421011f41a`），同 fmscope | `Cargo.toml` `[patch]` |
| midir / rtrb | 0.11.0 / 0.4.0（pre-P0 工具用的是 midir 0.10） | |
| clap-validator | 0.4.1 | |
| 原廠韌體固定 commit | 5.0 = `bc034f3`（tag `v5.0`）；4.1 = `90c3b41`（**無 tag**，merge PR #48/#49，`kVersion 4.1`） | GitHub |

## Spike 內容與離線驗證

程式碼可拋棄（SPEC §16），見 `src/`：

| 檔案 | 內容 |
|---|---|
| `src/lib.rs` | plugin 本體。四個 IntParam：`OP1 MUL raw`（0–255）、`MIDI Channel`（預設 **7**）、`Protocol`（預設 0 = NRPN 2001；1 = CC 27 legacy）、`MIDI In Port`（midir port 索引，0 = 關）。`process()` 只做 §9 允許的四件事；無音訊 port；`NoteEffect` feature；回 `KeepAlive`。 |
| `src/nrpn.rs` | NRPN 編碼與逐 CC 解碼器，狀態機照抄韌體 `midi.cpp`；MUL 量化常數。6 個單元測試。不碰 nih-plug 型別。 |
| `src/midi_in.rs` | midir 開 port（在 nih-plug 背景執行緒），callback 每則訊息寫 log 並推進 rtrb SPSC queue；`process()` 無配置地 pop 出來解碼。 |
| `src/p0log.rs` | 自己的檔案 logger：`~/.cache/megafm-ctl/p0.log`。**只從非 audio thread 呼叫。** |
| `examples/megafm_sim.rs` | 硬體替身：建虛擬 MIDI port `MEGAfm-sim IN`/`OUT`（ALSA 或 CoreMIDI），印出收到的一切、解 NRPN，stdin 下指令模擬面板動作與 SysEx dump。Linux 沒實機時用。 |
| `tests/nrpn_fixture.rs` | 用 `fixtures/2026-09-07-panel-knobs-nrpn.txt` 當回歸測試：693 組、0 殘缺、全 ch7、只有 8 個預期 NRPN、值 ≤ 255。 |

```
cargo test                       9 tests 全過（NRPN roundtrip / 韌體狀態機邊界 / MidiCC f32↔u8 128 值無損 / 字串解析 / 面板 fixture）
cargo clippy --all-targets       0 warnings
cargo xtask bundle megafm-ctl --release   → target/bundled/MEGAfm Controller.clap
clap-validator 0.4.1             44 tests: 32 passed, 4 failed, 8 skipped
```

clap-validator 的 4 個失敗與 fmscope 完全相同，都是 nih-plug CLAP wrapper 上游問題（`state-invalid-random` SIGABRT、`state-reproducibility-{basic,binary,buffered}` 未發 rescan；參數值本身正確還原）。process、note、param-fuzz、transport 全部類別通過，含 `assert_process_allocs` → A16 的 validator 半邊已達成。

途中修掉兩個自己的 bug，值得記住：
- **輸出事件要按時間排序。** 一開始把 NRPN 的四個 CC 用 timing 0 排在 pass-through 事件之後，validator 12 個 process 類測試全倒。現在先送參數 CC（sample 0），再 pass-through。
- 有 `value_to_string` 就要有 `string_to_value`，否則 `param-conversions` 失敗。

## Q2 協定文件 vs 韌體（已結案，SPEC 0.3.3）

升級到 5.0，協定文件 = tag `v5.0` 的 `NRPN.md`/`SYSEX.md`。4.1 保留作 legacy profile（5.0 仍收 CC 路徑，`val << 1`；回退檔 `MEGAfm 4.1.syx` 在原廠 repo）：

| | detune | MUL | level | attack | decay | sustain lvl | sustain rate | release |
|---|---|---|---|---|---|---|---|---|
| OP1 | 18 | 27 | 19 | 29 | 21 | 25 | 17 | 30 |
| OP2 | 31 | 32 | 40 | 36 | 44 | 42 | 34 | 11 |
| OP3 | 20 | 24 | 16 | 49 | 50 | 51 | 45 | 37 |
| OP4 | 47 | 39 | 38 | 46 | 33 | 41 | 43 | 35 |

全域：volume 7、algorithm 4（dump 送 1–8、接收 `val << 1` 再 >> 5，送收不對稱）、feedback 3、fat 28、LFO1 rate 15 / depth 12、LFO2 rate 10 / depth 9、LFO3 rate 14 / depth 2、arp rate 6 / range 5、vibrato rate 48 / depth 13；fine tune、glide 不送不收。共 46 個（`midi.cpp` `dumpPreset()`，V3.6 與 4.1 逐行相同）。

**NRPN 絕不能送給 4.1 機器**：4.1 把所有 CC 當 pot 動作（`kAllCC = true`），CC 6 = arp rate、CC 38 = OP4 level 會被 data bytes 亂改。這條在 5.0 上也還有意義，見 Q3 末段的「省略 99/98」。

## Q3 面板操作回傳什麼（pre-P0，已答）

- **NRPN**，四則 CC 一組（99, 98, 6, 38），channel = MEGAfm 的接收 channel。
- 60 s 內轉 8 個旋鈕（op1–4 的 MUL 與 level）收到 **693 組交易、0 則亂序或殘缺**。fixture：`fixtures/2026-09-07-panel-knobs-nrpn.txt`。
- 編號與 `NRPN.md`（tag v5.0）一致：op base 2000/3000/4000/5000，+1 Multiplier，+2 Level。
- **值是原始 pot 值 0–255，不是量化後的合成參數。** MUL 旋鈕送出 0–255 連續值（一圈約 70 個不同值），量化成 16 階是韌體內部做的。Registry 必須自帶韌體的量化規則（`ym2612-core`），SPEC §7「原始值與邏輯值分離」有實證。
- **前提：MIDI Thru 必須關閉。** 5.0 的 `sendControlChange` 條件是 `if (!thru)`，Thru 開著時面板完全不輸出，改為原樣轉發輸入。Thru 在 setup mode（長按 voice mode）用 LFO1 chain 鈕切換，LED_LFO1_LINK 亮 = 開，存 EEPROM。Controller 的診斷區要能偵測「收到回音但無 NRPN」並提示這個設定。
- 回音辨識的線索：Thru 開時輸入會原樣回來（NoteOn/Off 實測）；Thru 關時 `sendNRPN` 有 `lastNRPN[]` 去重，收到的值不會被 dump 重送（`nrpn.cpp` 註解）。

用 spike 的解碼器（照抄韌體 `midi.cpp` 狀態機）重跑 fixture 的交叉驗證：

| NRPN | 旋鈕 | 交易 | min | max | 不同值 | 相鄰最大跳幅 |
|---|---|---|---|---|---|---|
| 2001 | OP1 MUL | 77 | 0 | 252 | 67 | 10 |
| 2002 | OP1 LEVEL | 84 | 2 | 255 | 72 | 13 |
| 3001 | OP2 MUL | 92 | 2 | 255 | 80 | 11 |
| 3002 | OP2 LEVEL | 67 | 3 | 253 | 61 | 12 |
| 4001 | OP3 MUL | 75 | 1 | 254 | 69 | 9 |
| 4002 | OP3 LEVEL | 76 | 3 | 255 | 72 | 9 |
| 5001 | OP4 MUL | 93 | 0 | 255 | 83 | 11 |
| 5002 | OP4 LEVEL | 129 | 0 | 255 | 100 | 22 |

693 / 0，一致。四個 MUL 旋鈕每支都掃過全部 16 個 register（`raw >> 4` = 0…15）。**韌體不做去重以外的節流**：旋鈕轉快時相鄰值跳 10–22，這是 pot 取樣率的問題，不是 MIDI 丟包。

桌面補充（韌體原始碼）：
- 韌體內部 LFO 調變**不經過** `movedPot`，不會送出——SPEC §8.1 擔心的「無法區分手動與 LFO」在協定層不存在。
- 5.0 的 `handleNRPN` 收到值後寫進 `lastNRPN[]`，所以 DAW 送出的值不會被回音；但 4.1 的防回音只比對**最後一筆**（`lastSentCC`）。Controller 端仍要做 §8「收到值 == Last Sent 就不當新手勢」。
- **「省略 99/98 只送 6/38」不被接受**（答「待測」那條）：`handleNRPN` 之後 `nrpn_state = 0`，單獨的 CC 6 落到 `movedPot(6)` = **arp rate**，CC 38 = **OP4 level**。每次更新都得送滿四則。頻寬帳：12 bytes / 交易，DIN 31250 baud = 3125 bytes/s → **理論上限約 260 交易/s**，所有參數共用。每參數更新速率的飽和行為已在 macOS 實測，見「A01/A03/A04」節。
- ~~SPEC 0.3.3 §14 Q3 的括號要修~~ SPEC 0.3.4 已勘誤：SysEx 期間抑制回傳是 5.0 的 `nrpn.cpp`/`sysex.cpp` 行為，4.1 沒有 SysEx。

## Q4 preset 切換是否主動回傳？dump 格式？（(b) 已驗；NRPN 10 ⏳）

5.0（`SYSEX.md` + `sysex.cpp`）：在 (a) 收到 NRPN 10、(b) 裝置上載入 preset、(c) random shuffle 時送 `F0 00 21 44 5C [arpLen] [arp…] [220 × 4 bytes NRPN] F7`（約 890 bytes）；載入用 `5B` 同格式；SysEx 處理期間不送 NRPN 回傳。4.1 是 `loadPreset()` → `dumpPreset()` 送 46 個 CC，沒有請求指令。

實機（2026-09-08，UCX，Bitwig plugin 程序內）：裝置上切 preset → `rx … [F0 00 21 44 5C 01 00 00 00 64 00 02 00 65 00 00 …] SysEx 893 bytes MEGAfm cmd 5C`。兩次切換兩包、間隔 1.2 s，SPSC 路徑零丟失。(b) 結案；⏳ (a) 從 Bitwig 送 NRPN 10 請求 dump 未測。走 UCX 沒有 Midihub SysEx filter 的問題。

## Q5 Bitwig 接不接受 NoteEffect 放 Note FX 插槽？調變事件到不到？（已結案 2026-09-08）

桌面：plugin 宣告 `note-effect` + `utility`、**零**音訊 port、note in/out 各一（dialect CLAP + MIDI，偏好 CLAP）；clap-validator 的 note/param-modulation 類測試全過，`param-fuzz-modulation` 證明 `op1_mul.value()` 拿到的是調變後的值。

實機（Bitwig 6.1 macOS）：
- **(a) 成立**：`MEGAfm Controller` 放進 HW Instrument 的 Note FX 插槽，直接載入（sr=48000、max_block=256、Realtime），(b) 備案用不上。
- **(c) 成立**：LFO modulator 掛 `OP1 MUL raw`，送出的 NRPN 值跟著 LFO 起伏、實機音高同步變化——CLAP 調變事件到達 plugin，`value()` 拿到調變後的值（與 clap-validator 的結論在真宿主上重現）。
- **附帶發現：sample-accurate 調變會讓 nih-plug 切子區塊。** 無調變時 process() ≈ 187.5 次/s（48 k / 256）；LFO 一動就變 **~750 次/s**（×4，≈64-sample 子區塊）。「每次 process() 送一組」的送出天花板因此是 750 組/s 而非 187——頻寬後果見 A01/A03/A04 節。

## Q6 停播時有沒有 process()？（已結案 2026-09-08）

桌面：plugin 回 `ProcessStatus::KeepAlive` → `CLAP_PROCESS_CONTINUE`，不會要求 host 讓它睡。是否真的持續呼叫是 Bitwig 的政策。

實機：Bitwig 6.1（macOS）完全尊重 KeepAlive——載入起 process() 以 ~187.5 次/s 連跑兩小時以上，全程幾乎都在停播（`playing=false`）而一次不漏；播放→停止實測 `transport().playing` true→false 翻轉正確、呼叫頻率不變。停播時彈 live note、從 DAW 送 NRPN、收面板回傳全部正常——P1 的「停播調音」沒有障礙。

## Q7 系統 MIDI IN（主體已結案 2026-09-08；拔插 ⏳）

- `midir` 0.10 在 macOS **獨立程序**中開 RME 與 Midihub 的 port、收發都正常。
- 桌面：在 clap-validator 的獨立 host 程序內，`MidiInput::new` + `ports()` 正常（log：`init: pid=… ports=[("14:0", "Midi Through…")]`），背景執行緒的 open 路徑有跑。
- 桌面：**ALSA 的 `id()` 是 `client:port`**，client 號碼是連線順序配的（模擬器這次拿到 128/129），重開程式或先接別的裝置就會變 → 名稱比對不能省，SPEC §5.2.1 的擔心成立。CoreMIDI 的 `id()` 是 unique ID，⏳ 記下拔插前後的值。
- 多 instance / 跨程序協調不在 P0（BACKLOG）。

Bitwig 實測（macOS，已驗）：**plugin 程序內全通**。`MidiInput` 列出全部 11 個 CoreMIDI port；掃 `MIDI In Port` 參數反覆開/關/換 port（Midihub 1–4、UCX 1）皆穩，對 UCX Port 1 持續開啟數十分鐘無異常。面板 fader → `rx … [B6 63 0F] [B6 62 51] [B6 06 ..] [B6 26 ..] => NRPN 2001 = <raw>`，單 instance 累計 2548 則 / 637 組 NRPN、`dropped=0`（SPSC 從未滿），`last_reported` 即時跟上——§9 第 4 件事（SPSC → audio thread 無配置解碼）實證。SysEx 893 bytes 也原樣進來（見 Q4）。CoreMIDI `id` 為 unique ID（UCX Port 1 = 952064717），⏳ 拔插前後穩定性未記。

## Q8 GUI 關閉時寫回宿主：(a) 還是 (b)？（桌面）

**建議 (b)-lite，比 SPEC §3.1 估的小很多。** 讀 nih-plug 原始碼的結論：

- `GuiContext` trait 本身是 `Send + Sync + 'static`。
- `raw_set_parameter_normalized()` 做的事是 `queue_parameter_event()`（lock-free `ArrayQueue`）+ `clap_host_params.request_flush()`（CLAP 規範標 thread-safe；nih-plug 註解也說「requesting a flush is fine even during audio processing」）。
- 事件在下一次 `process()` 或 host 的 `params.flush()` 由 `handle_out_events()` 送出，**跟 GUI 開不開無關**。
- 唯一缺口：plugin 只在 `Editor::spawn()` 拿得到 `Arc<dyn GuiContext>`。

所以 fork 要加的只是「activate 時把 `make_gui_context()` 的結果交給 plugin」——例如 `InitContext` 加一個預設回 `None` 的方法，CLAP wrapper 實作約 20–40 行。midir callback thread 拿著它就能 begin/set/end。注意：debug build 的 `param_gesture_checker` 假設 main thread（只影響 debug assert）；Bitwig 停播時是否處理 `request_flush` 要跟 Q6 一起測。P1 單向 MVP 不需要，P2 再做。

## Q9 量化規則（桌面 + pre-P0 半邊）

pre-P0 已證：線上跑的是 8-bit 原值，量化在韌體端。規則（`FM.h` `fmShifts[]`、`leds.cpp` `showNumber()`）：

| 參數 | 右移 | 有效步數 | 面板顯示 |
|---|---|---|---|
| **MUL** | 4 | 16（reg 0 = ×0.5，1–15 = ×n） | `raw >> 4`；0 顯示特殊記號 |
| Detune | 5 | 8 | |
| Total level | 1（再 127 − x） | 128 | `raw >> 2` |
| Rate scaling | 6 | 4 | |
| Attack / Decay / Sustain rate | 3 | 32 | `raw >> 3` |
| Sustain level / Release | 4 | 16 | `raw >> 4` |
| Algorithm | 5 | 8 | `(raw >> 5) + 1`（顯示 1–8） |
| Feedback | 5 | 8 | `raw >> 5` |

NRPN 容器 14-bit，韌體只取低 8 bit（`handleNRPN`：`byte_val = int_val & 0xFF`）。P1 的 IntParam 應以**步數**為範圍（MUL 0–15），送出時 `<< shift` 成 raw；spike 為了看原值故意用 raw。

實機（2026-09-08，已驗）：**面板不顯示遠端 NRPN**——數字顯示只在物理 fader 動作時亮，DAW 送值只套用、不顯示，所以 16/17/31/32 → 1/1/1/2 的顯示對照無法用面板驗（P1 影響：plugin UI 是硬體之外唯一的視覺真相）。改用耳朵驗邊界：按住音，raw 11→12→…→15 音高不變、**16 跳上八度**（reg 0→1，×0.5→×1）；16–31 平、**32 再跳一個八度**（reg 1→2）。`raw >> 4` 從讀碼升級為實機實證。

## A01／A03／A04 note 通過、調變與頻寬（macOS 實機 2026-09-08）

- **A01 過**：單音與和弦經 Note FX 插槽 → UCX Port 1 → MEGAfm（ch7），正常發聲、每 note 只觸發一次、無卡音。
- **A03 過**：LFO modulator 掛 `OP1 MUL raw`，實機聲音跟著 LFO；plugin 端 `dropped=0` 全程。
- **A04 飽和行為**（因果鏈已定；精確安全速率留給 P1 定節流參數時量）：
  - 送出端天花板 ~750 組/s（sample-accurate 子區塊，見 Q5），DIN 只吞 ~260 組/s → 連續調變（sine 全深度約 0.5 Hz 以上）**必然**累積佇列。
  - 症狀：note 延後（排在 CC 積壓後面），秒級。4 Hz 比 1 Hz 惡化快（超額 ~490 vs ~250 組/s）；**同速率 square 正常**——值變化少，「值沒變不送」的去重把流量壓掉。
  - 佇列在 plugin 下游：amount 歸零後 log 證實零送出，lag 仍持續數秒才排空（CoreMIDI/UCX 緩衝與 MEGAfm serial RX 都是候選，P0 未分離）。
  - **P1 結論從建議升級為硬需求：量化後才送（MUL 流量 ÷16）＋ 每參數更新率上限。**「每次 process() 都送」在調變下是線路容量的近 3 倍。

## 韌體身分協定（§5.2.2）

- 未測。副作用（切進 tool mode）已知，見 SPEC。
- 桌面（4.1 與 5.0 同一段 `midi.cpp` `HandleControlChange()`）：在 **channel 16** 連續收到兩次 `CC 19 = 82`（比對上一筆 CC 的號碼與值，不看它的 channel）→ `sendTool()` 以 **status `0x8F`（Note Off ch16）** 回 `(0, 3)`、`(82, 主版)`、`(83, 次版)`，接著 20 筆 `(設定編號, 值)`；同時 `toolMode = true`，**程式碼裡沒有任何地方設回 false**，只能重新上電。tool mode 下 ch16 的 CC 1–20 寫 EEPROM（含 CC 15 = input channel、16/17 = bend range）。
- 評估：能用，但只能是使用者明確按下的動作，回應在 midir IN 上等 Note Off ch16；P0/P1 不做。附帶規則進 P1：**master channel 不用 16**（ch16 的 CC 19 = 82 也是 OP1 level 的合法 pot 值，連送兩次就誤觸）；Controller 不得在背景送任何 ch16 CC。

## 待測

macOS 場（2026-09-08）已完成：Q5、Q6、Q7 主體、Q9 實機半邊、Q4(b)、A01、A03、A04 飽和行為，以及 §10 第 9 步（移除 device → `deactivate` + `plugin instance dropped` 乾淨印出）。剩：

- 實機：從 Bitwig 送 NRPN 10 → 應回 893-byte dump（Q4 (a)）；UCX 拔插前後 CoreMIDI `id` 穩定性（Q7）。
- Q1：Linux 端 MIDI 介面（型號 MKII 已於 2026-09-09 記入 SPEC 0.3.5）。
- 5.0 行為：clock rate 分階 11→13 對既有 preset 的 LFO/arp 同步速度（重聽）。
- Midihub：用 Editor 把 MEGAfm 那對 DIN 接到 USB 再測一次，或全程走 UCX。
- Linux：Q5/Q6/Q7 在主要平台用 `megafm_sim` 再跑一次。
- A04 精確化：P1 定節流參數時量安全更新率的實數（目前有飽和特性，無安全值）。

## §10 Bitwig 測試步驟

```
git clone https://github.com/ncn2o/megafm-ctl.git && cd megafm-ctl
cargo test && cargo xtask bundle megafm-ctl --release
# macOS
cp -R "target/bundled/MEGAfm Controller.clap" ~/Library/Audio/Plug-Ins/CLAP/
# Linux
ln -sfn "$PWD/target/bundled/MEGAfm Controller.clap" ~/.clap/
tail -f ~/.cache/megafm-ctl/p0.log          # 兩邊路徑相同
```

前置：MEGAfm **MIDI Thru 關**（LED_LFO1_LINK 滅）；Bitwig 重掃 plugin；plugin 參數預設 `MIDI Channel = 7`、`Protocol = NRPN`。

1. 樂器軌加 **HW Instrument**，MIDI Out 選「USB MIDI Device Port 1」（UCX → MEGAfm MIDI IN）。Linux 無實機時選 `MEGAfm-sim IN`（先 `cargo run --example megafm_sim`）。
2. **Q5(a)**：在 HW Instrument 的 Note FX 插槽加 `MEGAfm Controller`。裝不進去 → **Q5(b)**：放在 HW Instrument 前面。記下哪個成功與 Bitwig 的訊息原文。
3. **A01**：彈單音與和弦，MEGAfm 正常發聲、每個 note 只響一次（模擬器則每個 NoteOn/Off 只印一次）。
4. **A02 / Q9**：轉 `OP1 MUL raw` 到 16 / 17 / 31 / 32，面板顯示 1 / 1 / 1 / 2；raw 0 記下顯示。
5. **A03/A04、Q5(c)**：加一個 LFO modulator 到 `OP1 MUL raw`，邊彈邊聽：音高跟著 LFO 變、note 不卡音；log 沒有 `SPSC queue full`。把 LFO 調快找到開始卡音或掉值的速率（A04 的上限）。
6. **Q6**：停播，等 10 秒，看 `hb:` 的 `+Δ`；停播中轉 `OP1 MUL raw`，面板有沒有跟。
7. **Q7**：`MIDI In Port` 從 0 改成 1，看 log `midir: port N = …` 列表，改成「USB MIDI Device Port 1」的 N，確認 `midir: OPEN`。轉面板 MUL fader → log 四筆 `rx … [B6 63 0F] / [B6 62 51] / [B6 06 ..] / [B6 26 ..]`，最後一筆帶 `=> NRPN 2001 = <raw>`，`hb: … last_reported=<raw>` 跟上。拔插 UCX 前後記 `id=`。
8. **Q4**：切一個 preset → log `SysEx … MEGAfm cmd 5C`；從 Bitwig（或模擬器 `nrpn 10 0`）送 NRPN 10 → 同樣的 dump。
9. 移除 device → log `=== plugin instance dropped`。
10. macOS 重 build 後 Bitwig 會 cache 舊 dylib，要移除 device 再加回（fmscope ARCHITECTURE.md「Build (macOS)」）。

把每一步的結果貼回對應章節。

## §11 對 P1–P3 的初步影響

- Registry 以 `NRPN.md`（commit `bc034f3`）為本，4.1 的 46 個 CC 當 legacy profile；韌體 profile 是必要欄位，以開機版本選。
- 每次更新送滿四則 CC，沒有縮寫形式；排程器的頻寬預算以 ~260 交易/s 為天花板。A04 實證：Bitwig 調變下 process() 被切到 ~750 次/s，「每次呼叫都送」= 線路的 3 倍 → **量化後才送 + 每參數更新率上限是硬需求，不是建議**；超載的代價是 note 延遲數秒且送端停止後仍要排隊。
- 遠端 NRPN 韌體只套用不顯示（Q9）：plugin UI 是硬體之外唯一的視覺回饋，設計上不能假設使用者能從面板看到 DAW 改了什麼。
- 5.0 有 NRPN 10 請求 dump 與 SysEx 5B 載入，§8.2 的 Read/Apply 兩條路都有協定支撐；SysEx 走 Bitwig 宿主輸出路徑能不能過（SPEC §5.2 末段）是 P2 的題。
- 診斷區要有「Thru 開著」的偵測：收到 note 回音但沒有 NRPN。
- master channel 範圍 1–15，不開放 16；Controller 不在背景送任何 ch16 CC。
- 韌體已做去重，但回音辨識在 Controller 端仍要做「收到的值 == Last Sent 就不當新手勢」。
- Q8 走 (b)-lite，P2 估算不用加 2–4 人日，約 +1。
- `ym2612-core` 抽出時，Q9 的量化表直接進去；fmscope 的 `analysis/music.rs` MUL→cents 與這裡的 `raw >> 4` 接起來。
