# megafm-ctl backlog

工程待辦的真相在這裡。

## MUL 矩陣 + Linux 視窗大小（2026-12-09）

- [x] **MUL 矩陣**（使用者：四個 OP 的 MUL 互相影響，想記位置；XY 只有兩維，改用矩陣）：operator 欄下方一塊 4×16 格，每列一個 OP、每欄一個 MUL（0.5、1–15），
      每列亮一格。點或沿著列拖就改值，走跟 slider 同一條 `ParamSetter` 路；按下時選定的列到放開前不變。面板旋鈕的位置畫成灰框（跟 slider 的影子同一個來源）。
      沒有新增參數，原本的 MUL slider 還在。
- [ ] 實看（Linux Bitwig 即可，不需要硬體）：格子大小與顏色、點／拖的手感、滑鼠停留的提示（`OP2 MUL x3 +19st +2c`）、矩陣與 slider 互相跟著動。
      有硬體時：轉面板 MUL 旋鈕，灰框跟著走。目前只有 headless 測試驗過。
- [x] **升 Ubuntu 26.04 後視窗只有該有的三分之二大**：GNOME 開了 `xwayland-native-scaling`（`Xft.dpi` 288 = 3 倍），Bitwig 6.1 自己用 3 倍畫，卻跟外掛說 2 倍。
      修在 fork `4566767`（Linux 上有 `Xft.dpi` 就以它為準；第一版 `d008631` 只在主機沒給倍率時才讀，沒有作用；存下來的視窗尺寸超過最大螢幕九成會在打開時縮回來）。兩 repo pin 同升；細節在 fmscope ARCHITECTURE「Dependency fork」。
- [x] Linux Bitwig 實看（要重開 Bitwig）：視窗與文字大小跟 Bitwig 相稱、內容沒被切掉、拖右下角縮放正常。
      之前為了看得清楚手動拉大的視窗（邏輯尺寸約 1857×1407）預期會縮成約 1843×1152 再乘 3 倍。Mac 不受影響，`git pull` 後重 build。

## 版面照硬體排（2026-12-10，使用者要求）

- [x] OP 參數改成垂直推桿（`vfader`），OP1、OP2 在上，OP3、OP4 在下，MUL 矩陣夾在中間；矩陣右邊有空位時畫出目前 algorithm 的接法（`algo_diagram`，放不下就畫在矩陣下面）。
      推桿順序沿用原本的：Detune、MUL、Level、Attack、Decay、Sustain、S.Rate、Release；Rate Scl 與 Env Mode 沒有推桿，留在每塊下面當水平列。
      推桿：拖或點設值、shift 拖微調、雙擊回預設；調變點、scene 黃線、影子、LFO 連結標記都照舊。點推桿下面的數值可以直接打字（Enter 套用、Esc 取消；使用者 2026-12-10 要求保留）。
- [x] 版面再平衡（使用者 2026-12-10：左右留白多一點、OP 排緊、Rate Scl／Env Mode 尷尬、algorithm 圖放大、整體重新考慮）：
      內容左右各留 24 px、最寬 1180 px（視窗再寬只加留白）；內容寬 ≥ 1000 時 Global＋algorithm 大圖站在 OP 區左邊（跟硬體一樣），否則排在 OP 區下面；
      每個 OP 十支推桿（八支面板推桿 + 隔一小段的 rate sc、env），間距上限 40 px，「sent MUL」併到標題那一行；
      LFO 1–3、Vibrato、Arp 排成一列；Connection 自己一列。
- [x] 版面現在可以不開 Bitwig 就畫出來看：`MEGAFM_DUMP=out.txt [MEGAFM_DUMP_W=760] [MEGAFM_DUMP_ALGOS=1] cargo test dump_layout -- --ignored`
      把一個 frame 的圖形寫成文字檔，再用 `tools/render_layout.py` 畫成 PNG（字型是近似的）。寬 1240、窄 760、八張 algorithm 圖都這樣看過，圖與面板照片一致。
- [x] 四個 OP 各一色（使用者 2026-12-11）：推桿填色、MUL 矩陣的列、algorithm 圖的方塊共用 `palette::OP`（藍、紅、綠、紫）；圖裡實心 = 發聲、空心框 = 調變。
- [x] LFO link 顯眼化（使用者 2026-12-11）：每支 OP 推桿下面三個小方格（LFO1/2/3 的顏色，點一下連結或解除）；其餘 13 個目標排成一列常駐的「LFO links」，
      不再收在最底下的摺疊區。LFO 1–3 的標題用同一組顏色。
- [x] 「vs MIDI note」改用八度＋半音（使用者 2026-12-11：cents 看不懂、要顯眼）：`same note`、`-3 oct`、`+7 st`、`+1 oct +1 st`，
      剩餘不到 5 cents 不寫，5 以上才附 `+12c`；字改亮、放大，剛好落在八度上的那列顯示綠色。
- [x] 和弦按鈕（使用者 2026-12-11）：MUL matrix 標題那一行十顆（maj、maj7、7、add9、sus2、5、min、min-、sus4、dim），一鍵把四個 OP 的 MUL 設成和弦音、
      Fine Tune 設成讓根音落在彈的音上（表在 `ym2612-core` `registry::CHORDS`，測試核對音程與根音）。同時切到 Algorithm 8（使用者 2026-12-11 要求；原本不改、只提示）。
      每按一次最多 6 筆 Bitwig undo（四個 MUL + Fine Tune + Algorithm）。Fine 66、13 是算出來的，只有 147 實測過。
- [ ] **包絡圖改成真實時間**（2026-12-12，取代下一條的示意畫法）：使用者指出示意圖的 key off 位置是任意的，sr 中段實際上早就沒聲音，圖卻畫成還有 release。現在 `Env::held_db`／`released_db` 照 YM2612 EG 算（EG 時脈取 18 kHz、rate = 2R、不含 key scaling；attack 暫存器 0（ar 31）＝永遠不開：使用者實機按住 20 秒以上無聲，圖照畫成靜音；先前「推到頂慢慢出來」應是接近頂、不是 31）。兩格：held（對數時間 3 ms–30 s）與 released（只畫 rr）。底 −60 dB。
      **未校正**：MEGAfm 的晶片時脈沒量過（對數軸上 5% 看不出來），key scaling 會讓高音更快。使用者裁定先不要求精確。想對的話：sr 16、sl 15、彈低音，量聲音消失的時間，模型說約 0.8 秒到 −60 dB。
- [ ] **包絡疊圖**（2026-12-12）：Global 欄 algorithm 圖下方，四個 OP 的包絡畫在同一時間軸（`env_points` 純函式 + `env_overlay`）；carrier 填色、modulator 只畫線，高度跟 level。示意圖，不是時間量測。
      方向依韌體 `FM.cpp`（晶片速率 = 31 − 值）：ar/dr/sr/rr 越大越慢、sr 31 = 不衰減、sl 越大延音越高。**使用者實機確認 attack 31 = 慢慢出來**；dr/sl/sr/rr 的方向只有原始碼為據。**待實機看**：拖推桿圖有沒有照直覺動。
      附帶發現：registry 預設音色（ar 31、dr 0、sl 0、sr 0）照這個方向是「慢慢起來、到頂立刻沒聲」，先前紀錄寫的「attack 31（最快）」是錯的。→ 使用者裁定改（2026-12-12）：預設 ar 0、sl 15、sr 31（dr 0、rr 8 不變）＝立刻發聲、按住不衰減。只影響新 instance 與雙擊歸位；fmscope 的 `ym2612-core` pin 已跟上。
- [ ] 實機聽：十顆按鈕各按一次（Algorithm 8），和弦對不對、根音是不是彈的那個音；特別是 Fine 66（min、dim）與 13（min-、sus4）。 → 2026-12-11 使用者實機：**Fine 66 根音準、sus4（Fine 13）也準**。
- [x] **面板上做的 LFO 連結不會出現在 UI**（2026-12-11 使用者回報；UI → 機器方向正常）。機器按連結鍵會送 `NRPN 1000+lfo = 2*pot + on`（`buttons.cpp:930`，log 有收到 `NRPN 1002 = 41`），plugin 只在 dump 時更新連結表。修：`Shared::report_link`，`midi_in` 收到就改那一格、不回送、丟掉同格未送的請求。**待實機確認**。限制：長按連結鍵清空整顆 LFO 的連結（`lfo.cpp clearLinks`）機器不送任何訊息，要按 Check again 才會更新。
- [x] Connection 收成預設關閉的摺疊區，放最下面；狀態看最上面那行 headline（sent／received 的數字在摺疊區裡）。
- [ ] 實看（Bitwig）：推桿手感、打字時鍵盤有沒有被 Bitwig 攔走、實際字型下的間距。
- [x] 對過使用者拍的面板照片（2026-12-10）：推桿順序一致（detune、mult.、total level、ar、dr、sl、sr、rr），標籤改用面板的寫法；
      面板印的八張 algorithm 圖與 YM2612 編號一致。圖改成面板的畫法：由上往下、輸出箭頭在下、OP 位置照印刷（`ALGOS` 表）。

## Follow 洗掉 Bitwig undo → preset 庫 / plugin 內 undo（2026-11-08，提案中）

- [ ] 問題：Follow 每收一步硬體旋鈕就對 Bitwig 發一次 gesture（`shared.rs` `apply_report`），Bitwig 每次記一筆 undo，使用者的編輯被洗掉；切 preset 一次寫 74 筆。
- [ ] 提案與韌體事實：`docs/proposal-preset-library.md`（`91` 整包送、600 槽、用指紋認槽、plugin 自己的 undo、rescan 取代 gesture）。三個實驗都做完了（2026-11-11）：rescan 也記 undo（C/D 不做），**`91` 會套用被拒的值**（§3 實驗 1）。等使用者裁定 A/B。
- [x] **已做（2026-11-11，決策 27）**：被拒的值改用 `91` 重送。流程是：先要一份 dump 拿最新的 arp，送出只含被拒那幾筆的 `91`，再要一份 dump 確認。裝置設定不放進去，LFO link 也還沒包含。
- [ ] 決策 27 實機驗（Bitwig，MIDI In 開著）：
      **(a) 結果（2026-11-11 Linux Bitwig 6.1）：不會。** 流程照設計跑：dump → `resend refused octave_offset=0` → 檢查用的 dump 顯示仍是舊值，每 10 秒重試一次都一樣。
          Bitwig 收下 plugin 的 SysEx 事件，但沒有從 HW Instrument 送出去（腳本直接走 UCX 時同一個訊息是有效的）。已改成送失敗就不再靠計時重試，等面板動了再試。
          → 使用者裁定（2026-11-11）：Controller 自己開 MIDI Out，**只送 SysEx**（決策 28）。
- [x] **韌體評估（2026-11-11，`docs/firmware-eval-2026-11-11.md`）**：上游已到 5.3（5.1 修 OP2/OP3 envelope 對調與 crash；5.2 忽略 CC 7）。
      Octave 加兩次建議不改。→ 使用者裁定（2026-11-11）：直接刷 5.3 + 回音時間窗（`firmware/`）。**已刷、開機顯示 5.3**；實驗 1b 重跑：被拒過的值走 CC 直接套用。
- [ ] 回音時間窗 patch 送 PR 回原廠（`firmware/0001-echo-window.patch`）？待使用者決定。副作用實測已過（評估文件 §6：時間窗邊界、10/150/500 ms 回音迴路都不會失控）。
- [x] 升 5.2 以上之前：`volume` 的 CC 7 後援會被韌體忽略 → 新 profile `5.2+ NRPN` 與 `5.3 echo fix`（決策 29，2026-11-11）
- [x] 刷機後（mod 版已刷）：Firmware 選 `5.3 echo fix`，四項實機全過（2026-11-11）：Octave 0 直接進去沒有 Waiting、面板 Follow 正常、
      OP2 Env Mode 改到 OP2（Algorithm 8、只留 OP2 發聲，Forward 會起伏；改 OP3 無變化）、Volume 調得動。
- [x] 階梯參數（少於 64 格：MUL、Detune、Attack 等）加「影子」標記（2026-11-19，使用者：直接跳有點不習慣）：拖 slider 時一條灰線跟著滑鼠，
      填色照樣一格一格跳；轉面板旋鈕時灰線跟著旋鈕的原始值（0–255），停 0.7 秒後消失。被 Bitwig 調變的參數不畫面板影子。
