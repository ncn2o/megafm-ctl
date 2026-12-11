# megafm-ctl — Architecture & Decisions

Companion to SPEC.md. SPEC says *what*; this file records *how* and *why*,
so nobody (human or agent) changes the structure without seeing the reasoning.
Anything here that contradicts SPEC.md is a bug in this file. P0 evidence
lives in P0-REPORT.md and is cited by question number.

## Decisions (P1 kickoff, 2026-09-09)

| # | Decision | Rationale |
|---|---|---|
| 1 | `ym2612-core` lives in **this** repo (`crates/ym2612-core`: registry, NRPN + SysEx dump codecs, music maths) and fmscope consumes it as a git dependency on `main` (its decision 11, 2026-09-10); fmscope's `analysis/music.rs` is gone. No monorepo | Extracting here first keeps the Mac test clone and `cargo xtask bundle megafm-ctl` unchanged while P1's last exit condition (A02) runs. The crate has no dependencies and no nih-plug types, so moving it into fmscope's workspace later is a directory move plus one path dependency. Originally deferred through P1 because ~40 shared lines did not justify a two-repo re-pin. |
| 2 | SPEC §3.1 (a)/(b) → **(b)-lite in P2**; P1 ships one-way | P0 Q8: nih-plug's param→host path is already thread-safe (`GuiContext: Send + Sync`, lock-free queue + `request_flush`); the fork only needs to hand the plugin that context at activate. P1's exit criteria (A01–A04, A08) do not need write-back. |
| 3 | The scheduler is data-driven: `registry::PATCH` is a `&'static [ParamDef]`, bound at `initialize()` to `ParamPtr`s via `Params::param_map()` | 74 patch parameters. One table row per parameter (id, NRPN, steps, shift, legacy CC) beats 72 hand-written `if changed { send }` blocks, and a unit test enforces registry ⇔ params consistency. `ParamPtr::modulated_plain_value()` is the Effective value (SPEC §8). |
| 4 | Stepped parameters are `IntParam`s whose range **is the step count** (MUL 0–15, algorithm 0–7, …); the raw 8-bit wire value is `step << shift` | SPEC §7 "UI 邏輯值與原始傳輸值分離". P0 Q9 proved the firmware quantizes with `raw >> fmShifts[n]`; sending the bucket's lowest raw reproduces exactly what was heard (16 → reg 1). Modulating an `IntParam` yields integer steps, so **quantize-before-send is inherent**: MUL modulation costs at most 16 distinct sends per sweep, not 256 (P0 A04). |
| 5 | Every send goes through a budgeted, coalescing queue: global token bucket (default 120 tx/s, burst 4/block) + per-parameter minimum interval (default 20 ms), round-robin among dirty parameters, newest value wins | P0 A04: Bitwig's sample-accurate modulation splits blocks to ~750 process()/s while DIN takes ~260 NRPN/s; unbudgeted sending delayed notes by seconds. 120 tx/s leaves >50 % of the wire for notes/CCs from the host. Numbers are parameters (non-automatable) until A04 gives measured safe values. |
| 6 | Notes and every other host event pass straight through, ahead of nothing and behind nothing we generate; our CCs are emitted at sample 0 of the (sub-)block **before** the pass-through | CLAP requires time-ordered output (P0: 12 validator failures when this was wrong). Notes never wait on our queue inside the plugin; the budget in #5 keeps the downstream (CoreMIDI/UCX/MEGAfm serial) queue from building, which is where P0's lag lived. |
| 7 | Device settings (NRPN 200–209, LFO velocity/mod-wheel/aftertouch 112–114, MIDI Feedback 11, LFO link 1000–1002, arp step 304, program change 20, dump 10) are **not** plugin parameters in P1 | 200–207 and 112–114 write EEPROM in firmware (`EEPROM.update`) — automating them would wear the chip. 208 (voice mode) and 209 (octave offset) do **not** (v5.0 `nrpn.cpp`: RAM only, checked 2026-09-09); they stay plugin parameters, but 208 calls `resetVoices()` on every write, so it must not be automatable. Links/steps/commands are P2 features (read/apply, matrix UI). The registry lists them with `Verified::Excluded` so the table is still the complete protocol map. |
| 8 | Firmware profile is a persisted, non-automatable parameter: `Fw50Nrpn` (default) or `Fw41Cc`; the 4.1 path sends CC `pot_id` with `raw >> 1` for the 46 parameters that have one and skips the rest | P0 Q2: the unit runs 5.0; 4.1 is the shipped rollback. Sending NRPN to 4.1 corrupts arp rate / OP4 level, so the profile must be explicit, never sniffed. Revised 2026-09-09: firmware 5.0 accepts the CC path too (CC 21 = 0/50/96 all landed), and it is not subject to the echo filter, so the same path doubles as the fallback for values NRPN cannot deliver (decision 16). |
| 9 | MIDI channel parameter range is 1–15 | P0 §5.2.2: channel 16 is the firmware's tool-mode channel; two `CC 19 = 82` there flips the unit into a mode that writes EEPROM until power-cycle. |
| 10 | Parameter IDs come from nih-plug's `#[nested(array)]` suffixing: `op_mul_1 … op_mul_4`, `lfo_rate_1 … _3`; global ones are plain (`algorithm`) | SPEC §7 asks for stable IDs, not a specific spelling. The derive's scheme is stable as long as field names don't change; the registry test pins every id. |
| 11 | Hardware panel moves are **not** read back in P1; the UI states this in the status area; the spike's midir input stays in the tree only as a "received NRPN" counter for diagnostics | SPEC §2.2 P1 exit condition: "硬體手動操作後軟體不同步,明示此限制". The diagnostic counter answers the P0-found trap "MIDI Thru on → no NRPN from the panel" (P0 Q3). |
| 12 | The P0 file logger is kept but only active when `MEGAFM_CTL_LOG` is set **or `~/.cache/megafm-ctl/enable-log` exists** | Useful for hardware sessions, wrong as a default (every instance appends to `~/.cache`). Never called from the audio thread. A plugin host inherits the environment of whatever launched it, so a Dock launch of the DAW silently logs nothing — two hardware sessions were lost that way on 2026-09-09, hence the marker file, which needs no environment. |
| 13 | State: host-persisted parameters + `EguiState`. No JSON snapshot in P1 | SPEC §10's snapshot file is the fmscope bridge (SPEC §0) and arrives with P2 read/apply. Param IDs are the schema; a future migration hooks on `Params` deserialization. |
| 14 | SPEC §3.1: **(b)-lite** — the fork (`ncn2o/nih-plug` `fmscope` branch, commit `4fad0ba`) adds `InitContext::gui_context()`; `initialize()` keeps the context in `Shared`, and follow mode applies panel reports through it from the midir thread when no editor window is open (`Shared::apply_report`, shared with the editor's frame loop). Implemented 2026-09-10; both repos pin `4fad0bae458c07e0ffb984a51a7667ddfdf8497c` | P0-REPORT Q8: `GuiContext` is already `Send + Sync`, `raw_set_parameter_normalized` is a lock-free queue + `request_flush`, and the events go out on the next `process()`/`flush` regardless of the editor. The only gap is who holds the context; a 20–40 line wrapper change closes it. (a) would leave P2's A05/A06 half-working. Decided 2026-09-09. |
| 16 | Values the unit's echo filter refuses: `process()` tracks the refused data LSB from the last `CC 38` seen on the diagnostic MIDI In (start-up guess 0), sends a colliding raw as the parameter's legacy CC when it has one (CC 99 first when that CC is 38), and marks the slot `undelivered` when it has none and the unit is not known to hold the value; the editor lists those | Firmware 5.0 drops any incoming CC equal to the last CC it sent (`midi.cpp` handleControlChange), which is always `CC 38 = low 7 bits` of the panel's last NRPN. Measured 2026-09-10: 0 refused then 128 refused; after the panel left 109, 0 went through and 109 was refused. No NRPN-side encoding escapes it. A firmware fix is one line. |
| 17 | P2 read path, manual first: the GUI's "Read from hardware" sets a flag, `process()` sends one `NRPN 10` transaction (value ≠ 0 and ≠ refused LSB), the midir thread reassembles the SysEx, parses it (`ym2612_core::dump`) and publishes the 74 slots + a generation counter to `Shared`; "Load into plugin" writes them through the raw `ParamSetter` path on the GUI thread | Parsing on the midir thread keeps `process()` allocation-free; the GUI thread is the only place nih-plug lets us set host parameters, which is exactly where a manual load happens. The (b)-lite fork (decision 14) is needed only for GUI-closed writes (A05/A06), not for this. Dump values also refresh `delivered[]`, so the undelivered list is grounded in what the unit reported. |
| 18 | Follow mode (SPEC §8.1), **on by default since 2026-10-17** (`follow`, persisted, not automatable; was off — the user's own confusion, "the plugin does not follow the hardware", showed the default was wrong once the echo was fixed in `0cfc7dd`). GUI-open path plus the (b)-lite closed path (decision 14): the midir thread publishes every value the unit reports (panel NRPN or dump entry) and flags the slot; `process()` puts a flagged slot on **hold** (nothing sent for it, 2 s max); the editor writes the value into Base through the host edit gesture (begin/set/end, so Bitwig can record it — A06), skips slots under modulation, and **releases** the slot, which sets the scheduler's last-sent to that value so it does not echo back. Off: flags are drained and ignored — the plugin neither follows nor fights the panel | The scheduler compares Effective to last-sent; without the hold the old Base would be sent back in the ≤ 33 ms before the GUI writes the new one and the knob would fight the plugin. If the GUI never writes (window closed) the hold expires without touching last-sent, so nothing is sent and Base stays — exactly SPEC §8.1's "GUI 關閉時只更新 Last Reported". GUI-closed host notification is the (b)-lite fork (decision 14). After Apply the editor requests a dump once the queue drains, so the differ line verifies the Apply (A09). |
| 19 | MIDI In is a persisted preference `{id, name}` (`#[persist = "midi-in"]`), not a host parameter; chosen from a combo box; the background thread opens it by midir id, then by exact name, never by list index or by guessing the only port; `process()` schedules a hotplug poll every 2 s (first block included) that reopens a missing preferred port and drops a vanished one; the poll also publishes the port list for the GUI | SPEC §5.2.1/§5.2.2 and A12/A13: an index is not stable across interface changes, so a saved project would open the wrong port; a name alone collides on multi-port interfaces ("USB MIDI Device Port 1/2"). The GUI thread never creates a MIDI client. The old `midi_in` index parameter is gone (state: unknown parameter ids are ignored on load; the preference starts empty). |
| 20 | One receiving Controller per MIDI In port, across processes: a lock file per port under `~/.cache/megafm-ctl/locks/` holding `pid:instance`; a second instance that finds a live holder does not open the port and shows "used by another Controller instance", and the 2 s poll retries; a stale lock (holder process gone) is taken over; the file is removed on close only if still ours | SPEC §5.2.3 / A11: Bitwig may put instances in different processes, so a process-local singleton is not enough. Sending is not restricted — every instance goes through its own HW Instrument. Liveness is `kill(pid, 0)`; two instances in one process differ by the per-process counter. |
| 21 | The `channel` parameter is "Out Channel": the channel of the plugin's own CC/NRPN events, which Bitwig's HW Instrument re-channels anyway (measured 2026-09-10: plugin ch 13, unit ch 7, all fine); MIDI In decoding ignores channels | It stays because a host that passes channels through would need it, and decision 9 (never 16) still applies. Renamed, not removed, so saved projects keep their value. |
| 23 | Two automatic steps (2026-11-06), each limited to what the user already asked for: (a) when the diagnostic MIDI In sees a panel `CC 38` that moves the refused data LSB, `process()` calls `Scheduler::resend` for every `undelivered` slot (current Effective, same budget); (b) when MIDI In goes from closed to open, one **quiet** dump is requested (`follow` on by default is decision 18, 2026-10-17). A quiet dump (`Shared::quiet_read`, also used for the post-Apply verify) updates `hw_patch` / `delivered` / the differ line but never Base; only a click on Read is a loud dump that follow applies | The user wants the plugin to be unnoticeable. (a) resends only refused values, never a snapshot (SPEC §5.2.2). (b) only reads. Without the quiet flag, (b) + follow-on would load the unit's patch over the project on every open, and the post-Apply verify with follow on wrote the unit's old value of each refused slot back into Base. Link writes are not resent by (a) yet. |
| 24 | The editor's top row is one **headline** (`editor::headline`, pure, tested): a coloured dot and one sentence for the state that most needs the user — refused values, MIDI In problems, sending, no answer / MIDI Thru suspected, N values differ, in sync — with the why in its tooltip. Two buttons say the direction: **Send to MEGAfm** (was Apply) and **Take from MEGAfm** (was Load; uses the last values the unit reported). Read is gone; "Check again" under Connection is a quiet read. Diagnostic counters live on one dim line under Connection. The differ count skips slots under Bitwig modulation | 2026-11-06: the user could not tell which state each line meant. Three similar verbs (Apply / Read / Load) hid the only real choice, which side wins. With decision 23 every requested read is quiet, so only unsolicited dumps (a preset change on the unit) are followed. |
| 22 | Hardware LFO links (NRPN 1000–1002) are a `#[persist = "lfo-links"]` table (`params::LfoLinks`, one bit per firmware pot), edited from the matrix UI and **replaced by every dump**; writes queue in `sched` (`request_link`, same token bucket and round-robin as the 74 slots, newest request per cell wins). Apply does **not** send links, nothing is sent on load. | Decision 7 keeps them off the host parameter list. Links live in RAM only (v5.0 `nrpn.cpp`), so writing them is safe, but a project's saved table is not proof of what the unit holds — the dump is. A link value (≤ 101) has no legacy CC: refused (data LSB = `refused_lsb`) or on the 4.1 profile it is skipped and listed as not delivered until the next dump. |
| 15 | `volume` is 128 steps (`shift 1`) and `glide` 16 steps (`shift 4`), not raw 0–255 | v5.0 source: `vol = 128 - (raw >> 1)`, `glide = data >> 4`; the dump returns `(128 - vol) << 1` and `glide << 4`. Raw ranges would make `a02_verify` report a mismatch on every odd value. Changes those two parameters' host ranges (2026-09-09, before any real project exists). |
| 25 | **Scenes** (2026-11-08, `src/scene.rs`, pure, tested): up to 8 stored sets of the 74 patch values (`#[persist = "scenes"]`, plain values keyed by registry id; mirrored into `Shared::scene_vals` for the audio thread), recalled by the automatable `scene` parameter (0 = Off). A scene is a **layer over the host parameters**, not a write into them: on a change, every slot the scene holds takes its value and the scheduler sends only what differs. **Last touched wins**: a slot leaves the scene when its host Base changes (automation, GUI edit, Follow), when the panel reports it (Follow on), on Take from MEGAfm, or on Off. An empty scene changes nothing (select it, then Store copies the current sound). Voice Mode, Octave Offset and Fine Tune are included (user, 2026-11-08: a Voice Mode change releases sounding notes, `resetVoices()`; place it between phrases). Reopening a project saved on a scene puts it in force without sending (SPEC §10). **Hardware LFO links** (2026-11-10, user): Store also saves the link table (`Scenes::links`); links are not host parameters (decision 22), so there is no layer — on a switch `process()` posts `Task::SceneLinks`, and the background thread sets the plugin's table to the scene's, queueing only the cells that change (`scene::links_for_switch`, `Shared::apply_scene_links`). Entering a scene from Off saves the current table as `base_links`; Off restores it. A scene stored without links (before this) leaves them alone. Every switch is logged (`scene n: k values change: id a→b, …`; `scene n: k LFO links change`). **Bitwig modulation goes on top of the scene** (2026-11-10, user: a scene is the sound's base state, variation comes on top): the layer watches Base, not Effective, so a modulator does not take a slot out of its scene; the value sent is the scene value plus the host's modulation offset in normalized units, clamped (`lib.rs` `scene_with_modulation`). Before, an LFO released a held slot within one block. Bitwig draws the modulation range around the slider, not around the scene value. The GUI marks only rows where the held value differs from the slider's Base: yellow edge bar, the row name reads `Name = value` in yellow, and a yellow tick sits on the bar at that value (2026-11-10: a stored scene holds all 74 slots, so marking every held row lit up the whole panel) (2026-11-10: the slider itself cannot follow, see decision 26); the differ count compares against the held value | The user wants to change many values from one automation lane inside one preset. A preset change on the unit cuts every voice, stops MIDI reception during `loadPreset()` and costs ~0.3 s; a scene only sends the differing values (≈ 10 values in under 0.1 s at 120 tx/s). Writing the scene into the host parameters would be one Bitwig undo entry per value and would record as automation (the Follow problem, `docs/proposal-preset-library.md`). Not SPEC §5.2's "no automatic whole-snapshot send": that rule is about reconnecting; a scene is sent because the user drew or clicked it. Known gap: storing a scene changes only plugin state, so Bitwig may not mark the project modified; save explicitly. |
| 26 | **Follow merges gestures** (2026-11-10, `Shared::apply_report` / `close_gestures`): a panel report begins a host gesture on its slot only if none is open, sets the value, and leaves it open; all open gestures end together once no report has arrived for `GESTURE_IDLE_MS` (500 ms). Ended by the GUI frame (editor open) or by a `Task::CloseGestures` that `process()` posts when `gestures_due()` (editor closed); forced on deactivate and before Take from MEGAfm. Take from MEGAfm begins and sets every slot before ending any | One Bitwig undo entry per knob step buried the user's own edits. The plugin-owned patch with `rescan(VALUES)` instead of gestures (proposal D) was tested 2026-11-10 on branch `exp/rescan`: Bitwig records a rescan as an undo entry too, and marks the project modified, so it gains nothing; plugin-side undo (proposal C) dropped. Merging is the remaining lever: one knob turn = one entry. Two knobs moved within 0.5 s of each other merge into one entry, accepted as one action. Unverified: whether Bitwig makes one entry of many parameters whose gestures overlap (preset change, Take) |
| 27 | **Refused values are resent as SysEx `91`** (2026-11-11, `src/sysex_out.rs`, `process()`): when a patch slot is `undelivered` (refused data LSB, no legacy CC), the 5.0 profile is on and MIDI In is open, `process()` asks for a quiet dump, takes the arp from it (`Shared::hw_arp`, stored by `on_dump`), sends one `91` message with the arp and only the refused slots (`last_sent` values), waits 30 ms, asks for a second quiet dump and checks the sent slots are no longer undelivered. Landed → next attempt may start 0.25 s later; not landed or no dump within 1.5 s → pause 10 s, reset when the panel moves the refused LSB. Headline: "Sending X as SysEx" while it runs; on failure the old "Waiting to send … turn any knob" plus a tooltip asking whether the host passes SysEx. The plugin's `SysExMessage` is `Sx` (inline `[u8; 335]`, no allocation). LFO links are not included | Measured 2026-11-11 (proposal §3 experiment 1): `91` goes through `handleNRPN()` without the CC echo filter, a refused Fine Tune landed, and so did a one-entry message. `91` always rewrites the arp sequence, so the arp must come from a dump taken right before, not from an old one (a panel arp edit would be lost). Only refused slots are sent, never the device settings 200–208 (decision 7). **Bitwig 6.1 (Linux, 2026-11-11) does not forward the plugin's CLAP SysEx through the HW Instrument**: every check dump still showed the old value, so through the host this path is inert. After a miss, only a panel move starts a new attempt (no timer retry). A direct MIDI Out for SysEx is pending a decision. Links are left out because a dump replaces the plugin's link table with the unit's (`report_links`), so the fetch dump would erase the target. |
| 28 | **Direct MIDI Out for SysEx only** (2026-11-11, `src/midi_out.rs`, persist `midi-out`, Connection → "MIDI Out"): the user picks the interface port the MEGAfm is cabled to. When it is open, the `91` resend of decision 27 writes the message into `Shared::sx_buf` and posts `Task::SendSysEx`; the background thread sends it with midir. Without it the message goes to the host as before. Opened by `Task::ConnectOut` and the 2 s `Poll` (hotplug as MIDI In), closed on deactivate. No cross-process lock. The check dump waits 100 ms (was 30) because the message now leaves on another thread than the dump request | Bitwig 6.1 drops plugin SysEx (decision 27). User decision 2026-11-11 (SPEC §5 "MIDI OUT ownership"): the Controller may write to the MEGAfm directly, **SysEx only**; notes, CCs and clock stay with the host, so nothing is sent twice. ALSA sequencer and CoreMIDI merge writers per event; a host CC landing inside a SysEx would spoil that one message, which the check dump catches. The same port will carry preset-library recalls (proposal A). **Linux + Bitwig (2026-11-11): cannot open** — Bitwig holds the raw MIDI device for writing, so no sequencer subscription to it is possible (BACKLOG). |
| 29 | **Two more firmware profiles** (2026-11-11, `Profile::{Fw52Nrpn, Fw53Echo}`, stable ids `fw52_nrpn` / `fw53_echo`): `5.2+ NRPN` behaves as 5.0 except that CC 7 is no CC fallback (`Profile::legacy_cc`); `5.3 echo fix` (our echo-window patch, `docs/firmware-eval-2026-11-11.md`) also drops the refusal prediction (`refused_lsb` treated as −1), so nothing is skipped, sent as CC instead, or resent as SysEx | Official 5.2 ignores CC 7, so a refused volume would be "delivered" as a CC the unit throws away. With the echo-window patch nothing is refused, and keeping the 5.0 prediction would *skip* values that would land. The firmware cannot be sniffed (no version in the dump), so the user picks, as with decision 8. 5.1 needs no profile of its own: its OP2/OP3 envelope fix keeps the public NRPN numbers. |

## Thread boundaries

```
 host audio thread                              nih-plug bg thread        midir thread (P2)
 ┌──────────────────────────────────────┐       ┌──────────────────┐     ┌──────────────┐
 │ process()                            │       │ OpenPort tasks   │     │ rx → SPSC    │
 │  1. sched.tick(): Effective → raw,   │       └──────────────────┘     └──────┬───────┘
 │     coalesce, budget → send CC/NRPN  │◀── atomics (apply-all request) ──┐    │
 │  2. host events pass through 1:1     │──▶ atomics (last_sent, tx count) │    │
 │  3. drain SPSC → counters only (P1)  │◀─────────────────────────────────┼────┘
 └──────────────────────────────────────┘                                  │
                                            host GUI thread (egui, 30 fps) │
                                            ┌──────────────────────────────┴──┐
                                            │ ParamSlider → ParamSetter (Base) │
                                            │ reads shared atomics for status  │
                                            │ "Apply to hardware" → request    │
                                            └─────────────────────────────────┘
```

process() does exactly the SPEC §9 four things. `assert_process_allocs` is
on. The scheduler's slot table is allocated in `initialize()`; `tick()` never
allocates, locks or logs.

Since P2 (decision 17) the midir thread also reassembles SysEx and parses
`5C` dumps into `Shared::hw_patch` (allocation is fine there); `process()`
only raises the request. The GUI thread reads the snapshot and, on "Load",
sets parameters through `ParamSetter`.

## Module map

```
src/
  lib.rs        Plugin struct, process(), initialize() (binds registry → ParamPtr), editor(), nih_export_clap!
  params.rs     MegafmParams: ops: [OpParams; 4], lfos: [LfoParams; 3], global, arp, vibrato, connection; EguiState
  registry.rs   ParamDef table (pure): id, name, NRPN, legacy CC, kind (Stepped/Raw/Enum), default, Verified flag;
                to_raw()/from_raw(); MUL → factor/cents; detune labels. No nih-plug types.
  nrpn.rs       NRPN encode/decode (P0), legacy CC constants. No nih-plug types.
  sched.rs      Scheduler: slots, token bucket, per-param interval, round-robin, apply-all. Pure over a
                `ValueSource` trait so tests drive it without nih-plug.
  shared.rs     audio ↔ GUI atomics: per-slot last_sent, tx counters, apply request, rx counters
  midi_in.rs    midir input (P0), diagnostics only in P1
  log.rs        env-gated file logger (P0 p0log)
  editor/       egui: operators grid, globals, LFOs, arp/vibrato, connection + status
tests/
  nrpn_fixture.rs   2026-09-07 panel capture (P0)
  registry.rs       every registry id exists in MegafmParams and vice versa; ranges match steps
```

## Send path, precisely

For each slot every block: `plain = ptr.modulated_plain_value() as i32`
(already an integer step for `IntParam`, variant index for `EnumParam`, 0/1 for
`BoolParam`) → `raw = def.to_raw(plain)` (`step << shift`, or the plain value
for `Raw`/`Enum` kinds) → if `raw != last_sent` mark pending (overwriting any
older pending value). Then spend tokens: round-robin from the last cursor,
skipping slots whose `next_ok` is in the future; emit `nrpn::encode(def.nrpn,
raw)` as four `MidiCC` events at timing 0 (or one CC for the 4.1 profile);
`last_sent = raw`, `next_ok = now + min_interval`. Tokens accrue at
`rate × block_len / sample_rate`, capped at `burst`.

"Apply to hardware" sets every slot pending with its current raw and clears
`last_sent`, so the whole patch streams out within the budget (74 params at
120 tx/s ≈ 0.6 s) without touching notes.

## Build / test

```
cargo test
cargo clippy --all-targets
cargo xtask bundle megafm-ctl --release      # → target/bundled/MEGAfm Controller.clap
```

Cross-repo dependencies: the nih-plug fork sha in the three `[patch]` lines
must equal fmscope's (bump together; procedure in fmscope's ARCHITECTURE
"Dependency fork"), and fmscope pulls `crates/ym2612-core` from this repo's
`main` — a change to the crate reaches it on its next `cargo update -p
ym2612-core`.

Linux: see fmscope ARCHITECTURE.md "Build (Linux)" for the X11/GL packages.
macOS: **quit Bitwig first, and remove the target before copying** — never overwrite
the bundle in place:

```
rm -rf ~/Library/Audio/Plug-Ins/CLAP/"MEGAfm Controller.clap"
cp -R "target/bundled/MEGAfm Controller.clap" ~/Library/Audio/Plug-Ins/CLAP/
```

`cp -R` onto an existing bundle rewrites the same inode. If Bitwig has that
Mach-O mapped (it keeps the old dylib mapped until the device is removed and
re-added, and its indexer re-reads bundles whose mtime changed), the plugin
host crashes inside dyld's `MachOFile::compatibleSlice`, Bitwig records the
plugin as unreadable, and it disappears from the browser — the UI's Rescan
cannot recover it. Removing the target first gives the copy a new inode, so
mapped processes keep the old one and nothing is read half-written.
Recovery, if it already happened: quit Bitwig, delete
`~/Library/Application Support/Bitwig/Bitwig Studio/index/<hash>-clap-arm64.index`
and the matching `-state/`, then relaunch. Diagnosed 2026-09-09; see BACKLOG
and the crash report (kept out of the public repository: it carries device identifiers).
