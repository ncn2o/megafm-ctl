# MEGAfm Controller

A CLAP plugin that puts the [Twisted Electrons MEGAfm](https://twisted-electrons.com/product/megafm/)
inside Bitwig Studio: every sound parameter of the hardware becomes a Bitwig
parameter you can automate, modulate and save with the project, and the knobs
and faders on the unit move the plugin back.

It makes no sound of its own. It sits in front of Bitwig's HW Instrument
device and talks MIDI to the real synth.

> 中文操作說明：[docs/MANUAL.zh-TW.md](docs/MANUAL.zh-TW.md)

![The MEGAfm Controller editor: operator faders, algorithm and envelope drawings, MUL matrix](docs/screenshot.png)

## What it does

- **All 74 patch parameters** as host parameters: the four operators, globals,
  three LFOs, arp, vibrato. Automation and Bitwig modulators work on all of them.
- **Two-way sync.** With a MIDI input chosen, turning a control on the MEGAfm
  moves the plugin (and Bitwig can record it). One status line always says
  whether both sides hold the same values, and what to do if they do not.
- **Panel layout.** Operator faders are laid out like the unit, one colour per
  operator, with the current algorithm drawn the way the panel prints it.
- **MUL matrix.** The four frequency multipliers in one 4 x 16 grid, with each
  operator's pitch shown against the MIDI note you play ("same note",
  "-3 oct", "+7 st").
- **Chord buttons.** One click spells a major, minor, seventh... chord across
  the four operators and tunes its root to the key.
- **Scenes.** Up to eight stored sounds per instance, switchable by automation.
- **Hardware LFO links** shown and edited from the plugin.
- A send scheduler that never delays notes and never floods the unit.

## Requirements

- A MEGAfm (developed on a MKII) with firmware **5.0 or newer**. 5.0 is the
  main target; 5.2 and 5.3 have their own profile. A 4.1 CC profile exists but
  is untested.
- Bitwig Studio 6.1 on Linux or macOS. Other CLAP hosts may work; none has
  been tried.
- A MIDI interface wired both ways to the MEGAfm's DIN sockets. One way is
  enough for control; the return path is what makes sync possible.
- **MIDI Thru switched off on the MEGAfm.** With Thru on, the unit sends no
  knob data.

## Build and install

There are no prebuilt binaries; build on the machine you will use it on. A
bundle built on Linux does not load on macOS, or the other way round.

The command is the same on both systems:

```
cargo xtask bundle megafm-ctl --release
# -> target/bundled/MEGAfm Controller.clap
```

**macOS** needs [Rust](https://rustup.rs) (stable) and Apple's command line
tools (`xcode-select --install`). Nothing else. The bundle is built for the
Mac's own processor, and because you built it yourself macOS does not ask for
it to be signed.

**Linux** needs Rust (stable) and the X11, OpenGL and ALSA development
packages:

```
sudo apt install build-essential pkg-config libx11-dev libxcb1-dev libx11-xcb-dev \
     libxcursor-dev libgl1-mesa-dev libxcb-icccm4-dev libxcb-dri2-0-dev \
     libxcb-shape0-dev libxcb-xfixes0-dev libasound2-dev
```

Install by copying the bundle, with Bitwig closed:

| | |
|---|---|
| Linux | `~/.clap/` |
| macOS | `~/Library/Audio/Plug-Ins/CLAP/` (remove the old bundle first, then `cp -R`) |

On macOS:

```
rm -rf ~/Library/Audio/Plug-Ins/CLAP/"MEGAfm Controller.clap"
cp -R "target/bundled/MEGAfm Controller.clap" ~/Library/Audio/Plug-Ins/CLAP/
```

Never overwrite a bundle in place while Bitwig is running: the plugin host
crashes and Bitwig drops the plugin from its index.

## Quick start

1. Add a **HW Instrument** device on an instrument track and point its MIDI
   output at the MEGAfm and its audio input at the unit's outputs.
2. Put **MEGAfm Controller** in front of it (the Note FX slot of the HW
   Instrument works well).
3. Open the plugin, unfold **Connection** at the bottom and choose the
   **MIDI In** port the MEGAfm is wired to.
4. The status line at the top turns green: *In sync with the MEGAfm*. If it
   says values differ, press **Take from MEGAfm** to start from the unit's
   sound or **Send to MEGAfm** to start from the plugin's.

The [manual](docs/MANUAL.md) covers everything else.

## Repository layout

| | |
|---|---|
| `src/` | the plugin: parameters, send scheduler, MIDI in/out, scenes, editor |
| `crates/ym2612-core/` | parameter registry, NRPN and SysEx codecs, pitch and chord maths. No dependencies, no plugin types; shared with fmscope |
| `examples/` | `a02_verify` (send every value, read the unit back, compare) and `megafm_sim` (a stand-in unit for tests without hardware) |
| `tools/render_layout.py` | draws the editor to a PNG without a host |
| `ARCHITECTURE.md` | decisions and thread boundaries; read before changing structure |

```
cargo test
cargo clippy --all-targets
```

## Limits worth knowing

- The firmware up to 5.2 ignores a value that looks like the last message it
  sent itself. The plugin detects this, tells you, and has two ways round it;
  see "Values the unit refuses" in the manual.
- Device settings stored in the unit's EEPROM (MIDI channel, pickup mode and
  the like) are deliberately not plugin parameters.
- The plugin never writes the unit's preset slots.
- Pitch readouts rest on measurements of one unit.

## Thanks

Built on [nih-plug](https://github.com/robbert-vdh/nih-plug) and
[midir](https://github.com/Boddlnagg/midir). The MEGAfm firmware is
[open source](https://github.com/twistedelectrons/MEGAfm); its NRPN and SysEx
documents and source made this possible. This project is not affiliated with
Twisted Electrons.

## License

ISC, see [LICENSE](LICENSE).