- [ ] 實機看：拖 OP1 MUL、轉面板 Detune，影子順不順、顏色會不會太搶眼
- [x] Octave Offset 顯示成聽到的八度（`+0/+2/+4/+6 oct`，每格兩個八度；韌體不改）；MIDI Out 的說明註明只有官方韌體需要（2026-11-11）
- [ ] **決策 28 在 Linux + Bitwig 開不了埠（2026-11-11）**：`midi out: connect … failed: could not create ALSA output subscription`。
      原因：Bitwig 直接以寫入模式打開 raw MIDI 裝置 `/dev/snd/midiC1D0`（`/proc/<BitwigAudioEngine>/fd` 看得到），同一個方向不能再有第二個使用者，ALSA sequencer 的訂閱就建不起來。
      Mac 的 CoreMIDI 允許多個程式同時寫同一個埠，預期可用（未驗）。Linux 的出路待裁：(1) `snd-virmidi` 虛擬埠：Bitwig 改送到虛擬埠，再用 sequencer 接到 UCX，
      Controller 也接到 UCX（系統設定，屬 linux-music-workstation）；(2) 改韌體的回音過濾，從根本上不需要 SysEx；(3) Linux 上維持轉旋鈕。
- [ ] 決策 28 實機驗：Connection → MIDI Out 選 UCX Port 1；Controller 設 Octave 0 讓它被擋 → headline 閃過「Sending … as SysEx」後消失、音高變了；
      log 裡出現 `midi out: OPEN`、`sysex 91: resend refused …`、`check dump shows the values in place`。arp 音序不變。重開專案後 MIDI Out 仍是原本選的埠。
      原文 (a) **Bitwig 會不會把 plugin 的 SysEx 轉給 HW Instrument 送出 DIN**（決定整個功能能不能用）。做法：Controller 把 Octave 設成 0，讓它被擋 → headline 短暫顯示「Sending Octave Offset as SysEx」→ 消失、音高變了。
          log 裡有 `sysex 91: resend refused …` 和 `check dump shows the values in place`。若是 `still refused after resend` → Bitwig 擋了 SysEx，改走 midir 直接開 MIDI Out（SPEC §5 的 MIDI OUT 所有權要先裁）；
      (b) 面板的 arp 音序在重送前後沒變；(c) 自動化一個會被擋的值時，log 不會被洗版（重送最快每 0.25 秒一次）。
- [x] 實驗 2、3（2026-11-10）：rescan **也記** Bitwig undo，也會讓 Bitwig 問存檔 → 「plugin 自己的 undo」不做。結果見提案 §3。
- [x] 合併 gesture（2026-11-10，決策 26）：Follow 收到同一參數的連續回報時只 begin 一次、停手 0.5 秒才 end。
- [ ] 實測：開 Follow 轉一顆面板旋鈕一圈 → Bitwig undo 只多**一筆**；editor 關著也一樣；切 preset（74 值同時）／Take from MEGAfm 是一筆還是很多筆（記下來）；log 有 `follow gesture ended (n params)`。
- [x] Scene：與滑桿不同的值，列名改黃字 `Octave Offset = 1`、滑桿上黃色刻度標出位置（2026-11-10，決策 25）。
- [ ] 實測：兩個 scene 存不同 Octave，互切時列名與刻度跟著變，滑桿不動。
- [x] log 記每次切 scene 的變化（2026-11-10）：`scene 2: 3 values change: volume 127→0, …`（process() 記前後目標值，背景 task 寫 log；切太快時記「n earlier switches too fast to log」）。
      起因：快速互切兩個差很多的 scene 後聲音先卡、再完全無聲，Clear scene 後恢復——是 scene 的值，不是當機；但當時沒有紀錄可查。
- [x] Scene 也存 LFO link 表（2026-11-10，決策 25）：Store 一起存；切 scene 只送有差的格；從 Off 進 scene 時記下當時的表，回 Off 還原；舊 scene 沒存 link 就不動。
- [ ] 實測：Scene 1 開 LFO1→OP1 Level、Scene 2 關掉 → 互切時矩陣跟著變、聲音跟著變；回 Off 恢復原本的表；log 有 `scene n: k LFO links change`。
- [x] Bitwig modulator 疊在 scene 值上、不再讓參數退出 scene；黃條只亮在與滑桿不同的列（2026-11-10，決策 25）。
- [ ] 實測：OP1 Level 掛 Bitwig LFO（±一小段），Scene 1／2 存不同 Level → 互切時擺動的中心跟著換（fmscope 或耳朵聽）；切 Off 回到滑桿值 ± LFO。
      再試 macro modulator + clip 裡畫 macro 的 automation：換 scene 後，同一條線推出的變化跟著新的基本狀態走。

## Scene（2026-11-08，決策 25，程式完成，待實機驗）

- [ ] 存/叫：選 1 → 調幾個值 → Store in 1 → 選 Off（回到 Bitwig 參數）→ 選 1，機器變回去；log 只送了不同的那幾個值。
- [ ] clip automation：在 piano roll 底下畫 Scene 階梯（Off→1→2），播放時每一階都切換；Bitwig undo 歷史**沒有**多出參數變更。
- [ ] 後動的贏：在 scene 1 時轉面板一顆旋鈕（Follow 開）→ 那一列黃條消失、值跟著面板；其他列仍是 scene 1。
- [ ] Voice Mode 在 scene 之間不同：切換那一刻正在響的音被放掉（預期），下一個音用新模式。
- [ ] 存檔重開：專案存在 scene 2 → 重開，headline 不顯示差異、log 沒送任何東西（SPEC §10）。
- [ ] Store 後 Bitwig 是否標示專案已修改（不會的話要提醒使用者手動存；決策 25 已知缺口）。
- [ ] 想法（未裁）：Morph（A↔B 連續內插）；scene 切換點對齊 note-on 之前的提早量。

## 音高實測（2026-11-08，Linux，fmscope 量）

- [x] **Octave Offset 每格 = 兩個八度**：v5.0 `pitchEngine.cpp` 的 `noteToFrequency()` 加一次 `x12[octOffset]`，
      它呼叫的 `innerNoteToFreq()` 又加一次。實測一個 op、MUL 1、Bitwig piano roll C4（MIDI 72）：
      offset 0 → 響 C2（fmscope 叫法，MIDI 36），offset 1 → 響 C4（MIDI 60），都比 MIDI 音低。推得 offset 2 → C6，**沒有一格等於 MIDI 音高**。
      待驗：offset 2 是否響 C6；MUL 1 是否真的是 ×1（若是 ×0.5，上面整體高一個八度）。
- [ ] 決定 Controller 的 `octave_offset` 預設（現在 0 = 低三個八度）：大概改 1。等 offset 2 驗完。可考慮回報上游（雙重相加像 bug）。
- [x] ~~Fine Tune 128 實測約 +7¢~~ **錯的，已被 2026-12-10 的量測取代**（當時機器上的 Fine 很可能不是 128）。
- [x] **絕對音高量測（2026-12-10，Linux Bitwig，5.3 echo fix，fmscope 讀 Hz）**：只留 OP1、Algorithm 8、Octave +0、按住 Bitwig 的 A4（MIDI 81，880 Hz）：
      x1／Fine 128 = 104.9 Hz；x8／Fine 128 = 839.7 Hz；x7／Fine 207 = 886.1 Hz。三筆一致（差不到 1¢）：
      響的頻率 = MIDI 頻率 × 0.07939 × MUL × (1 + Fine/255) × 4^Octave。
      所以 Fine 128 並不準（低 82¢）；**Fine 147 時 x1/x2/x4/x8 都落在八度上，x8 = MIDI 音高**；x7 要 Fine 204（原廠 preset 常見的 207 是 +12¢）。
      常數與算式在 `ym2612-core` `registry::pitch_vs_midi_cents`（測試重現這三筆）。只量過這一台、Octave 0。
- [x] 第四筆驗證（2026-12-10）：x1／Fine 140 = 108.2 Hz，算式預期 108.2 Hz，128 與 207 之間也是直線。
      同一設定 x0.5 讀到 54.9、55.1 Hz（預期 54.1 Hz，高約 25–30¢）：x1 那筆吻合，所以是 fmscope 在 55 Hz 附近讀不準，不是機器或算式（已記到 fmscope BACKLOG）。
- [x] MUL 矩陣右邊加一欄「vs MIDI note」：每個 OP 相對彈的音差幾個八度、幾 cents（Detune 不算）；滑鼠停在上面會說 Fine Tune 設多少會落在八度上。
- [ ] 待驗：Octave +2 oct 那格是否真的整體高兩個八度（算式假設是）；Fine 147 + x8 實量是否 880 Hz。
- [x] `fine_tune` 預設 128 → 147（使用者裁定 2026-12-10）。只影響新加的 instance；已存的專案照存的值。
- [x] Linux 視窗大小：使用者確認重開 Bitwig 後正常（2026-12-10，fork `4566767`）。
- [x] MUL 矩陣調整（使用者：每格高一點、整體緊湊一點）：列高 20 → 26，格寬上限 40，格距縮成 1 px；視窗拉寬時矩陣不再跟著拉長。

## Linux 移植(2026-11-05)

- [x] Linux build + `cargo test` 全過;Bitwig(Linux,Wayland 桌面經 XWayland)掃描 + 載入成功——Mac 上那個掃描 crash 在 Linux 沒出現
- [x] clap-validator 0.4.1:32 過 / 4 敗,敗的是 fmscope BACKLOG「已知限制」同樣的 4 項 state 測試(nih-plug 上游)
- [ ] 實機:MIDI 輸出到 MEGAfm、A02 對實機跑一次、面板 GUI 目測
- [ ] 決策 23 實機驗：(a) 讓 Arp Mode 被拒 → 轉任一旋鈕 → 那行消失、dump 顯示新值；(b) 開專案 → log 有 `dump #1 (quiet)`、differ 行有數字、Bitwig 參數沒被改；
      (c) Apply 後的驗證讀取不再把被拒的值蓋回 Base
- [ ] 決策 24 目測：headline 各狀態（未選 port、In sync、N differ → Send / Take 後回到 In sync、Waiting to send）；最小視窗寬度下那行不擠
- [ ] 待議：被拒的 LFO link 也自動重送（要從 `lfo_links` 表取目標值）。用 `91` 送的話，要先處理一件事：拿 arp 的那份 dump 會用機器的 link 表覆蓋 plugin 的（`report_links`），所以要在要 dump 之前先記下目標值（決策 27）
- [x] ~~Bitwig 把外掛放在獨立程序時會 xrun，可能跟本外掛有關~~ **排除（2026-11-07）**：純 C 的直通 CLAP 外掛一樣會 xrun，
      跟本外掛無關。見 claude-fmscope `BACKLOG.md` 同名條目；追查在 linux-music-workstation，結論：Bitwig 獨立程序 hosting 的設計問題，本機設定沒衝突（`docs/decisions.md`）。**Linux 開發時 hosting 用 with Bitwig，本外掛當掉會連 Bitwig 一起當，測試用拋棄式專案。**

## P0 spike — 待實測(程式碼已完成;Q2/Q3 已由使用者在 Mac 實測答完,見 P0-REPORT)

- [ ] SPEC §14 Q1:Linux 端 MIDI 介面(韌體 5.0、Mac 端 RME UCX 已記錄;型號 **MKII** 2026-09-09 已記入 SPEC 0.3.5)
      2026-11-05:Linux 上 ALSA 看得到 Fireface UCX 三個 MIDI port(hw:1,0,0–2);MEGAfm 接哪一個、雙向通不通待實測
