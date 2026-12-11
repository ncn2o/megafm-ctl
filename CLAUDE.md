# megafm-ctl — repo 接線

MEGAfm 控制整合 plugin。**SPEC.md**（v0.3）說 what；技術棧與平台決策**沿用 fmscope**，不在這裡重複。

- **Backlog（待辦的家）**：`BACKLOG.md`。可實作的待辦寫這裡。
- 硬體測試時 `touch ~/.cache/megafm-ctl/enable-log`（或設 `MEGAFM_CTL_LOG=1`），plugin 會寫 `~/.cache/megafm-ctl/megafm-ctl.log`（見 `src/log.rs`）；預設不寫。
  環境變數只有從帶著它的 shell 啟動 DAW 才會生效，從 Dock 開會靜默不記錄——所以優先用開關檔。

## 讀這些再動手

- `SPEC.md` §0（與 fmscope 的關係）、§3.1（nih-plug 的限制）、§9（process() 硬性規則）、§14（P0 要回答的問題）、§16（P0 spike 的範圍）。
- fmscope repo `~/Projects/claude-fmscope`（GitHub `ncn2o/fmscope`）的 `ARCHITECTURE.md`：決策表、thread 邊界、依賴 fork 的流程。本 repo 是 workspace（plugin + `crates/ym2612-core` + xtask）；**fmscope 以 git 依賴吃 `crates/ym2612-core`（跟 `main`）**，改 crate 要顧到它離線測試仍過、不引入依賴。跨 repo 的東西（fork pin、共用 crate）動了要在兩邊留紀錄。
- nih-plug pin 在 `ncn2o/nih-plug` fork，commit 與 fmscope 相同，`Cargo.toml` 的 `[patch]` 已設好。升 pin 兩邊要一起升。

## 現階段：P3 穩定化

P0–P2 已結案（`P0-REPORT.md`、`P1-REPORT.md`、`P2-REPORT.md`）。P3 = SPEC §2.2：連續 30 分鐘演奏 + 調變無卡音、生命週期測試、bundle、操作說明、Bitwig device preset。
P2 的尾巴與選項在 `P2-REPORT.md`「尾巴」；實機驗證狀態看 `BACKLOG.md`。
硬體事實表在 SPEC §14.1，先讀；決策表在 `ARCHITECTURE.md`（先讀再改結構）。

- `crates/ym2612-core`（registry、nrpn、dump、music）不碰 nih-plug 型別，零依賴；plugin 透過 `megafm_ctl::{registry, nrpn, dump, music}` re-export 使用。
- 排程器（`sched.rs`）是資料驅動的：改參數清單只改 `registry::PATCH` 與 `params.rs`，不碰 `process()`。
- A02 用 `examples/a02_verify.rs`（送值 → NRPN 10 要 dump → 比對），Linux 上可對 `examples/megafm_sim.rs` 跑；實機用法見該檔頂端。
- 裝置設定類 NRPN（200–209、112–114）寫 EEPROM，**不做成 plugin 參數**（ARCHITECTURE 決策 7）。
- 韌體 5.0 為主 profile；4.1 CC 路徑只做不測（決策 8）。

## Build / test

```
cargo test
cargo clippy --all-targets
cargo xtask bundle megafm-ctl --release      # → target/bundled/MEGAfm Controller.clap
```

Linux 需要 X11/GL 的 -dev 套件，清單見 fmscope `ARCHITECTURE.md`「Build (Linux)」。macOS 安裝路徑見同檔「Build (macOS)」。

## 硬性規則

- process() 只做 SPEC §9 允許的四件事；`assert_process_allocs` 已開。所有送出走 `sched.rs` 的預算佇列，不得繞過。
- Codec / Registry 不碰 nih-plug 型別，離線 `cargo test` 要能跑。
- 不自動對硬體送整組快照、不寫硬體 preset 槽、不預設開啟所有 MIDI IN（SPEC §5.2）。
