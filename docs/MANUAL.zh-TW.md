# MEGAfm Controller 操作說明

English: [MANUAL.md](MANUAL.md)

## 1. 開始之前

**MEGAfm 這邊**

- 韌體 5.0 以上。
- **MIDI Thru 要關。** 開著的話機器不會送出旋鈕資料，plugin 就跟不上面板。
- 建議 **pickup mode 關掉**。開著時，機器會擋掉從 MIDI 送來的值，直到對應的推桿掃過那個位置；換 preset 之後送的值可能進不去。
- 記下機器的 MIDI channel。機器收哪個 channel 是由 Bitwig 的 HW Instrument 決定的，在那裡設。

**接線**

- 介面的 MIDI out 接 MEGAfm 的 MIDI in：要控制機器一定要接。
- MEGAfm 的 MIDI out 接介面的 MIDI in：雙向同步需要。不接的話 plugin 還是能控制機器，但看不到機器的狀態。

**Bitwig 這邊**

1. 樂器軌放 **HW Instrument**。MIDI out 選 MEGAfm 的埠和 channel，Audio in 選機器的輸出。
2. **MEGAfm Controller** 放在 HW Instrument 前面（它的 Note FX 槽）。音符會原封不動通過 plugin。
3. Linux 上把 Bitwig 的 plug-in hosting mode 設成 **with Bitwig**；獨立程序的模式不管哪個 CLAP plugin 都會爆音。

## 2. 狀態列

最上面那行是一個色點加一句話。想知道現在的狀態，只要看這裡。

| 顯示 | 意思 | 怎麼做 |
|---|---|---|
| In sync with the MEGAfm（綠色） | 兩邊的值一樣 | 不用做事 |
| N values differ from the MEGAfm | plugin 和機器不一致 | 按 **Send to MEGAfm** 或 **Take from MEGAfm** |
| Not listening to the MEGAfm | 還沒選 MIDI In | 到 Connection 選（不選也能送） |
| No answer from the MEGAfm yet | 埠開了但機器沒回應 | 機器有開嗎？plugin 有放在對的 HW Instrument 前面嗎？按 **Check again** |
| The MEGAfm's knobs aren't coming through | 收得到 MIDI 但沒有旋鈕資料 | 把機器的 MIDI Thru 關掉 |
| MIDI In ... is unplugged | 介面不見了 | 插回去，會自己重連 |
| Couldn't open MIDI In ... | 別的程式佔著這個埠 | 關掉它，或重選一次 |
| Another MEGAfm Controller is listening | 兩個 instance 用同一個埠 | 一個埠只能一個在聽；兩個都還是能送 |
| Waiting to send ... | 機器擋掉了某個值 | 看第 9 節 |
| Sending ... as SysEx | 被擋的值正在用另一種方式送 | 等一下就好 |

滑鼠停在那句話上有更詳細的說明。

**Send to MEGAfm** 把所有值送一次（約一秒，音符不會被延遲）。**Take from MEGAfm** 把機器回報的值複製進 plugin，不送任何東西。

這兩個動作都不會自動發生：打開專案不會蓋掉機器上現在的聲音。

## 3. Operator

四個區塊照面板排：OP1、OP2 在上，OP3、OP4 在下，各有一個顏色。

每個區塊有面板上的八支推桿，順序也一樣（detune、mult.、level、ar、dr、sl、sr、rr），另外多兩支是面板上沒有推桿的設定：**rate sc**（rate scaling）和 **env**（包絡循環模式：Off、Forward、Ping Pong）。

| 動作 | 結果 |
|---|---|
| 拖或點推桿 | 設定值 |
| Shift 拖 | 微調 |
| 雙擊 | 回預設值 |
| 點推桿下面的數字 | 直接打字；Enter 套用，Esc 取消 |

推桿上可能出現的標記：

- **藍線和藍點**：Bitwig 正在調變它。
- **黃線、黃色標籤**：某個 scene 把它固定在另一個值（第 7 節）。
- **灰線**：在階梯式推桿上你的手的位置，或機器面板上那支推桿實際的位置（韌體取整之前）。
- **下面三個小方格**：硬體 LFO 的連結（第 6 節）。

## 4. Global 與 algorithm 圖