- [ ] Midihub:目前 patch 沒把 MEGAfm 那對 DIN 接到 USB(雙向皆無訊息)。用 Midihub Editor 接上再測;或 P0 全程走 RME UCX 的 DIN
- [ ] **MEGAfm 的 MIDI Thru 必須關**(5.0 `sendControlChange` 有 `if (!thru)`),開著面板完全不送 NRPN。spike 的診斷區(P1)要能偵測「收到回音但無 NRPN」提示這個設定
- [x] SPEC 下一版要改:§14 Q3 括號「4.1 原始碼:SysEx 處理期間會抑制回傳」是 5.0 的行為;4.1 原始碼對應 `90c3b41`(無 tag)(SPEC 0.3.4 已修)
- [x] SPEC §14 Q5:Note FX 插槽 OK、CLAP 調變事件到達(2026-09-08 macOS;附帶發現 sample-accurate 子區塊 → process 750 次/s,見 P0-REPORT Q5)
- [x] SPEC §14 Q6:停播時 process() 持續(KeepAlive 全程被尊重;播放→停止序列也驗過)
- [x] SPEC §14 Q7 主體:plugin 程序內開 port、收面板 NRPN、SPSC 零丟失全通。剩:UCX 拔插前後 CoreMIDI `id` 穩定性
- [x] SPEC §13 A01:單音與和弦通過,每 note 只觸發一次
- [x] SPEC §13 A03/A04:調變通、飽和行為量到(sine 全深度塞爆線路 → note 延遲數秒;square 正常;佇列在 plugin 下游)。剩:P1 節流參數的精確安全速率
- [x] 實機(5.0)Q9:面板**不顯示**遠端 NRPN(只套用);邊界 15/16、31/32 用耳朵實證 `raw >> 4`
- [x] 實機(5.0)Q4:切 preset 送 SysEx 5C ✓(893 bytes);NRPN 10 回 dump **實機確認**(2026-09-09,但**值必須非零**,見 P2「拉」段)
- [ ] 5.0 行為:clock rate 分階 11→13 對既有 preset LFO/arp 同步的影響(重聽)

## P1 阻斷缺陷 — Bitwig 掃描時 editor 弄死 plugin host（2026-09-09 macOS 實測）

**出貨阻斷**：乾淨機器上 Bitwig 掃 metadata 時 plugin host 程序死亡（Bitwig log：
`Could not read metadata for MEGAfm Controller.clap … Communications error with plugin host process`），
plugin 不會進索引、瀏覽器裡完全看不到，UI 只顯示為 "plugin with error" 且無法用 Rescan 救回。

二分結果：`Plugin::editor()` 回 `None` → **掃描成功**、plugin 進索引；之後把 editor 開回來
**正常載入與使用都沒問題**（Bitwig log `Engine loaded plug-in`，GUI 可開、midir 正常）。
所以崩潰只發生在掃描階段那個特殊的 host 程序環境，不是一般執行路徵。

已排除：binary 完整性、code signature、架構與 platform、Info.plist、`log.rs`、dlopen、`task_executor` 的 `.expect`。
clap-validator 沒有 GUI 測試（`list tests` 裡沒有 gui 類），測不到。

讀 nih-plug wrapper 後的結論（2026-09-09，Linux 端桌面分析）：有 editor 時 wrapper 對 host 多曝露的只有 `clap.gui`
extension；掃描器不 `set_parent` 的話，plugin 端唯一會回不同答案的是 **`get_size`（980×640 vs fmscope 520×380）**。
另一個要先排除的干擾：fmscope「同一次重掃成功」可能是索引快取，Bitwig 只重掃 mtime 變過的 bundle。

### ✅ 2026-09-09 已結案：**editor 無辜，根因是原地覆蓋 mmap 中的 bundle（非程式碼缺陷）**

對照實驗（Mac，07:5x）：把**原始失敗的 commit `47eef2c` 重建**（`editor()` 沒有任何開關、editor 全開，
就是當初掃不過的那個 binary），**乾淨安裝**（`rm -rf` 目標後才 `cp -R`，新 inode）、清索引、重掃
→ **掃描成功**，plugin 進索引、Bitwig log 無失敗、無 crash report。

所以三步二分不必做，`MEGAFM_NO_EDITOR` / `MEGAFM_EDITOR_SIZE` / `ctl_log!("editor(): …")`
三組臨時診斷都可以移除。真正的規則是**安裝方式**（下面那條）。

- [x] 移除臨時診斷：`MEGAFM_NO_EDITOR`、`MEGAFM_EDITOR_SIZE`、`editor(): …` / `egui build` / `egui update`
      三行 `ctl_log!`（2026-09-09 已拆）

以下是推導過程，保留備查。

### 2026-09-09 01:52 Mac 回報：掃描崩潰不再重現，原二分有干擾變因

在 `a0348ec` 上乾淨安裝（`rm -rf` 目標後才 `cp -R`）、清索引、`MEGAFM_CTL_LOG=1` 啟動、**editor 開著**：
**掃描成功**，plugin 進索引，Bitwig log 無 metadata 失敗，無新的 crash report。再用 `touch` 觸發第二次重掃，同樣成功。
所以三步二分的前提（editor 在則崩）目前**無法重現**，開始之前請先看這段。

**原二分的干擾變因（我的操作造成，先前沒察覺）**：
- 00:34 我在 **Bitwig 執行中**用 `cp -R` **原地覆蓋**已被 mmap 的 bundle → plugin host 當場崩在
  dyld `dyld3::MachOFile::compatibleSlice`（＝檢查 Mach-O slice 相容性時讀到被抽換的檔案）。
  crash report 已存進 the crash report (not in the public repository)。
- 之後 00:51、00:59 兩次掃描失敗，都是在那次原地覆蓋之後。
- 我「關掉 editor」那一步**同時**做了第一次乾淨安裝（`rm -rf` + `cp -R`，新 inode）——兩個變數一起改，
  我卻把成功歸因給 editor。現在乾淨安裝 + editor 開著也成功，**editor 很可能是無辜的**。
- 尚未做的對照：把舊 commit `47eef2c` 重建後**乾淨安裝**再掃一次。要完全排除還需要這一步。

**另一件事：log 診斷在掃描程序裡拿不到東西。** `MEGAFM_CTL_LOG=1` 啟動 Bitwig、掃描成功之後，
`~/.cache/megafm-ctl/megafm-ctl.log` **完全是空的**（0 行，沒有 `editor(): …` 也沒有 `egui build: …`）。
可能是環境變數沒傳到 plugin host 子程序，也可能掃描器只讀 `clap_plugin_factory` 的 descriptor
（名稱/版本足以建索引）而**從未建立 instance**——若是後者，`editor()` 在掃描期間根本不會被呼叫，
editor 假設就從根本上不成立。步驟 1 的 log 檢查按目前設計無法回答那個問題。

- [ ] ~~三步二分~~（前提不再重現，暫緩）原步驟保留於下，若日後再現再用：
  1. `MEGAFM_CTL_LOG=1` 啟動 Bitwig 重掃 → 看 log 有沒有 `editor(): created = true` 之後的
     `egui build: window spawned`。有 = 掃描器真的開了視窗（問題在 egui/baseview 路徑）；沒有 = 問題在 metadata 查詢（`get_size` 等）。
  2. `MEGAFM_EDITOR_SIZE=520x380` 重掃 → 過了就是尺寸；再試 `800x600`、`980x520` 找門檻。
  3. `touch ~/Library/Audio/Plug-Ins/CLAP/fmscope.clap/Contents/MacOS/fmscope` 後重掃 → fmscope 若也倒，根因是 nih-plug egui editor 在掃描程序的通用問題。
- [x] **crash report 已進 repo**：the crash report (not in the public repository)（唯一一份；
      00:51、00:59 那兩次掃描失敗**沒有**產生 crash report，只有 Bitwig 的 `Communications error`）。
      triggered thread 的 stack 全在 dyld：`compatibleSlice` ← `makeJustInTimeLoaderDisk` ← `dlopen`
      ← `_CFBundleLoadExecutableAndReturnError` ← BitwigPluginHost，時間戳正好是原地覆蓋那一刻。
      這支持「覆蓋 mmap 中的 bundle」而非 editor。
- [x] **安裝方式要寫進文件**（ARCHITECTURE「Build / test」macOS 段已補）：macOS 安裝一律 **先關 Bitwig**，且 `rm -rf` 目標後再 `cp -R`
      （不要原地覆蓋），否則 plugin host 會崩、plugin 被踢出索引，且 UI 的 Rescan 救不回來
      （得手動刪 `~/Library/Application Support/Bitwig/Bitwig Studio/index/<hash>-clap-arm64.index`
      與同名 `-state/`）。ARCHITECTURE「Build / test」的 macOS 那行值得補上。
- [x] 根因修掉後移除 `MEGAFM_NO_EDITOR`、`MEGAFM_EDITOR_SIZE` 與三行 `ctl_log!("editor(): …")` / `egui build` / `egui update` 診斷。（已拆）
- [x] 繞過方式（給實測用）：`MEGAFM_NO_EDITOR=1` 啟動 Bitwig 掃描一次，之後正常啟動即可用完整 GUI；索引建立後不會重掃。開關已進 `src/lib.rs`（本機 Mac 若還有未 commit 的同名改動，`git checkout -- src/lib.rs` 再 pull）。

## P1 缺陷 — 調變時整個面板跟著 LFO 抖動（2026-09-09 macOS 實測）

`editor/mod.rs` 的 `col.label(dim(sent).small())` 顯示 `"sent MUL <mul_label>"`，長度隨值變（`x0.5 -12st` / `x3 +19st +2c` / `x15 +47st -49c`），
位在 `ui.columns(4, …)` 內沒有固定寬度 → LFO 每改一次 MUL 就重排欄寬 → 整個面板以 LFO 的頻率抖動。

- [x] 修（2026-09-09）：該 label 改 `add_sized` 固定寬 + monospace + 補位到 15 字；status bar 的 tx/s、queue 改定寬 monospace；Connection 區的狀態文字也 `add_sized`。
- [x] **修 v2（2026-09-09）**：兩路都做了——MUL 的 `value_to_string` 改 `mul_short()`（`x0.5`…`x15`，≤4 字，長標籤留在已定寬的「sent MUL」行）；
      `slider()` 改成 `allocate_ui_with_layout` + `set_min_size`/`set_max_width` 把整列釘成欄寬，橫條寬度由欄寬反推；Firmware enum 名稱縮短。
      **但 v2 的第二路無效**，見 v3。
- [x] **修 v3（2026-09-09）**：先寫離線版面測試（`editor::tests`，headless egui + no-op `GuiContext`），它當場判 v2 不過：
      760 px 下長數值字串仍把面板從 744 撐到 843 px。原因是 `param_slider.rs:278` 的
      `into_galley(ui, None, available_width, Button)` —— `wrap_mode: None` 在 `left_to_right` 版面被推導成 `Extend`，
      那個 `available_width` 根本沒被採用，接著 `allocate_response(text.size() + padding)` 直接吃下整個文字寬。
      **`set_max_width` 擋不住自己 allocate 超出上限的 widget**，v2 的 pinning 因此無效。
      修法：在該 scope 設 `ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate)`，galley 才會服從剩下的寬度。
      連帶 `SLIDER_MIN` 48 → 34：760 px 最小視窗下欄寬 180，48 px 的橫條會把 value box 壓到 64 px，
      而 `Sequence 1` 要 72 px、`Inv Square` 要 64.8 px（Button style 實測）——會被 truncate 切掉。
- [x] 離線防線（2026-09-09）：`row_size_does_not_follow_the_value_text`（核心，改壞會紅）、
      `panel_size_does_not_follow_the_sent_mul_line`（走真正的 `draw()`）、`slider_min_leaves_the_value_box_intact`、
      `mul_value_text_stays_within_the_value_box`。nih-plug 的參數 setter 是 `pub(crate)`，測試動不了參數值，
      所以改成變動 `value_to_string` 的輸出——反正那才是因。
- [x] **Mac 目測過（2026-09-09，Bitwig）**：GUI 正常，抖動這條結案。
      最小視窗的字串截斷不用另測——4 欄區與 3 欄區的 value box 都是 78 px，最長的值 `Sequence 1` 量到 72 px，
      算式由 `slider_min_leaves_the_value_box_intact` 釘住。（`Sequence 1/2` 是 Arp **Mode** 的值，不是獨立參數。）
