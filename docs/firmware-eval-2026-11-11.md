# 評估：改 MEGAfm 韌體（2026-11-11）

起因：這段時間最花力氣的是 5.0 的 CC 回音過濾（決策 23、27、28），使用者問改韌體會不會比較簡單。

## 1. 上游現況

- 原廠 repo 在 v5.0（2026-06-14）之後又出了三版，**使用者的機器還在 5.0**：

| 版本 | 日期 | 內容 | 對 Controller 的影響 |
|---|---|---|---|
| 5.1 | 2026-10-19 | 修 MIDI stop / channel 16 sustain 的記憶體破壞；**OP2/OP3 loop-envelope 對調修正**（面板、NRPN、dump 都改成面板順序）；CC123 當 All Notes Off；其他 channel-mode CC 不再被當成旋鈕 | 5.0 上 Controller 的 `op_env_mode_2` 實際改到的是 OP3 的 envelope（反之亦然），升 5.1 後就對了，Controller 不用改 |
| 5.2 | 2026-10-19 | **忽略 CC 7**（DAW 在 clip 開頭送 0 會讓機器靜音） | `volume` 的 legacy CC 是 7：被拒時的 CC 後援在 5.2 以後**無效**，要把它當成「無 CC」處理（新 profile 或版本判斷） |
| 5.3 | 2026-10-30 | envelope rate scaling 在 loop 切換與重載 preset 時保持一致 | 無 |

- **回音過濾在 5.3 還是原樣**（`midi.cpp` `lastSentCC` 比對，不看時間）。
- Build：PlatformIO（ATmega1284P），原廠附 Dockerfile 與 `make firmware.syx`，CI 會 `check_fmt`（clang-format）。刷機方法跟升 5.0 時一樣（SysEx，約 80 秒）。

## 2. 改動一：回音過濾加時間窗（建議）

- 現況：進來的 CC 只要跟機器「上一個送出的 CC」號碼和數值都一樣，就丟掉，不管隔多久。
- 改法：只在送出後 `kEchoWindowMs`（100 ms）內才當成回音。真正的回音（DAW 把 OUT 繞回 IN）幾毫秒到幾十毫秒內就回來，照樣擋；Controller 隔一段時間才送的相同值放行。
- 改動量：4 個檔、+9/−1 行（`lastSentCCms = millis()`、比對多一個條件、常數）。草稿在 scratchpad 的 MEGAfm clone，branch `echo-window`（基於 v5.3）。
- **Build 驗過（2026-11-11）**：原廠 Docker 映像，`make check_fmt && make firmware.syx` 成功；RAM 83.2%（13638/16384 bytes），Flash 49.3%。產出的 `firmware.syx` **沒有刷**。
- 完整 diff（基於 `v5.3` `8efd86f`）：

```diff
diff --git a/include/constants.h b/include/constants.h
index b2cdc4e..ddcd5f2 100644
--- a/include/constants.h
+++ b/include/constants.h
@@ -78,6 +78,8 @@ const byte kVersion1 = 3;
 
 const byte kDefaultSeq[16] = {0, 0, 0, 0, 12, 12, 12, 12, 0, 0, 12, 0, 0, 12, 12, 0};
 
+// How long after sending a CC an identical incoming CC counts as its echo.
+const unsigned long kEchoWindowMs = 100;
 const byte x12[] = {0, 12, 24, 36};
 /*
     With PPQN = 24, a quarter note = 24 ticks:
diff --git a/include/megafm.h b/include/megafm.h
index ac41ab3..0635b90 100644
--- a/include/megafm.h
+++ b/include/megafm.h
@@ -33,6 +33,7 @@ extern byte SSEG[4];
 extern byte lastOperator;
 extern bool secPast;
 extern byte lastSentCC[2];
+extern unsigned long lastSentCCms; // millis() when lastSentCC went out
 extern byte lastSentMega[2];
 extern byte lastSentYm[2];
 extern int displayFreeze; // when >0 show only preset number after preset change
diff --git a/src/MEGAfm.cpp b/src/MEGAfm.cpp
index 21fa784..cdc891d 100644
--- a/src/MEGAfm.cpp
+++ b/src/MEGAfm.cpp
@@ -32,6 +32,7 @@ byte v4Preset; // detect with a magic bit in the preset if it's already been sav
 // Used in: loop.cpp, pots.cpp
 bool secPast = false;
 byte lastSentCC[2];
+unsigned long lastSentCCms;
 byte lastSentMega[2];
 byte keyPressure[128];
 byte lastSentYm[2];
diff --git a/src/midi.cpp b/src/midi.cpp
index 4b21930..ce1cea3 100644
--- a/src/midi.cpp
+++ b/src/midi.cpp
@@ -926,7 +926,10 @@ void handleControlChange(byte channel, byte number, byte val) {
 		}
 		// did we receive 1982 twice on channel 16?
 
-		if ((lastSentCC[0] == number) && (lastSentCC[1] == val)) {
+		// An echo of our own last CC comes back within a few ms of being sent
+		// (a DAW routing MEGAfm OUT back to MEGAfm IN). The same CC arriving
+		// later is a new message from the host and must not be dropped.
+		if ((lastSentCC[0] == number) && (lastSentCC[1] == val) && (millis() - lastSentCCms < kEchoWindowMs)) {
 			// ignore same CC and DATA as sent to avoid feedback
 		} else {
 
@@ -1007,6 +1010,7 @@ void sendControlChange(byte number, byte value, byte channel) {
 	if (!thru) {
 		lastSentCC[0] = number;
 		lastSentCC[1] = value;
+		lastSentCCms = millis();
 		Serial.write(175 + channel);
 		Serial.write(number);
 		Serial.write(value);
-- 
2.43.0
```
- 副作用：
  - 有回音接法、而且回音延遲超過 100 ms 的人會失去保護（不會無限循環：NRPN 有 `lastNRPN` 去重，legacy CC 走 `movedPot(isMidi=1)` 不會再送出）。
  - 面板剛動的 100 ms 內，Controller 送出完全相同的值仍會被擋（Controller 從 dump 看得出來，下次再送）。
  - `millis()` 已在 `buttons.cpp` 使用，timer0 沒被改作他用。