在左邊（視窗窄的時候在 operator 下面）：algorithm 圖，接著是 Algorithm、Feedback、Fat、Volume、Fine Tune、Glide、Note Priority、Voices、Octave。

圖是照面板印的樣子畫目前的 algorithm。訊號由上往下流到箭頭。**實心**方塊是聽得到的；**空心**方塊是去調變它下面或旁邊那個方塊。OP1 上的迴圈是 feedback，Feedback 大於 0 時變成琥珀色。方塊顏色跟 operator 一致。

它下面的**包絡圖**用真實時間畫出四個 operator 的包絡（由 ar、dr、sl、sr、rr、level 算出）。時間軸是對數刻度（10 ms、100 ms、1 s、10 s）。

- **held**：按著不放的音。曲線碰到底的地方，就是那個 operator 已經消失的時間，不管你鍵按多久。
- **released**：放開鍵之後，release 要花多久。

填色的是聽得到的 operator，形狀就是音量；只有線的是調變者，高度就是那一刻聲音有多亮。調變者掉得比被調變者快，聲音是「開頭亮、之後變悶」；調變者慢慢爬升，聲音是「越來越亮」。

時間是依 YM2612 的包絡速率算的，條件是低音、rate scaling 關閉。高音和 rate scaling 會讓包絡跑得更快，而且這些時間還沒有用碼表對過。圖的底部是 -60 dB。

MEGAfm 上 ar、dr、sr、rr 的數字越大越**慢**，sl 越大延音越高。兩個端點是特例：sr 31 完全不衰減；**ar 31 永遠不會打開**，所以 ar 推到最頂的 operator 是沒有聲音的。

調音有兩件事容易忽略：

- **Fine Tune 的範圍是一整個八度**，不是幾個 cents。0 是音高乘 1，255 是乘 2。這裡的預設是 147，這時 MUL x1、x2、x4、x8 都落在你彈的音的八度上（x8 剛好是同一個音）。
- **Octave 每一格是兩個八度。** 滑桿顯示的是你會聽到的結果（+0、+2、+4、+6 oct）。

## 5. MUL 矩陣與和弦

每列一個 operator，每欄一個倍數（0.5、1 到 15）。點一格，或沿著一列拖。它是四支 mult. 推桿的另一種看法，兩邊會互相跟著動。

右邊那欄 **vs MIDI note** 顯示每個 operator 相對你按的鍵是什麼音：

| 顯示 | 意思 |
|---|---|
| same note | 就是你彈的音 |
| -3 oct | 低三個八度 |
| +7 st | 高七個半音（五度） |
| +1 oct +1 st | 高一個八度再加一個半音 |
| same note +12c | 同一個音，偏高 12 cents |

綠色表示那個 operator 落在彈的音的八度上。剩餘偏差不到 5 cents 不顯示。Detune 不算在內。只有 algorithm 圖裡實心的方塊會以這個音高被聽到；調變別人的 operator，重要的是它跟被調變那個的比例。滑鼠停在讀數上，會告訴你 Fine Tune 設多少那個 operator 會落在八度上。

**和弦按鈕**（maj、maj7、7、add9、sus2、5、min、min-、sus4、dim）會把四個倍數設成和弦的音、把 Fine Tune 設成讓和弦的根音等於你彈的鍵、並切到 Algorithm 8（四個 operator 都聽得到）。之後按任何鍵都是那個和弦。這些和弦來自泛音列，所以三度比鋼琴略低，「7」的七音明顯偏低。「min-」和「sus4」會比按的鍵低一個八度。需要 15 以上倍數的和弦（小七、增三、六和弦）做不出來。

## 6. LFO、vibrato、arp 與硬體 LFO 連結

LFO 1 到 3、Vibrato、Arp 都是機器自己的；它們的每一列都是一般參數。

**連結**是叫機器的某個 LFO 在機器內部去動某個參數。連結用該 LFO 的顏色顯示：

- 每支 operator 推桿下面有三個方格，分別是 LFO 1、2、3。點一下連結或解除。
- LFO 區下面的 **LFO links** 那一列是其他所有目標（Algorithm、Feedback、Fat、各 LFO 的 rate 與 depth、arp、vibrato）。