- [x] 原分析（保留備查）：真正的大宗是 `ParamSlider` 自己的數值框（2026-09-09 Mac 截圖確認）。
      上一版把「我們自己畫的」狀態文字固定寬了，但漏掉參數本身的數值顯示。

      機制（已對照兩張截圖與 nih-plug 原始碼確認）：
      1. `params.rs:150` 把 `registry::mul_label` 直接當 MUL 的 `with_value_to_string`，
         輸出長度 6–14 字（`x1 0st` … `x10 +40st -14c`）。
      2. `nih_plug_egui` 的 `ParamSlider::with_width()` **只設定 slider 橫條寬度**（`slider_width`）；
         數值框是之後 `value_ui()` 另外畫的，寬度完全由文字撐開
         （`param_slider.rs` 的 `fn ui`：`slider_ui()` 之後才 `if self.draw_value { self.value_ui(ui) }`）。
      3. 於是 OP1 的 MUL 那一列**整列變寬**，長字時甚至覆蓋到 OP2 的「MUL」標籤（截圖可見 `⊔UL`）；
         ScrollArea 的內容寬度跟著變 → 下面每個 `ui.columns` 重新分欄 →
         **Global／LFO 整塊左右跳**（Global 是最左欄所以看似沒動，LFO 1/2/3 位移最明顯）。

      建議修法（兩者都要，缺一仍會抖或會重疊）：
      - **縮短並固定顯示字串**：MUL 的 `value_to_string` 只給倍率（`x0.5`、`x1` … `x15`，最長 4 字），
        把 `+19st +2c` 這種資訊留給 hover 文字或已經固定寬的「sent MUL」那行。
        注意 `mul_label()` 有單元測試釘住字串，改的是顯示用的包裝而不是 `mul_label` 本身。
      - **把整列釘死寬度**：`slider()` 內用 `allocate_ui_with_layout`（或 `add_sized`）給
        「橫條＋數值框」一個固定區域，讓任何參數的數值文字都不可能推動父層寬度。
        僅靠補空白字元不夠——比例字型下同字數的像素寬仍會變，除非 monospace。
      - 同理檢查其他 `with_value_to_string` 與 `EnumParam`（`Triangle` / `Poly 12` / `Off` 長度不一），
        它們雖然不被調變，但使用者一改值就會讓版面跳一下。

## P1 單向 MVP（SPEC §2.2；決策見 ARCHITECTURE.md）

程式碼完成（2026-09-09）：`registry.rs`（74 個 patch 參數 + 18 個排除項）、`params.rs`（nested array）、`sched.rs`（token bucket / per-param interval / round-robin / apply-all，8 個離線測試）、`editor/`、`tests/registry.rs`。
cargo test 22 過、clippy 0、clap-validator 32/4 基準。以下是實測退出條件：

- [x] **GUI 目測過**（Bitwig，2026-09-09）：面板可開、三區都在；調變時的面板抖動已修（v3，見上面的缺陷條目）
- [x] **A02 第一次全跑（2026-09-10 00:30）無效，工具已修**：`a02_verify` 送值後只等 40 ms 就要 dump，實機回來的 dump
      **落後一步**（每列 dump 都是上一個送出值），整份 115 NO-OP / 80 MISMATCH 全是假的；settle 改 150 ms 後 `--only` 三個參數 9/9 exact。
      更糟的是它的還原是「送 74 筆就當還原了」——那次跑完機器有 **44/86** 個值不對。現在 `restore()` 會 dump 驗證、對被拒的槽走 CC 後援、
      列出仍然不對的槽與被拒的 LSB；`--restore <baseline.syx>` 可回放存檔。回放 `a02-baseline-1788971360.syx` 後只剩 6 個 LSB=2（中毒值）、
      無 CC 的槽，轉一下面板再回放一次即可。**教訓：對硬體的「還原」沒有 dump 驗證就不算還原。**
- [x] **A02 過（2026-09-10 00:45，實機 5.0，`fixtures/a02-2026-09-10.txt`）**：74/74 參數 min/mid/max 共 211 個值全部 `exact`，
      0 個 quantised——韌體對這 74 個 NRPN 都是原值存取，registry 的 `Kind` 與 shift 全部正確。跑完 `restore()` 驗證 74/74 回到 baseline。
      registry 裡全部 `Verified::Documented` 已翻成 `Ok`。**P1 退出條件至此全部收掉**（A01、A02、A03、A04、A08）。
- [x] ~~**A02**（實機，5.0）：**工具已就緒（2026-09-09）**~~——`cargo run --example a02_verify -- --out "USB MIDI Device Port 1" --in "USB MIDI Device Port 1"`
      每個參數送 min/mid/max → NRPN 10 要 dump → 比對，結束時把開跑前的 dump 寫回實機並存成 `a02-baseline-*.syx`。
      Linux 對 sim 跑過：74/74 exact、8.6 秒、還原 74/74。實機跑完把它印出的 `flip to Verified::Ok` 清單套進 `registry.rs`。
      預期會看到的差異：`volume`/`glide` 已照韌體原始碼改成 Stepped（決策 15）；LFO shape 的 dump 編碼與 NRPN 輸入相同（`setLFOShape` / `dumpPresetAsSysEx` 對過）。
      MIDI Thru 要關、channel 要對，否則第一個 baseline dump 就 timeout。
- [x] **A03 過**（2026-09-09 實機）：LFO 掛 `OP1 MUL`，實機音高跟著走，note 不延遲
- [x] **A04 長時間旁證**（2026-09-09）：一個 instance 連續跑約 117 分鐘、送出 169,177 筆，
      全程穩定 24–25 tx/s、queue 0–1，沒有堆積也沒有漂移（單一被調變的 OP1 MUL）。
- [x] **A04 送出端過**（2026-09-09 實機）：LFO **一路加到 15 Hz 都沒有 note 延遲**——P0 spike 在 4 Hz sine 就會延遲數秒，節流方案（決策 4 的量化後才送 + 決策 5 的 token bucket / 合併）有效。預設 `Rate Limit` 120 tx/s 未觸頂，**看來不需要調高**。剩：同時掛 3–4 個 modulator 的多參數情境，以及 status bar 的 tx/s / queue 讀數紀錄
- [x] **A08 過**（2026-09-09 實機，log 判定）：參數與視窗大小還原目測過；載入後 `tx_total=0`，
      放 20 秒仍是 0，按 Apply 之後實機才同步。**接收不會觸發送出**——期間轉硬體面板收到 50 個 NRPN，`tx` 一直是 0
      （SPEC §5.2 要的單向行為，本來沒有專門的退出條件，這次順便驗到）。
      驗這條的專案**必須沒有調變**：第一次測時專案裡還留著 A03 的 LFO → OP1 MUL，載入就以 24 tx/s 一直送，判不了
- [x] **Apply to hardware 過（送出端）**（2026-09-09 實機，log 判定）：
      `tx` 0 → 74（= `PATCH_LEN` 40+16+18，整份 patch 不多不少），45 ms 內已送 8 筆 / queue 66，**1.05 秒內送完**，
      tx/s 峰值 66（低於 rate limit 120），之後 20 秒停在 74 沒有多送；無 drop、無 queue full。
      判準的教訓：P1 一改參數就即時送，plugin 與硬體本來就同步，直接按 Apply **沒有可見效果**——
      要先在硬體面板上把音色轉走，Apply 才有東西可證。第一次實測「看不出有沒有用」就是卡在這
- [~] Connection 區的 MIDI In 診斷：轉硬體面板 → 有顯示（2026-09-09 實測，前半過）。
      後半未測：開 MIDI Thru 再轉 → 應顯示「no NRPN - is MIDI Thru on?」
- [ ] 4.1 CC profile：只確認切換不會 crash，不做實機驗證（決策 8）
- [x] `volume` → `Stepped{128, shift 1}`、`glide` → `Stepped{16, shift 4}`（2026-09-09，韌體原始碼；決策 15）。這兩個參數的 host 範圍變了，存過的專案（目前只有測試專案）該值會被 clamp。
- [x] 韌體 5.0 未驗參數逐項打勾——A02 自動掃描一次全過（2026-09-10），見上

## P1 缺陷 — Apply 之後實機沒聲音（2026-09-09，成因已確定）

**成因**：把硬體 dump 跟 `gui: apply patch` 的紀錄對起來（2026-09-09 22:36），74 個參數裡
**Apply 會改動硬體的有 50 個，其中 32 個送的是使用者從來沒碰過的 registry 預設值**——43% 的 patch 是虛構的。
不是協定錯、不是量化錯、也不是單一參數錯：**盲送一組沒人選過的值，本來就會毀掉音色**。

所以正確的修法是 P2 的「拉」（見下），不是去調預設值。在那之前 Apply 就是會這樣，這是設計的必然結果而不是 bug。

- [x] **一個沒被排除的疑點（2026-09-09 Linux 端 review；2026-09-10 Mac 驗過，結案）**：「43% 是虛構值」解釋的是**使用者的音色被毀**，不是**完全沒聲音**。
      Apply 之後硬體等於整份 registry 預設 patch；那份 patch 的包絡與 level 看起來該出聲（attack 31、SL 0、OP4 TL 27、alg 0）。
      若它真的靜音，預設值本身有問題，P2 的「拉」救不了第一次用、硬體沒 preset 可拉的人。
      **驗過（2026-09-10 16:40）：有聲 preset → Apply → 彈，有聲。** 預設 patch 本身會出聲；昨晚的沉默就是 43% 虛構值 + 值 0 被拒（現已由 CC 後援與 Read/Load 處理）。疑點結案。
      原驗法：硬體隨便一個有聲 preset → Apply → 彈；**有聲但難聽**＝結論成立；**無聲**＝還有一個參數沒抓到，
      用 dump diff 那 50 個逐一二分（volume 已從原始碼排除：data 255 → 數位 pot 與實體旋鈕轉到底同一個位置）。
<details><summary>原本的逐項排查過程（保留備查）</summary>



A08 與 Apply 的**送出端**都過了（74 筆、1.05 秒、無 drop），但 Apply 之後實機不出聲。
`dump_default_patch`（`registry.rs` 的 ignored 測試）印出實際送出的 74 個值，包絡看起來該出聲：
attack 31（最快）、decay 0、sustain level 0（SL 0 = 維持最大）、sustain rate 0、`volume` 255、`algorithm` 0（OP4 當 carrier）。

- [x] 排除 `voice_mode`(208) / `octave_offset`(209)：實機轉這兩個聲音沒回來。
- [x] ~~**最可疑：`op_level` 的方向**~~（已由下一條排除）。Apply 前硬體處於有聲音的狀態，面板送來的 `OP3 Level`（NRPN 4002）raw = **0**；
      我們 Apply 送的是 **200**。若韌體暫存器直接吃 `raw >> 1`，200 → TL 100 ≈ −75 dB = 靜音。
      但這與 `P0-REPORT.md` Q9 的「Total level：右移 1（**再 127 − x**）」矛盾——照該公式 200 應為 TL 27（大聲）。
      **不要憑文件改預設值**：先讓硬體回答——按住音，實體轉 OP4 Level 到出聲，讀 log 裡 NRPN 5002 的 raw。
      結論要同時修正 `registry.rs` 的 `default` 與 P0-REPORT Q9 那一列（其中一個是錯的）。
- [x] `op_level` 的方向**是對的**：使用者實測面板顯示 0–63、63 最大聲，符合 P0-REPORT Q9 的
      面板 = `raw >> 2`、TL = `127 − (raw >> 1)`。我一度推論成反向，是錯的，registry 與 P0-REPORT 都不用改。
- [x] `op_env_mode` / `op_rate_scaling` 也不是原因。但發現它們是 `legacy_cc: None`——
      **面板上沒有實體 pot**，所以永遠無法用「轉旋鈕看收到什麼」來驗，只能靠 dump。

</details>


## P1 缺陷 — NRPN 208/209 違反決策 7（2026-09-09 發現）

`ARCHITECTURE.md` 決策 7 說 NRPN **200–209** 寫 EEPROM、**不做成 plugin 參數**，但 `EXCLUDED` 只列到 207：
`voice_mode`(208) 與 `octave_offset`(209) 是 plugin 參數，每次 Apply 都送，而且可被自動化（掛調變 = 連續寫 EEPROM）。

- [x] **韌體確認（2026-09-09，v5.0 原始碼 `nrpn.cpp` `handleNRPN`）：208/209 不寫 EEPROM。**
      `NRPN_SET_VOICE_MODE`(208) 只設 RAM `voiceMode` 再 `resetVoices()`；`NRPN_SET_OCT_OFFSET`(209) 只設 `octOffset`。
      全韌體的 `EEPROM.update/write` 都在 `setters.cpp`，沒有一個碰這兩個變數。所以走「不會寫」那條：決策 7 文字改為 200–207，code 不動。
      **但 208 每收一次就 `resetVoices()`（12 個 voice 全 noteOff）**，而且 MPE 開著時被忽略——掛調變等於每步殺音。