- 對 Controller：決策 23 的「看面板 LSB 判斷會不會被拒」、CC 後援、狀態機重置、決策 27/28 的 SysEx 重送都變成不需要，但要保留給官方韌體。需要一個 profile 或版本判斷（dump 裡沒有版本號，可能要讓使用者選）。
- 送 PR 回原廠的可能性：改動小、保留原本用意，理由清楚（5.0 的 NRPN 讓 CC 38 的值很常撞），機會不差。

## 3. 改動二：Octave 加兩次（建議**不改**）

- 確認：`pitchEngine.cpp` 外層（`noteToFrequency` 等）加一次 `x12[octOffset]`，`innerNoteToFreq` 又加一次，所以每格是兩個八度。
- 這是 2023-06-14 commit `8c358d5`（修 pitchbend / fat）起就有的行為，**兩年多來存下的 preset 都依賴它**。改掉的話，所有用過 octave offset 的 preset 音高都會變，原廠不太可能接受，自己改也會讓舊 preset 變調。
- 建議：Controller 介面把它標成「+2 oct / step」，不改韌體。

## 4. 建議順序

1. 先升官方 5.3（不涉及自己維護分支）：拿到 OP2/OP3 envelope 修正與 crash 修正。升級前 Controller 要先處理 CC 7（volume 後援）。
2. 回音過濾：草稿已經 build 過。要刷的話，先刷自己的版本測（Octave 0 不再被擋、面板旋鈕正常、DAW 回音接法仍被擋），再決定要不要送 PR。

## 5. 刷機結果（2026-11-11）

- 使用者裁定直接刷 mod 版（5.3 + 回音時間窗），沒有先刷官方 5.3。檔案與 patch 存在 `firmware/`（`MEGAfm-5.3-echofix.syx`，sha256 `48a4e875…3959037`；MEGAfm repo branch `echo-window` commit `cf0b8b1`）。（公開 repo 只附 patch，不附編好的 `.syx`。）
- 注意：用原廠 Dockerfile 重編未修改的 v5.3，跟官方 release 的 syx 不是逐 byte 相同（工具鏈版本沒固定），所以 mod 版也帶著不同的編譯器版本。
- 刷法：按住 ARP MODE 開機進 bootloader，`amidi -p hw:1,0,0 -s firmware/MEGAfm-5.3-echofix.syx -i 300`（254 包、76 秒、無錯誤）。重開機顯示 5.3。
- 實機驗（Bitwig 關著，腳本直接走 UCX，proposal §3 實驗 1b 重跑）：轉面板旋鈕後機器最後送出 CC 38 / 111；送 Fine Tune = 111 走一般 NRPN（CC）→ **APPLIED**（5.0 上同一情境是 REFUSED）。SysEx `91` 也照常有效、arp 不變；還原 150 成功。
- 刷回官方：同樣進 bootloader，送 GitHub release 的 `MEGAfm.5.3.syx`，Controller 改選 `5.2+ NRPN`。

## 6. 副作用實測（2026-11-11，`firmware/echo_tests.py`，Bitwig 關著、直接走 UCX）

| 測試 | 結果 |
|---|---|
| A. 時間窗邊界：面板送出 CC 38/v 後 <5 ms 送 Fine Tune = v；放手 >300 ms 後再送同樣情況的值 | <5 ms：被擋；>300 ms：套用。時間窗照設計運作 |
| B1. 回音迴路 10 ms：機器送出的每個 byte 延遲後原樣送回，轉旋鈕 4.5 s | 1692 bytes，放手後 3 s 內完全安靜，沒有回授風暴 |
| B2. 回音迴路 150 ms（超過時間窗，回音會被套用） | 1308 bytes / 4.6 s，放手後安靜 |
| B3. 回音迴路 500 ms | 1248 bytes / 5.3 s，放手後安靜 |

| 終值檢查（腳本記下面板對每個參數最後送出的值，回音結束後讀 dump 比對） | 500 ms：OP4 MUL 4 = 4；150 ms：OP3 Decay / Sustain Lvl / Sustain Rate 148 / 58 / 178 全部相符。晚到的回音沒有把值蓋回舊的 |

- 慢回音進得去，但機器收到 NRPN / legacy CC 不會再送出（`movedPot(isMidi=1)`），所以不會循環；回音照順序到，最後一個回音就是最後的值。
- 這些情境多半不是日常操作（回音接法本身是設定問題，Bitwig monitoring 的回音通常 < 100 ms）；留作送 PR 時的證據。