連結不是 Bitwig 參數，不能自動化，但會跟專案和 scene 一起存。在機器面板上做的連結也會顯示在這裡（要有選 MIDI In）。在機器上長按連結鍵清掉整顆 LFO 的連結時，機器不會送出任何訊息，要按 Check again 才會更新。plugin 看不到 LFO 在機器裡面動的值。

從 plugin 改連結之後，機器上那三顆連結燈可能不會立刻變，要在機器上動一下該參數才會更新。連結本身已經生效。韌體只有在機器的 *MIDI Feedback* 設定開著時才會因為 MIDI 重畫那幾顆燈；開了之後，plugin 每送一個值，機器的數字顯示也會跟著跳，而且實測中機器在 Send to MEGAfm 整組送值時會漏掉一部分。建議維持關閉。

這跟 Bitwig 的 modulator 是兩回事：Bitwig 的 modulator 也可以掛在任何參數上，那是以一連串的值送給機器。

## 7. Scene

每個 instance 有八格，在狀態列下面那一行。

- 選一個數字，把聲音調好，按 **Store in N**。
- **Off** 讓所有值回到宿主（DAW）自己的參數，這時那一行會顯示「no scene: host parameters」。
- **Scene** 參數可以自動化，所以 clip 可以切換音色。

Scene 是蓋在 Bitwig 參數上面的一層，不是寫進去，所以切 scene 不會改到 Bitwig 參數本身。只會送出有差異的值。最後動的贏：你動一支推桿、自動化它、或在機器上轉它，那一個參數就離開 scene。被 scene 固定在另一個值的參數會標成黃色。

## 8. Connection

收在最下面的摺疊區，設一次就好。

| 設定 | 說明 |
|---|---|
| Out Ch | plugin 自己送出訊息的 channel。Bitwig 的 HW Instrument 會改寫它，所以通常不用管 |
| Firmware | 5.0 NRPN（預設）、5.2+ NRPN、5.3 echo fix、4.1 CC（未測） |
| Rate Lim、Interval | 送值的速度。預設值是安全的 |
| MIDI In | MEGAfm 的 MIDI out 進來的那個埠。第 2 節的功能都靠它 |
| MIDI Out | 只有第 9 節的 SysEx 路徑需要；不用就留 none |
| Follow panel | 開：在機器上轉旋鈕，plugin 跟著動，Bitwig 也能錄下來 |
| Check again | 問機器現在的值並比對。不會改任何東西 |

## 9. 被機器擋掉的值

韌體 5.0 到 5.2 會丟掉「跟機器自己上一次送出的訊息一樣」的輸入。你碰過面板之後，每個參數會有一個特定的值送不進去，直到面板再動一次。

plugin 會發現這件事，狀態列顯示 **Waiting to send ...** 加上參數名稱。接著會是下面其中一種：

1. 有傳統 CC 編號的參數，會立刻改走 CC 送出，你不會察覺。
2. 有選 **MIDI Out** 的話，會改用 SysEx 重送，過濾器不檢查 SysEx。（Linux 上 Bitwig 佔著同一個裝置時，這個埠開不起來。）
3. 其他情況：在 MEGAfm 上隨便轉一個旋鈕。機器的「上一次訊息」變了，等著的值就會送進去。

## 10. 疑難排解

**機器完全沒反應。** 檢查 HW Instrument 的 MIDI 埠和 channel，以及 plugin 是不是放在那個 HW Instrument 前面。

**音高不是我彈的鍵。** 看第 4 節：Fine Tune 設 147，聽得到的 operator 用 1、2、4、8 倍，或看第 5 節的讀數。

**在機器上換 preset 之後，有個值設不進去。** 多半是 pickup mode 開著，在機器上關掉。

**在機器上轉旋鈕，Bitwig 的 undo 被塞滿。** plugin 每跟一次就是一筆 undo。不需要的時候把 Follow panel 關掉。

**寫 log。** 建一個空檔案就會開始記錄；重現問題之後看 log：

```
mkdir -p ~/.cache/megafm-ctl && touch ~/.cache/megafm-ctl/enable-log
# log：~/.cache/megafm-ctl/megafm-ctl.log
```

把 `enable-log` 刪掉就停止記錄。