- [x] 把 `voice_mode` 改 `.non_automatable()`（2026-09-09；不改 state 格式，A08 不用重測）。
- [x] ~~先確認韌體：208/209 到底寫不寫 EEPROM。~~**兩種結果要做的事不同**——
      會寫 → 移進 `EXCLUDED`、從 `params.rs` 拿掉，`PATCH_LEN` 74 → 72（參數集合變 → state 格式變 → A08 要重測）；
      不會寫 → 決策 7 的「200–209」寫得太寬，改決策文字而不是改 code。
- 註：實測已排除它們是「Apply 後沒聲音」的原因。

## 協定硬限制 — `NRPN 值 = 0` 是 no-op（2026-09-09 實機測定，v5.0）

**送 `NRPN <任意編號> = 0`，韌體完全不動作，參數保持原值。** 三個不同編號驗過，不是特例：

| 送出 | 結果 |
|---|---|
| `NRPN 10 = 0`（dump 指令） | 無回應；`= 1 / 64 / 127` 都回 893 bytes |
| `NRPN 2001 = 0`（OP1 MUL，原值 64） | 忽略，維持 64 |
| `NRPN 2001 = 256`（14-bit 非零、位元組為 0） | **一樣忽略** → 判斷是看取出的位元組，不是 14-bit 值 |
| `NRPN 2004 = 1`（OP1 Decay，原值 192） | 192 → 1，成功 |
| `NRPN 2004 = 0`（承上，原值 1） | 忽略，維持 1 |

**後果（今晚的行為要重新理解）**：registry 裡 `default: 0` 的參數——decay、sustain level、sustain rate、
feedback、fat、glide、algorithm、lfo depth、arp range、vibrato depth、env mode、rate scaling——
**從來沒有真正送達硬體**。Apply 送 74 筆，硬體只吃非零的那些，其餘靜默丟棄並保留舊值。
這是 Apply 結果無法預測的第二個成因（第一個是「43% 是虛構的」）。
使用者把 OP1/2/3 Level 拖到 0 時聽到純音，其實硬體停在拖曳途中的 1，不是 0。

- [x] **機制確認（假說 2026-09-09 Linux 讀碼提出；2026-09-10 Mac 實機打過，三個預測兩個成立、一個未做）：不是「值 0」的規則，是防回音過濾。**
      `midi.cpp` `handleControlChange()` 第 921 行：`if (lastSentCC[0] == number && lastSentCC[1] == val) { /* ignore */ }`——
      **任何**收進來的 CC 只要跟本機**上一次自己送出的 CC**（編號＋值）相同就整筆丟掉。本機送 NRPN 是四筆 CC，最後一筆永遠是
      `CC 38 = 值的低 7 位`，所以 `lastSentCC` 平時就是 `(38, 上次面板送出值的低 7 位)`。
      只要使用者最後一個面板動作落在低 7 位為 0 的值（raw 0、raw 128、或按鈕切到 off：pickup、thru、arp 長按關、octave 0…），
      之後每一筆送進來的 `CC 38 = 0` 都被當回音丟掉，NRPN 狀態機卡在 state 3，整筆交易消失。
      這解釋全部量測：0 被吃、256 被吃（CC 38 同樣是 0）、1/64/127 正常、**`CC 21 = 0` 正常（編號 ≠ 38）**。
      `handleNRPN` 與 `nrpn.cpp` 本身沒有任何值的檢查，也符合「原始碼看不到條件」。
      **三個可證偽的預測，用 `midi_probe --poke` 打：**
      1. **現在 raw 128 也送不進去**（`--poke 2001=128`：14-bit 128 = CC 6 → 1、CC 38 → 0）。
      2. 面板上按 pickup mode 切成 **on**（本機會送 `NRPN 202 = 1`，`lastSentCC` 變 `(38, 1)`）→ 之後 `--poke 2001=0` **會成功**，
         改成 **1 與 129 送不進去**。中毒的值會跟著面板最後一筆走。
      3. 關機重開（`lastSentCC[0]` 初始化為 255）→ 第一次面板動作之前 `0` 可以送。
      **實機結果（2026-09-10，`midi_probe --listen/--poke`）：**
      1. ✅ 中毒值 0 時 `--poke 2001=128`（CC 38 = 0）被吃，`64` 正常——過濾器看的是 CC 38，不是位元組。
      2. ✅ pickup mode 本來就是 on（202 = 1），旋鈕沒掃過 220 就不送——第一次測無效。
         掃過全程後面板最後一筆 `CC 38 = 109` → `--poke 2001=0` **64→0 成功**（整晚被吃的 0 過了）；
         接著 `2001=109` **被吃**、`2001=110` 成功、`2001=64` 還原成功。**中毒值 = 面板最後一筆 CC 38，證實。**
      3. ⏳ 關機重開（`lastSentCC[0]` 初始 255 → 第一次面板動作前 0 可送）未做；機制已由 1、2 釘死，做不做隨意。
      **已落地**：`process()` 從診斷 MIDI In 收到的每筆 CC 追蹤中毒值（CC 38 → 記其值；其他 CC → 清除），
      raw 低 7 位撞上時走 legacy CC（`fbf4c8f` 的 fallback），`tx_cc_fallback` 計數進 GUI 每秒 log。
      前提：診斷 MIDI In 要開著；沒開就停在起始猜測 0。
      **邊角（2026-09-10 Linux review，已修）**：被拒收的 NRPN 讓韌體 `nrpn_state` 卡在 3（等 CC 38）；`op_level_4` 的舊 CC 正好是 **38**，
      後援送出時會被當成殘留交易的 data LSB，把值寫進上一個被拒的參數。現在 CC 38 後援前先送 `CC 99 = 127` 重置狀態機
      （state 1 下的 CC 38 走 pot 路徑）。另一個例外仍在：`op_level_4` raw 0 且中毒值 0 時，後援的 `CC 38 = 0` 也被同一個過濾器吃掉，無解。
      註：韌體只在送 NRPN 時呼叫 `sendControlChange`，所以「其他 CC 清除標記」那條實務上不會發生，留著無害。
- [x] **UI 明示送不出去的值（2026-09-10）**：`process()` 每次送出時依 `deliverable()` 規則（無 CC 且低 7 位撞中毒值；
      或 `op_level_4` 的 CC 38 也撞）標記 `Shared::undelivered[slot]`，下次成功送出就清掉。
      面板在單向提示下方固定一行（空白時也佔位，版面不跳）：
      「N values not delivered - the MEGAfm refuses data LSB x until a panel knob moves; then Apply: OP1 Env Mode, …」。
      `deliverable()` 有離線測試（含 Mac 量到的 109/237/110 案例）。
      Mac 驗法：OP1 Env Mode 設 Off（raw 0、無 CC）→ 該行出現；轉一下面板旋鈕（中毒值變）→ 按 Apply → 該行清空、dump 顯示 0。
      **Mac 實機驗過（2026-09-10 00:20，log + dump）**，一次 Apply 把三條路徑都走到了：
      - 追蹤：啟動猜測 `refused_lsb=0` → 面板掃 OP1 Level 後 log 變 **112**，即時。
      - 正常 NRPN：`op_env_mode_1=0`（LSB 0 ≠ 112）送達，dump `2008 = 0` ✓。
      - CC 後援：`op_sustain_level_4=240`（LSB 112，有 CC 41）走 CC，`cc_fallback=1`，dump `5005 = 240` ✓。
      - 送不出去：`glide=240`（LSB 112，**無 CC**）被拒，dump `221 = 64`（舊值）——正是該標記 undelivered 的案例，
        GUI 那行應顯示「1 values not delivered … data LSB 112 … Glide」。
      註：啟動猜測 0 在面板動之前可能與硬體不符（此機當時實際中毒值是 109），那一行在第一筆面板 CC 進來前反映的是 plugin 的「以為」。
      **第二次 Apply（面板再掃一次，中毒值 → 2）**：Glide 240 送達（dump `221 = 240` ✓，那行清掉 Glide），
      但改列出 6 個 raw = 2、無 CC 的參數（OP4 Env Mode、Note Priority、Octave Offset、Arp Mode、LFO1/LFO3 Shape）——
      而 dump 顯示六個**都已經是 2**（第一次 Apply 就送到了）。Apply 全部重送，被拒的「重送」不代表硬體落後。
      已修（`6cf4057`）：`Shared::delivered[slot]` 記住每槽最後確知在硬體上的 raw（成功送出時寫；面板 NRPN 進來也寫），
      被拒且與之不同才標 undelivered；`stuck()` 純規則 + 離線測試含這兩個案例。**Mac 驗過（2026-09-10 16:40）**：Apply → 掃面板 → Apply，那行保持空白，不再誤報已在硬體上的值。
      **另一個觀察**：plugin 狀態列顯示 `ch 13`，但硬體在 ch 7 且一切正常——Bitwig 的 HW Instrument 會改寫 channel，
      所以 plugin 的 channel 參數實際上**不會**到達硬體。決策 9（避開 ch 16 工具模式）與 MIDI In 的解碼 channel 都建立在
      「plugin 的 channel = 硬體 channel」上，這個前提在 HW Instrument 路徑下不成立，要在 SPEC §5.2 對一下。
- [x] **已做（2026-11-06，決策 23，待 Linux 實機驗）**：MIDI In 看到面板的 CC 38 讓中毒值變動 → 被拒的槽自動重送；link 尚未包含。原文：中毒值一變就自動重送 `undelivered` 的槽，使用者就不用按 Apply。這是「非使用者動作觸發的送出」，
      跟 SPEC §5.2「不自動送整組快照」的精神要對一下再決定；只重送被拒的那幾筆，不是整份。
      若成立：**沒有 NRPN 端的繞法**（低 7 位就是 CC 38 的值，換不了編碼），但 plugin 收得到面板每一筆 NRPN，
      所以 **plugin 可以精確知道現在哪個低 7 位中毒**（就是最後收到的 CC 38），對那個值走 CC（有 `legacy_cc` 者）或明示送不出去。
      根治只能改韌體：過濾器排除 CC 98/99/6/38，一行。**PR 草稿已寫好：`docs/firmware-pr-echo-filter.md`**（2026-09-10），你看過就能送。
- [x] **CC 路徑沒有這個限制，繞法成立**（2026-09-09 實機）：`CC 21`（OP1 Decay）
      `50` → raw 192→100 ✓、**`0` → raw 100→0 ✓**、`96` → raw 0→192 ✓。
      **限制只在 NRPN 的接收路徑上。** 另外這也證實**韌體 5.0 確實接受 CC**——
      決策 8 原本寫「4.1 CC 路徑只做不測」，現在它是 5.0 上可用的第二條通道。
- [x] ~~**改 Apply：raw 為 0 且有 `legacy_cc` 時改送 CC。**~~ 已被「追蹤中毒值 + CC 後援」（決策 16）取代。覆蓋率實測：
      74 個 patch 參數裡有 **28 個沒有 `legacy_cc`**；預設值 raw = 0 的有 **40 個**，
      其中 **20 個有 CC（可繞）、20 個沒有（仍然無解）**——無解的是 8 個 `op_env_mode`/`op_rate_scaling`
      加上 `glide`、`voice_mode`、`octave_offset`、`arp_mode`、`arp_clock_sync`、`vibrato_clock_sync`、
      3 個 `lfo_retrigger`、3 個 `lfo_clock_sync`。
- [x] ~~**registry 預設值應避開 raw 0**~~ 不需要：機制是「面板最後一筆的低 7 位」而非 0，預設值改成 1 只是換一個會被吃的值。
      在 P2 回讀落地前，預設 patch 至少要能整份送達，否則 Apply 永遠是半套。
- [x] 寫進 SPEC 0.3.7 §14.1 實機事實表；ARCHITECTURE 決策 8 修訂、新增 16（2026-09-10）。
- [x] Apply 的語意已定：能繞就繞（CC 後援），不能繞在 UI 明示未送達（決策 16）。~~
      並且 registry 的預設值應避免 0（改用 1）以免預設 patch 有一半送不到。
- [x] ~~這條也要寫進 SPEC §14 的實機事實表。~~（同上）
- [x] `a02_verify` 誤判修掉（2026-09-09）：每個值送出前先把參數停到別的值，硬體沒動就標 **`NO-OP`**，結尾另列「被拒收的值」。
      sim 加 `MEGAFM_SIM_REFUSE_LSB=0` 模擬拒收，Linux 驗過三個參數的 0 都標 NO-OP、其餘 exact。
- [x] **plugin 端 CC 後援已進 `process()`（2026-09-09；Mac 2026-09-10 00:20 驗過，見下）**：`Shared::refused_lsb`（預設 0）——
      raw 的低 7 位等於它、且參數有 `legacy_cc` 時改送舊 CC（7-bit，`raw >> 1`），其餘照常 NRPN；
      `tx_cc_fallback` 計數，GUI 每秒的 log 行多了 `cc_fallback= refused_lsb=`。
      **假說成立後**把 `lib.rs` 第 4 段 drain 迴圈裡那行註解掉的 `shared.refused_lsb.store((v & 0x7F) as i32, …)` 打開，
      中毒值就會跟著面板最後一筆走；不成立就維持常數 0。
      Mac 驗法：Bitwig 把 OP1 Decay 拉到 0（有 CC 21）→ log 的 `cc_fallback` 加一、實機 dump 顯示 0；
      把 OP1 Env Mode 設 Off（無 CC）→ 送不出去，dump 不變（這 20 個之後要在 UI 明示）。

## 協定硬限制 — 續：被拒的 NRPN 會拖垮後面的 CC 後援（2026-09-10 Mac 實測）

Apply 時中毒值為 0（面板最後一筆 CC 38 = 0，也是啟動猜測），log 的 `apply patch` 對上自動 Read 的 dump：
**24 個 LSB=0 的值沒送達**，其中一半**有 CC**（attack/decay/level/release/detune…）——CC 後援明明送了（`cc_fallback` 有加），硬體卻沒吃。
原因：無 CC 的槽（env mode、rate scaling…）照樣送 NRPN → 被拒 → 韌體接收狀態機停在 state 3 等 CC 38 →
**接下來的 CC（21、29…）全被當成交易的一部分吞掉**，直到下一筆 NRPN 的 CC 99 重啟。昨晚單獨測 CC 21 = 0 會過，是因為當時狀態機是乾淨的。
- [x] 修（`process()`）：被拒且無 CC 的槽**不送**（送了只會卡狀態機，還是進不去）；**每一筆** CC 後援前都先送 `CC 99 = 127` 重啟（原本只在 CC 38 前送）。
      被跳過的不計入 tx。
- [x] **Mac 驗過（2026-09-10 22:05）**：面板停在 LSB 1 → Apply → 自動 Read：差異只剩 raw=1、無 CC 的 `lfo_looping`，
      有 CC 的全部送達（上一版同情境掉 24 個）。GUI differ 0、「not delivered」只列 LFO3 Looping。
- [x] dump 回報到「我們最後送的值」時清掉舊的 not-delivered 標記（`Shared::report`），清單不再列已經在硬體上的槽。
- 註：「not delivered」那行顯示的 LSB 是**現在**的中毒值，不是被拒當時的——面板動過之後數字會對不上清單。小事，之後改成不顯示數字或記錄被拒時的值。

## P2 讀取硬體（「拉」）——今晚的實測把它從 nice-to-have 變成必要（2026-09-09）

- [x] **手動 Read / Load Mac 驗過（2026-09-10 16:40，Bitwig + 實機）**：Read 後 0.3 s 收到 dump（74/74 slots）；
      轉 1 顆旋鈕 → Read → differ = 1 → Load → 滑桿跳到面板位置、differ = 0、tx 只增加變動的槽數。
      A07「可取得完整快照」與 A09 的一半到此成立。使用者的直覺是「轉旋鈕 GUI 沒跟著動」——那是設計（手動 Read/Load），
      自動跟隨是 P2 後段的事，見「選項」。
- [x] ~~**手動 Read / Load 已進 code（2026-09-10，決策 17，待 Mac 驗）**~~：Connection 區多一行
      「hardware dump #N (221 entries): M of 74 differ from the plugin」與兩個鈕。
      Read from hardware → `process()` 送一筆 `NRPN 10`（值避開中毒值）→ dump 從 MIDI In 進來，midir 執行緒重組 SysEx
      （CoreMIDI 可能分段，`sysex_feed` 有離線測試）→ `ym2612_core::dump::parse` → `Shared::hw_patch`、`hw_dump_gen` +1，
      log 一行 `dump #N: 893 bytes, 221 entries…`。Load into plugin → GUI thread 用 raw `ParamSetter` 寫 74 個參數
      （plugin 之後會把同樣的值送回硬體，無害）。dump 也會更新 `delivered[]`，所以「未送達」那行以硬體回報為準。
      **Mac 驗法**：MIDI In 開著、面板轉走幾個值 → Read → 那行顯示 differ 數與面板動的數量一致、log 有 `dump #1` →
      Load → differ 變 0、面板參數在 GUI 上更新、`tx` 增加 ≤ 74。再按 Read → differ 仍 0。
      這條過了就是 A07 的「可取得完整快照」與 A09 的一半。
- [x] **Follow panel Mac 驗過（2026-09-10 21:50，A05/A06）**：滑桿跟、`applied` +1、`tx` 不增加、automation 有點；掛 LFO 時 Base 不跟（修過零交叉點問題 `d9fe262`）；關 Follow 後不跟、differ +1。
- [x] ~~**Follow panel 已進 code（2026-09-10，決策 18，待 Mac 驗）**~~：Connection 區「Follow panel」勾選（持久化、不可自動化、預設關）＋「N applied」計數。
      機制：midir 執行緒每收到面板 NRPN（或 dump 的每一項）→ `Shared::report()` 記值並標記；`process()` 對該槽 **hold**（最多 2 秒不送）；
      GUI 每幀把標記的值用 begin/set/end 寫進 Base（調變中的槽跳過）→ **release** 讓排程器把 last_sent 設成該值，不回音。
      關著 Follow：標記被清掉、不動作（P1 行為）。GUI 關著、Follow 開著：hold 逾時、Base 不動（SPEC §8.1）。
      Load 現在也 release，不再把載入的值送回去。Apply 後排程佇列清空 + 400 ms 自動 Read 一次，differ 行就是 A09 的驗證。
      `sched.rs` 新增 hold/release 兩個離線測試（hold 期間不送、release 後不回音、逾時不動 last_sent）。
      **Mac 驗法（A05/A06）**：MIDI In 開、勾 Follow → 轉面板旋鈕 → GUI 滑桿跟著動、`applied` +1、`tx` **不增加**（無回音）、
      log 沒有該槽的送出；Bitwig 對該參數開 automation write（touch/latch）錄一段 → 有 automation 點；
      掛 LFO 在同一參數再轉面板 → 滑桿不動（Base 穩定）。關 Follow → 轉面板 → 滑桿不動、differ 行 +1。
      Apply 後 0.4 秒 log 出現 `apply done, requesting a dump`，differ 行顯示 0（或列出被拒的）。
- [x] channel 參數改名 **Out Channel**（2026-09-10，決策 21）：只是 plugin 自己送出事件的 channel，HW Instrument 會改寫；MIDI In 解碼本來就不看 channel。id 不變，舊專案值保留。
- [x] **多 instance（A11）已進 code（2026-09-10，決策 20，待 Mac 驗）**：每個 MIDI In port 一個跨程序 lock file（`~/.cache/megafm-ctl/locks/`，內容 `pid:instance`）。
      第二個 instance 選同一個 port → 狀態行「is used by another Controller instance」、不開；第一個關掉或移除後，2 秒 poll 會接手。
      holder 程序死掉留下的殘檔會被接管。`port_lock.rs` 有兩個離線測試（拒絕、接管、不刪別人的檔）。
      **Mac 驗法**：同專案放兩個 Controller、都選 UCX → 第二個顯示 in use、log `held by another Controller instance`；刪掉第一個 → 第二個 2 秒內 OPEN。
      **Mac 驗過（2026-09-10 22:35）**：第一版刪掉第一個後**永遠** in use——Bitwig 把刪掉的裝置留給 undo，instance 不會被 drop，鎖不放，
      而且兩個 instance 同一個 pid，「持鎖者還活著」的檢查也看不出來。改成 **deactivate 就關 port 放鎖**（`25d5447`）後，
      log `releasing the port` → 1 秒內第二個 `OPEN`，兩輪都對。
      也試 Bitwig 的「每個 plugin 獨立程序」設定。

SPEC §91 早有「P2 起可讀取硬體載入實機狀態」。今晚證明了**沒有它，Apply 就是盲的**：
使用者只碰過 4 個參數，另外 70 個 plugin 只是照 registry 猜，Apply 把這 70 個猜測寫進硬體 → 音色爆掉。
有「拉」之後流程才成立：載入專案 → 拉一次 → plugin 等於硬體 → 之後的編輯與 Apply 才有意義。

- [x] **dump 格式已完全解開**（2026-09-09 實機，fixture：`fixtures/dump-5c-2026-09-09.syx`）：

      ```
      F0 00 21 44 5C 01 00 00 | 221 × [id_hi id_lo val_hi val_lo] | F7      共 893 bytes
         └─ Twisted Electrons ─┘        14-bit NRPN 編號 + 14-bit 值（實際值 ≤ 255）
      ```

      221 組 = **86 個參數各一組** + **3 × 45 組的 LFO link 矩陣**（id `1000/1001/1002`，決策 7 列為 P2 功能）。
      86 個之中 **74 個正好是 registry 的 patch，一個都沒漏**；另外 12 個是 `11, 112–114, 200–207` 這些裝置設定。
      **編號就是我們已經在用的 NRPN**，不需要逆向任何私有佈局。切 preset 硬體就會主動吐。
- [x] **`NRPN 10` 主動要 dump：實機驗證通過，但值必須非零**（2026-09-09 實機測定）：
      `NRPN 10 = 0` **完全沒有回應**，1 / 64 / 127 都回 893 bytes 的 dump。
      原始碼只讀到 `msg == NRPN_DUMP_CURRENT_SETTINGS` → `dumpPresetAsSysEx()`，**沒讀到值的條件**；
      `a02_verify` 原本送 0，於是一路 timeout，害我們先後去追接線、port 與 channel。
      **教訓：讀碼推得的觸發條件，寫進工具前要先用實機打過一次。**
      `sendNRPN` 在 `processingSysex()` 期間靜默，要 dump 時別同時送 SysEx。
- [x] **路線探測工具 `examples/midi_probe.rs`**（2026-09-09）：唯讀，只送 dump 請求，掃「輸出 port × channel × 請求值」，
      找到就把該用的 `a02_verify` 指令印出來。此機答案：out/in 都是 `USB MIDI Device Port 1`（RME UCX 的 DIN），channel **7**。
- [x] **dump parser 完成（2026-09-09）**：`ym2612_core::dump::{parse, encode, Dump::patch, lfo_links, device_settings}`，7 個離線測試吃 fixture，`encode(parse(x)) == x`，arp 1/16/0 步都驗過。`megafm_sim` 現在用它回應 NRPN 10。
      **前綴不是固定 8 bytes**（2026-09-09 對照 `sysex.cpp` `dumpPresetAsSysEx`）：
      `F0 00 21 44 5C` + `seqLength`(1 byte) + `seqLength × 2` bytes 的 arp 音符(MSB/LSB) + 221 × 4 + `F7`。
      fixture 的 `01 00 00` 是 seqLength = 1、一顆音 0，**不是 header**；arp 最多 16 步（`seq[16]`），總長 893–923。
      parser 要先讀 seqLength 再跳。韌體註解寫 220 組是舊的，實際 221（fixture 已核實：86 單項 + 3×45 link）。
- [x] **A02 因此可以自動化**（2026-09-09 推導）：送一個值 → 讀 dump → 比對編號與數值。
      不用再靠耳朵一個一個試——今晚光是 OP4 Level 一個參數的可聽門檻就花掉一輪來回。
- [x] **「叫使用者轉一遍旋鈕來回讀」的路走不通**（2026-09-09 推導）：
      `op_env_mode` 與 `op_rate_scaling` 是 `legacy_cc: None`——**面板上沒有實體 pot**，硬體不可能主動送出它們。
      **更正（2026-11-08，讀 v5.0 原始碼）**：有面板組合鍵。Rate Scaling = 按住 LOOP + 推該 op 的 DETUNE 推桿，**會送 NRPN**（`pots.cpp` `loopHeld`）；
      Env Mode = 先動該 op 任一推桿，再按 LOOP（開/關）、TRIANGLE / SAW 切兩種循環（哪顆對 forward / ping-pong 待上機確認，`updateSSEG` 的位元是反著寫的），**不送 NRPN**（`setSSEG` 不呼叫 `sendNRPN`）→ Follow 只能從 dump 得知。
      40 個 operator 參數裡有 8 個屬於這類。所以回讀必須走整包 dump，不能靠累積面板動作。
- [x] ~~解析 893 bytes 的 dump 格式~~（與上一條合併；格式見上）

## P2 一起做（2026-09-09 實測後提出）

- [x] **MIDI In port 改下拉選單（2026-09-10，決策 19，待 Mac 驗）**：`midi_in` IntParam 移除，改持久化 `{id, name}`；
      Connection 區 ComboBox 列背景 Poll 每 2 秒更新的 port 清單；選了就背景 Connect（先 id 後名稱）；
      Poll 同時做拔插：偏好 port 不在 → 狀態行「not present - waiting for it」，插回來自動重開；開著的 port 消失 → 關閉並等待。
      **Mac 實測（2026-09-10）**：拔線**不會被看見**——不是 CoreMIDI 保留裝置（拔掉後清單確實 11 → 7），
      而是**長命程序看到的清單是舊的**：CoreMIDI 的裝置變更通知要靠建立 client 那條執行緒的 run loop 處理，
      plugin 的背景執行緒從不跑 run loop。`midi_probe --listen 15` 實驗：不 pump，插回 Midihub 後仍 `7 (was 7)`；
      `--pump` 後拔線 `7 (was 11)`。修法：`MidiIn::list()` 在 macOS 先 `CFRunLoopRunInMode` 20 ms（`core-foundation`，
      midir 底下本來就有）。另加 `kMIDIPropertyOffline` 過濾（無害）。**Mac 在 Bitwig 驗過（2026-09-10 22:55）**：選 Midihub → 拔 → 2 秒內 waiting →
      插回 → 2 秒內 OPEN → 換回 UCX 正常。**A12/A13 過。** 別拔 UCX——它也是音訊介面。
      **Mac 驗法（A12/A13）**：選 UCX port → 存專案 → 關開 Bitwig → 自動重連（log `midir: OPEN`）；拔 UCX → 狀態行變 waiting，
      Bitwig 不卡；插回 → 2 秒內重開、面板 NRPN 又進來；換另一個 port 再選回來也對。
      舊專案的 `midi_in` 索引會被忽略，偏好從空開始，要重選一次（A08 順手再跑一次）。
      原文：~~（現在是 `IntParam` 0–16 配 ParamSlider，要用猜的）。~~
      不是換 widget 而已，底下的模型要換：
      - 現在存的是 **1-based 索引**，而索引不穩定——插拔一台介面，同一個索引就是別的裝置，
        存過的專案會開錯 port。P2 的「重連」（SPEC §2 P2 範圍）本來就得解這件事。
      - 改成存 **port 名稱**（`#[persist]` 字串），開啟時用 `MidiIn::list()` 的 `(id, name)` 比對；
        找不到就顯示「上次的 port 不在」而不是靜默開錯。順便讓它不再是可自動化的 host 參數（現在是，沒有意義）。
      - GUI 用 `egui::ComboBox` 列 `MidiIn::list()`；列舉有成本，快取起來、開下拉時才刷新。
      - 現在做等於改兩次 state 格式（會動到 A08），所以跟 P2 一起。

## P3 穩定化（2026-09-11 起；SPEC §2.2）

- [x] **v1.0.0 結案（2026-12-12）**。使用者實測清單 A–H 回報：版面／推桿／打字、algorithm 圖、矩陣、十顆和弦（Fine 147／66／13 根音皆準）、LFO 連結（UI → 機器）、雙向同步、換 preset 自動跟上、bypass、移除再加回都過。當天 log：單一 instance 最長連續約 1 小時，`queue` 最高 3、絕大多數為 0，無 panic、無 not-delivered。包絡圖時間：ar 30 實測約 17 秒，與模型相符。
      **結案時仍未驗**：(1) ~~面板做的 LFO 連結顯示在 UI~~ → 2026-12-12 使用者實機確認正確（log 有 `LFO3 link pot 2 on/off`）；同時再次遇到「plugin 改連結後面板燈不跟」，即下方 2026-10-17 的韌體行為（MIDI Feedback 關），已寫進說明書；(2) macOS 編譯與今天的新版面；(3) 拔 USB 介面的自動重連（使用者的介面是 Fireface，不便拔，只有離線測試）；(4) Bitwig device preset 未做。
- [x] 正式跑 30 分鐘：見上一條（未另外記 tx/s 統計）。
      **第一天的收集（2026-09-11 07:38 → 09-12 11:40，同一個 instance 活 28 小時）**：0 panic、0 queue full；
      6880 筆送出、tx/s 最大 44、queue 最大 1；449 筆面板 NRPN；關專案時 `releasing the port` → `closed`，鎖放乾淨。
      **但每秒狀態行是 GUI 寫的，視窗關著就沒數據**——6880 筆裡只記到 9 秒。已改：背景 poll 每 2 秒在視窗關著時寫 `bg:` 行。
      註：`mv` 掉正在被寫的 log，plugin 會繼續寫到改名後的檔（同 inode）——要換檔得先關 Bitwig。
      **09-12 → 09-17**：沒有演奏（tx 0），但生命週期又累積三輪：安裝後 Bitwig 掃描兩個 instance 秒建秒毀無 crash；
      09-15 與 09-17 各開一次專案 → `OPEN` 自動重連（A12 的「存專案重開」半句過）→ 關專案 `releasing` → `closed`。
      視窗關著時 `bg:` 心跳有寫（43 行），新的背景記錄路徑確認可用。**30 分鐘演奏數據仍待收。**
- [ ] 生命週期：關開專案、bypass、移除 device、Bitwig 重啟、拔插介面各一輪，log 無 panic、port 與鎖都放乾淨。
- [x] 操作說明：`README.md`、`docs/MANUAL.md`、`docs/MANUAL.zh-TW.md`、`LICENSE`（ISC，2026-12-11）。內容照程式與本檔寫，**使用者尚未對著實機讀過一遍**。
- [ ] **開源**（2026-12-11 起，2026-12-12 改定做法）：**本 repo 繼續當開發用的私有 repo，保留完整歷史；公開 repo 是匯出目標，每次發版一筆 commit**（`tools/export_public.sh <公開 clone>`：拿掉 crash 報告、編好的韌體、私人筆記接線與個人信箱，殘留就中止）。決定：只發原始碼，不做預編版、不簽章；開源第一版 = v1.0.0 現況。GitHub 名稱：公開版叫 `megafm-ctl`，本 repo 改名 `megafm-ctl-dev`。fmscope 同法。**可見性由使用者自己切**。2026-12-12 進度：使用者已把名稱對調（本 repo 的 origin 現在是 `ncn2o/megafm-ctl-dev`；公開版 `ncn2o/megafm-ctl` = 本機 `~/Projects/megafm-ctl-public`，v1.0.0 已匯出並打 tag）；fmscope 乾淨版在 `ncn2o/fmscope-public`（本機 `~/Projects/fmscope-public`），**使用者裁定 fmscope 先不公開**（2026-12-12）：名稱不對調，`fmscope-public` 留著當 private 備用。**fmscope 的 `ym2612-core` 現在跟公開版 `megafm-ctl`：core 改了要先匯出，fmscope 才 `cargo update` 得到。**仍未驗：macOS 編譯。
- [ ] Bitwig device preset：HW Instrument + Controller 在 Note FX 槽，附建議接線。
- [ ] `ym2612-core` 公開與否（fmscope 決策 11：它公開了 fmscope 才能公開）。

## 協定硬限制 — pickup mode 也擋 NRPN（2026-10-17，原始碼 + 實機）

`movedPot(number, data, isMidi)`（`pots.cpp:271`）在 switch 之前就過 `if (pickupMode && !pickup[number]) doPickup(...)`，
**isMidi 不會繞過**。`doPickup`（`pickup.cpp:160`）只在 `|data − 目前值| ≤ 21` 時接受並設 `pickup[number]=1`，否則只播接手動畫、值丟掉。
`loadPreset()` 把 `pickup[]` 全清。此機 pickup mode = on（202 = 1，09-10 就讀到）。
**後果：切過 preset 之後，plugin 送的任何值只要離目前值超過 21 就靜默丟掉**，直到使用者實體轉過那顆 pot、或剛好送到 ±21 內。
Apply、Load、a02 全部受影響；之前 211/211 全過只是因為中間沒切 preset、每顆 pot 都被實體動過。
今天的 a02（feedback 開著、剛切過 preset）：71 exact / 138 NO-OP / 2 timeout，「exact」多半是值本來就在那裡的假陽性；
還原也失敗。**feedback 是否另有成本仍未分離**（pickup 動畫佔 LED matrix 可能是 dump timeout 的來源）。
- [x] 實機復原（2026-10-17 15:00）：面板轉一顆 pot → `11=0` ✓ → `202=0` ✓（使用者同意，pickup 關）→ `--restore` **all slots match**
      （同一份 baseline 在 pickup 開著時還原失敗、關掉後一次成功——這本身就是判定）。a02 全跑見下。
- [x] **今天兩次全跑（feedback 開 71/138；pickup 關 109/102）都無效——不是 feedback 也不是 pickup**（2026-10-17 15:10 判定）：
      plugin 的 log 顯示 instance 從 13:59 起**一直以 ~12 tx/s 送出**（測 (a) 掛在 OP1 MUL 的 Bitwig LFO 沒拿掉），
      a02 跟 plugin 兩個寫入端共用一個 MIDI port，4-CC 的 NRPN 交易在線上交錯，韌體單一狀態機約每隔一筆就丟一筆 → 交替 pass/fail。
      09-10 的 211/211 是 Bitwig 關著跑的。`a02_verify` 檔頭已加警告；plugin 送出從 a02 這邊看不見（機器不回音），無法自動偵測。
      **pickup 擋 MIDI** 的結論仍成立（原始碼 + 09-10「旋鈕沒追上就不送」+ 今天 pickup 開著還原失敗、關掉成功），但今天的數字不能拿來量它。
- [ ] a02 全跑（pickup 關、feedback 關、**Bitwig 的 LFO 拿掉或關 Bitwig**）→ 應回 211/211。
- [x] **feedback 的真實成本已量（2026-10-17 15:00，Bitwig 關、pickup 關、port 上只有 a02）**：
      feedback 關：187 exact / 24 NO-OP（24 個全是 LSB 127 = 當時的中毒值，echo filter，已知），還原全對。
      feedback 開：**一模一樣的 187 / 24** → 150 ms 間隔的逐筆寫入零成本。
      但 feedback 開著時：掃描中 1 次 dump 要求逾時（前一次開著跑也有 2 次），**還原的 74 筆 8 ms 連發丟了尾端 17 個**（整個 LFO 區），
      驗證 dump 也逾時——顯示工作讓機器在 Apply 速率的連發下跟不上。**結論：feedback 保持關**（已關回）；
      矩陣寫 link 後面板燈不跟的問題留給韌體 PR（草稿第二項）。丟掉的 17 個已用 `--restore` 補回。
- [ ] a02 全跑（pickup 關、feedback 關、**Bitwig 的 LFO 拿掉或關 Bitwig**）→ 應回 211/211。
      → 實際 187/24：24 個是 echo filter 擋 LSB 127，這條算過。要 211/211 得先轉面板讓中毒值離開測試值集合（0/127/112/120/96…）。
- [x] **Follow 回音 bug 的實機驗證過（2026-10-17 15:22，`0cfc7dd` + 預設開 `19411eb`）**：Bitwig 開、Follow 勾、無 modulator → a02：
      plugin 收了約 250 包 dump、**tx 全程 0**，判定 187 exact / 24 NO-OP（LSB 127，echo filter）與 Bitwig 關著時**完全相同**，還原全對。
      修之前同情境是 252 包 / 252 筆回送、每隔一筆就丟。
- 註：zsh 不會把未加引號的變數做字詞切割——`midi_probe ... $NR` 會把 74 個 `--read` 當成一個參數、靜默跑成路線掃描；要用 `${=NR}` 或 `eval`。今天「讀到 0」三次都是這個。
- [x] 決定（2026-10-17，使用者）：pickup mode **關**。理由：它唯一保護的時機（切 preset 後第一次碰旋鈕）是這個用法最不需要的，
      代價卻是 plugin 送的值隨機消失；而且 pickup 開著時實體旋鈕追上之前**不送 NRPN**，Follow/Read 也跟著有盲區。
- [ ] UI：Read 時從 dump 的 202 看到 pickup = on 就在 Connection 區警告「pickup mode on: values sent after a preset change may be dropped」。
- [ ] 韌體 PR 草稿已加第三個候選：`movedPot` 的 pickup 檢查加 `&& !isMidi`。

## 硬體 LFO link 矩陣 UI（2026-10-17 提出；決策 7 當初排除 1000–1002 是「P2 功能」，不是 EEPROM）

前提釐清：Bitwig 的 modulator 透過 CLAP 只能看到「某參數有調變量」，看不到來源、也無法從 plugin 指定——
「像真的 plugin 一樣在 UI 裡決定 LFO 控制誰」只有**硬體自己的 3 個 LFO** 做得到。硬體 LFO 動參數時 plugin 看不見
（不走 MIDI、dump 只給 Base），所以 link 標記是「上次 Read 時的表」，靜態的；跟 Bitwig 調變的即時指示要分開顯示。

- [x] **1. 每列「正在被 Bitwig 調變」小點**（2026-10-17 實作，待 Mac 驗）：列右端藍點，label hover 寫 modulated。：資料現成（`process()` 每 block 記的 Base≠Effective，0.7 s 記憶），hover 顯示 modulated。零風險。
- [x] **2. Read 之後每列標 LFO1/2/3**（2026-10-17 實作，待 Mac 驗）：label 下方 LFO1/2/3 色條（橘／青／紫），hover 列出；畫的不佔版面（`marks_do_not_move_the_layout`）。對照表即 `LFO_LINK_POTS`。原文：：`Dump::lfo_links(lfo)` 已解成 `(pot, linked)`；缺的是 **pot id → registry slot 對照表**
      （P0-REPORT 的 pot 表有 operator 那一半，globals 要補）。Connection 區或 LFO 區各顯示「LFO1 → OP1 Level, OP2 MUL, …」。
- [x] **3 的前提已解（2026-10-17，原始碼 + 實機）**：v5.0 `nrpn.cpp:323`——`NRPN 1000+lfo = pot×2 + linked`，`pot < 51`，
      直接寫 `linked[lfo][pot]`（RAM；`linked[]` 沒有任何 EEPROM 寫入）。`NRPN.md` 的 51-pot 表已進 registry：
      `LFO_LINK_POTS`（45 個可連目標；volume / fine tune / glide 不可連；注意韌體區塊順序 OP1、OP3、OP2、OP4，且 sustain rate 在 sustain level 前）。
      **實機（Mac，`midi_probe --links --poke`）**：`1000=21` → LFO1 連 `op_mul_3` ✓；`1001=101` → LFO2 連 `fat` ✓；`1000=20`／`1001=100` → 兩個都解除 ✓。
      機器狀態還原為全未連。（`--poke` 對 1000–1002 印的 before/after 是表的第一列，無意義；看 `--links` 的前後。）
      **注意**：link 值 ≤ 101、沒有 legacy CC，撞到中毒 LSB 時無後援——寫入 UI 要走 undelivered 那套提示。
- [x] **3. 寫入 link 的 UI**（2026-10-17 實作，待 Mac 驗）：面板最下方可摺疊「Hardware LFO links」，5 欄（OP1–4 各 8、Other 13）× 每列 1/2/3 切換。
      寫入：`Shared::set_link` → `link_on/off` 位元 → `process()` → `sched::request_link`（同桶、同 round-robin，決策 22）；
      中毒 LSB 或 4.1 profile → 不送、進「not delivered」行；dump 進來就整表覆蓋並清掉。Apply 不送 link。
      sim 已加 `linked[3][51]`、1000–1002 寫入、dump 照表輸出、`links`／`link <1-3> <id> on|off` 指令；`midi_probe --links --poke` 對 sim 結果與實機一致，`MEGAFM_SIM_REFUSE_LSB=21` 時 1000=21 不生效。原文：：前提都齊了，純 plugin 端工作（Linux 可用 sim 離線做：sim 要加 `linked[3][51]` 與 1000–1002 的讀寫）。
      每列一個小 LFO1/2/3 切換、或 LFO 區一張 3 × 45 的矩陣。寫入走 `sched`（它是 NRPN，走一樣的預算佇列與中毒值檢查），
      但**不是** plugin 參數（決策 7 不變）：link 狀態存 `#[persist]`，Read 時從 dump 更新。
- [ ] **Mac 驗 1–3**：(a) Bitwig LFO 掛 OP1 MUL → 該列右端藍點，拿掉 0.7 s 內消失。
      (b) Read → 矩陣與 `midi_probe --links` 一致；面板上手動連一個 LFO（按住 LFO 鍵轉 pot）→ 再 Read → 矩陣與該列色條跟上。
      (c) 矩陣點 LFO1 → OP3 MUL → 實機聽得到 LFO 推 OP3 MUL、再 Read 仍為亮；再點解除。log 有 `gui: LFO1 link op_mul_3 (pot 10)` 與 dump 行的 `linked 0x…`。
      (d) 存專案、重開：矩陣是存的那張、tx 不增加（沒有自動送）。
- [x] **(c) 的燈號不跟（2026-10-17 實測 + 原始碼）**：plugin 寫 link 後，面板 LFO 燈要等使用者「動別的 pot 再動回來」才更新。
      韌體：收到 link NRPN 時 `if (showMidiFeedback) showLink();`（`nrpn.cpp:342`），而 `showLink()` 只畫 `targetPot`（最後一顆**實體**動過的 pot）的三顆燈；
      feedback 關著時燈只在實體 pot 移動且 `targetPot` 變了才刷新（`pots.cpp:912`）。此機 **NRPN 11（MIDI Feedback）= 0**。
      5.0 **沒有面板手勢**能切這個設定，只有 `NRPN 11 = 1`（寫 EEPROM 3955 一次，決策 7 所以不做成參數；用 `midi_probe --poke 11=1` 一次性設定）。
      開了之後：plugin 寫 link → 燈立刻對「最後動過的那顆 pot」更新，剛好就是使用者「先調該參數再看燈」的流程。
      代價：feedback 開著時 plugin 每送一筆值，面板數字顯示也會跟著跳（調變時 24 tx/s = 顯示閃爍）。使用者自選。
      韌體 PR 可順帶：link 寫入時 `showLink()` 不該被 feedback 旗標擋——燈顯示的是 link 狀態，不是 MIDI 回饋。
- [ ] 待議：Apply 要不要也送 link 表（135 筆 ≈ 1.1 s @120 tx/s，或只送與上次 dump 不同的）；現在 Apply 不碰 link。

## P0 之後(等報告出來再排)

- [x] SPEC §3.1 裁決 **(b)-lite**（2026-09-09，ARCHITECTURE 決策 14）。實作項見下方 P2。
- [x] 抽 `ym2612-core` crate（2026-09-09）：`crates/ym2612-core`＝registry + nrpn + dump + music（music 從 fmscope `analysis/music.rs` @ `6f9ce36` 原樣搬入），零依賴、31 個離線測試。本 repo 改成 workspace。
- [x] **跨 repo：不合併，fmscope 以 git 依賴吃本 repo 的 `crates/ym2612-core`（2026-09-10，fmscope 決策 11）**。fmscope 的 `music.rs` 已刪、路徑不變、25 測試過。對 fmscope 的說明在其 `docs/megafm-ctl-sync-2026-09-10.md`。~~SPEC §0 原意是 fmscope 改 workspace、Controller 搬進去當第二個 plugin。現在 crate 先住這裡，因為 Mac 端的測試 clone 與 `cargo xtask bundle megafm-ctl` 都不用動。~~
      要決定的是最終住哪（fmscope repo、本 repo、或第三個 repo），決定後 fmscope 改吃它並刪掉自己的 `music.rs`。搬家是一次目錄移動加一條 path 依賴。
- [x] **(b)-lite Mac 驗過（2026-09-11 07:45）**：視窗關著轉面板 → Bitwig 參數跟著動、automation 錄到點、重開視窗 applied 增加、掛 LFO 的不跟。決策 14 收。
- [x] ~~**(b)-lite 已實作（2026-09-10，待 Mac 驗）**~~：fork `4fad0ba`（`InitContext::gui_context()`，CLAP wrapper 從自身 weak ref 造 context），
      兩 repo pin 都升到 `4fad0bae458c07e0ffb984a51a7667ddfdf8497c`。plugin：`initialize()` 收下 context 存 `Shared`；Follow 的套用邏輯搬成 `Shared::apply_report()`，
      GUI 開著由每幀套用、關著由 midir 執行緒直接套用並通知宿主；調變偵測改由 `process()` 每 block 記錄（0.7 秒記憶，兩條路共用）；
      editor 包了一層讓 `Shared::editor_open` 跟著視窗。
      **Mac 驗法**：Follow 開、MIDI In 開 → **關掉 plugin 視窗** → 轉面板旋鈕 → Bitwig 的參數 inspector／automation 跟著動、
      log 有 `gui: window closed` 之後沒有 `gui:` 行但 `follow_applied` 增加（重開視窗看 applied 計數）→ 開 automation write 錄一段有點；
      掛 LFO 的參數在視窗關著時轉面板 → 不動。log 開頭應有 `initialize: gui context available`。
- [x] 跨 instance 協調方式：lock file（2026-09-10，決策 20，見 P2 段）

### Patch theory view(P2 回讀之後;2026-09-09 提議)

**定位**:fmscope 量事實、ctl 算理論。從 registry 的 op MUL、DT、level、algorithm、feedback、voice mode
算出這個 patch 理論上會出現的 pitch class,再跟 fmscope 用同一份和弦模板比對。放 P2 之後,因為 P1 不回讀面板,
軟體端參數不一定等於實機。

**規則**:
- 八種 algorithm 的 carrier 表(0–3:OP4;4:OP2+OP4;5/6:OP2+OP3+OP4;7:全部)。
- carrier MUL → 相對根音的音程與 cents(fmscope `music.rs` 的 `cents_of_mul`)。
- 有 modulator 時,聽到的基頻是 carrier 與 modulator 的最大公因數;用半格單位 k = 2·MUL 算整數 gcd。
- 得到的 pitch class 對 12 根音 × {major, minor} 模板比對,報根音偏移(同 fmscope v3「推定和弦根音」)。
- 三種警示 = 理論失效:DT ≠ 0(推離格點)、voice mode = Dual Ch3(operator 頻率獨立)、高 feedback(OP1 頻譜近噪音)。

**限制**:理論只給可能性不給音量;P1 不回讀面板。

**共用邏輯的輸入形狀(2026-09-09 定)**:模板比對函式吃「12 個 pitch class 各一個權重」的向量。
fmscope 傳 dB 換算的權重,ctl 傳等權(有 = 1、無 = 0)。不用「pitch class 集合」,免得 fmscope 要自己定砍弱音的門檻。
這段比對 + carrier 表 + gcd 規則進 `ym2612-core`;兩邊共用同一份邏輯是抽 core 的第一個非純數學理由。

**出處**:fmscope BACKLOG v3「推定和弦根音」;本 repo SPEC §0 的檔案層級比對構想。

## 已知限制(上游)

- nih-plug CLAP wrapper 的 `state-reproducibility-*` 與 `state-invalid-random` clap-validator 項目失敗,同 fmscope BACKLOG「已知限制」,非本 repo 可修。
