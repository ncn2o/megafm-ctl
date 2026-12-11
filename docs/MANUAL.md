# MEGAfm Controller manual

中文版：[MANUAL.zh-TW.md](MANUAL.zh-TW.md)

## 1. Before you start

**On the MEGAfm**

- Firmware 5.0 or newer.
- **MIDI Thru off.** With Thru on the unit sends no knob data, and the plugin
  cannot follow the panel.
- **Pickup mode off** is recommended. With it on, the unit drops a value sent
  over MIDI until the matching fader has been moved past it, so values sent
  right after a preset change may not arrive.
- Note the unit's MIDI channel. Bitwig's HW Instrument decides the channel the
  unit receives on; set it there.

**Wiring**

- Interface MIDI out to MEGAfm MIDI in: needed for anything to work.
- MEGAfm MIDI out to interface MIDI in: needed for two-way sync. Without it
  the plugin still controls the unit but cannot see it.

**In Bitwig**

1. Instrument track, **HW Instrument** device. MIDI out: the port and channel
   of the MEGAfm. Audio in: the unit's outputs.
2. **MEGAfm Controller** in front of the HW Instrument (its Note FX slot).
   Notes pass through the plugin untouched.
3. On Linux set Bitwig's plug-in hosting mode to **with Bitwig**; the separate
   process modes cause audio dropouts with any CLAP plugin.

## 2. The status line

The top row is one coloured dot and one sentence. It is the only place you
need to look to know the state of things.

| It says | Meaning | What to do |
|---|---|---|
| In sync with the MEGAfm (green) | Both sides hold the same values | Nothing |
| N values differ from the MEGAfm | The plugin and the unit disagree | **Send to MEGAfm** or **Take from MEGAfm** |
| Not listening to the MEGAfm | No MIDI In chosen | Choose it under Connection (sending works regardless) |
| No answer from the MEGAfm yet | The port is open but the unit has not replied | Is it on? Is the plugin in front of the right HW Instrument? Press **Check again** |
| The MEGAfm's knobs aren't coming through | MIDI arrives but no knob data | Turn MIDI Thru off on the unit |
| MIDI In ... is unplugged | The interface went away | Plug it back; it reconnects by itself |
| Couldn't open MIDI In ... | Another program holds the port | Close it or choose again |
| Another MEGAfm Controller is listening | Two instances on one port | Only one can listen per port; sending still works from both |
| Waiting to send ... | The unit refused a value | See section 9 |
| Sending ... as SysEx | A refused value is being sent another way | Wait a moment |

Hover the sentence for more detail.

**Send to MEGAfm** sends every value once (about a second; notes are not
delayed). **Take from MEGAfm** copies the unit's reported values into the
plugin and sends nothing.

Neither is ever done automatically: opening a project does not overwrite the
sound on the unit.

## 3. Operators

Four blocks arranged like the panel: operators 1 and 2 above, 3 and 4 below,
each in its own colour.

Each block has the eight panel faders in panel order (detune, mult., level,
ar, dr, sl, sr, rr) and two more for settings the unit has no fader for:
**rate sc** (rate scaling) and **env** (envelope loop mode: Off, Forward,
Ping Pong).

| Action | Result |
|---|---|
| Drag or click the fader | Set the value |
| Shift-drag | Fine adjustment |
| Double-click | Back to the default |
| Click the number under the fader | Type a value; Enter applies, Escape cancels |

Marks you may see on a fader:

- **Blue line and dot**: Bitwig is modulating it.
- **Yellow line, yellow label**: a scene holds it at another value (section 7).
- **Grey line**: where your hand is on a stepped fader, or where the panel
  fader on the unit really is, before the firmware rounds it to a step.
- **Three small squares underneath**: hardware LFO links (section 6).

## 4. Global and the algorithm drawing

On the left (below the operators in a narrow window): the algorithm drawing,
then Algorithm, Feedback, Fat, Volume, Fine Tune, Glide, Note Priority,
Voices and Octave.

The drawing shows the current algorithm as the panel prints it. Signal flows
downwards to the arrow. **Filled** boxes are heard; **outlined** boxes
modulate the box below or beside them. The loop on operator 1 is feedback and
turns amber when Feedback is above zero. Box colours match the operators.

Under it, the **envelope drawing** shows the four operators' envelopes in
real time, computed from ar, dr, sl, sr, rr and level. The time axis is
logarithmic (10 ms, 100 ms, 1 s, 10 s).

- **held**: a note kept down. Where a curve reaches the bottom, that operator
  has faded out, however long you keep the key down.
- **released**: how long the release takes once the key is let go.

Filled shapes are the operators you hear: their shape is the volume. Lines
alone are modulators: their height is how bright the sound is at that moment.
A modulator that falls faster than its carrier gives a bright start that
mellows; one that rises slowly gives a sound that opens up.

The times come from the YM2612's envelope rates for a low note with rate
scaling off. Higher notes and rate scaling run faster, and the times have not
been checked against a stopwatch. The bottom of the drawing is 60 dB down.

On the MEGAfm a higher ar, dr, sr or rr is **slower** and a higher sl is a
higher sustain. The two ends are special: sr 31 never fades, and **ar 31
never opens**, so an operator with ar at the very top is silent.

Two things about tuning that are easy to miss:

- **Fine Tune covers a whole octave**, not a few cents. 0 multiplies the pitch
  by 1, 255 by 2. The default here is 147, which puts MUL x1, x2, x4 and x8 on
  octaves of the note you play (x8 exactly on it).
- **Each Octave step is two octaves.** The slider shows what you will hear
  (+0, +2, +4, +6 oct).

## 5. MUL matrix and chords

One row per operator, one column per multiplier (0.5, 1 to 15). Click a cell
or drag along a row. It is another view of the four mult. faders; both follow
each other.

The column on the right, **vs MIDI note**, says where each operator sounds
against the key you press:

| Readout | Meaning |
|---|---|
| same note | The pitch you played |
| -3 oct | Three octaves below |
| +7 st | Seven semitones (a fifth) above |
| +1 oct +1 st | An octave and a semitone above |
| same note +12c | The same note, 12 cents sharp |

Green means the operator is on an octave of the played note. Leftovers under
5 cents are not shown. Detune is not counted. Only filled boxes in the
algorithm drawing are heard at that pitch; for a modulating operator what
matters is its ratio to the operator it modulates. Hover the readout to see
which Fine Tune would put that operator on an octave.

**Chord buttons** (maj, maj7, 7, add9, sus2, 5, min, min-, sus4, dim) set the
four multipliers to the notes of a chord, set Fine Tune so that the chord's
root is the key you play, and switch to Algorithm 8, where all four operators
are heard. Every key then plays that chord. The chords come from the harmonic
series, so thirds are a little lower than on a piano and the seventh in "7" is
noticeably flat. "min-" and "sus4" sound an octave below the key. Chords that
would need multipliers above 15 (minor seventh, augmented, sixth) are not
available.

## 6. LFOs, vibrato, arp and hardware LFO links

LFO 1 to 3, Vibrato and Arp are the unit's own; their rows are ordinary
parameters.

A **link** tells one of the unit's LFOs to move a parameter inside the unit.
Links are shown in the LFO's colour:

- Under each operator fader, three squares for LFO 1, 2, 3. Click to link or
  unlink.
- The **LFO links** strip under the LFO rows holds every other target
  (Algorithm, Feedback, Fat, LFO rates and depths, arp, vibrato).

Links are not Bitwig parameters and cannot be automated, but they are saved
with the project and with scenes. A link made on the unit's panel shows up here
(with MIDI In chosen). Holding a link button on the unit to clear all of an
LFO's links sends nothing; press Check again to refresh. The plugin cannot see the LFOs moving values inside the unit.

After you change a link from the plugin, the three link lights on the unit
may not change until you move that parameter on the unit. The link itself has
taken effect. The firmware only redraws those lights for MIDI when the unit's
*MIDI Feedback* setting is on; with it on, the unit's display also jumps with
every value the plugin sends, and in our tests the unit then lost values
during a full Send to MEGAfm. Leaving it off is recommended.

These are separate from Bitwig's modulators, which you can also put on any
parameter; those are sent to the unit as a stream of values.

## 7. Scenes

Eight slots per instance, in the row under the status line.

- Select a number, shape the sound, press **Store in N**.
- **Off** returns every value to the host parameters (the row then reads
  "no scene: host parameters").
- The **Scene** parameter can be automated, so a clip can switch sounds.

A scene is a layer over the Bitwig parameters, not a write into them, so
switching scenes does not change the Bitwig parameters themselves. Only the values that
differ are sent. Whatever was touched last wins: move a fader, automate it or
turn it on the unit, and that one parameter leaves the scene. A parameter a
scene holds at another value is marked in yellow.

## 8. Connection

Folded away at the bottom; you set it once.

| Setting | What it is |
|---|---|
| Out Ch | Channel of the plugin's own messages. Bitwig's HW Instrument rewrites it, so it rarely matters |
| Firmware | 5.0 NRPN (default), 5.2+ NRPN, 5.3 echo fix, or 4.1 CC (untested) |
| Rate Lim, Interval | How fast values are sent. The defaults are safe |
| MIDI In | The port the MEGAfm's MIDI out arrives on. Enables everything in section 2 |
| MIDI Out | Only needed for the SysEx route in section 9; leave at none otherwise |
| Follow panel | On: turning a control on the unit moves the plugin and Bitwig can record it |
| Check again | Ask the unit what it holds and compare. Changes nothing |

## 9. Values the unit refuses

Firmware 5.0 to 5.2 discards an incoming message that matches the last one the
unit itself sent. After you touch the panel, one particular value per
parameter cannot be delivered until the panel moves again.

The plugin notices, and the status line says **Waiting to send ...** with the
parameter's name. Then one of these happens:

1. For parameters that also have a classic CC number, the value goes out that
   way at once and you see nothing.
2. With a **MIDI Out** port chosen, the value is resent as a SysEx message,
   which the filter does not check. (On Linux this port cannot be opened while
   Bitwig holds the same device.)
3. Otherwise: turn any control on the MEGAfm. That changes the unit's last
   message and the waiting value goes through.

## 10. Troubleshooting

**Nothing reaches the unit.** Check the HW Instrument's MIDI port and channel,
and that the plugin is in front of that HW Instrument.

**The pitch is not the key I play.** See section 4: set Fine Tune to 147 and
use multipliers 1, 2, 4 or 8 for the operators you hear, or use the readout in
section 5.

**A value will not stick after changing preset on the unit.** Pickup mode is
probably on; switch it off on the unit.

**Bitwig's undo fills up when I turn knobs on the unit.** Each move the plugin
follows is an undo step. Switch Follow panel off when you do not need it.

**Writing a log.** Create an empty file to switch logging on, reproduce the
problem, and look at the log:

```
mkdir -p ~/.cache/megafm-ctl && touch ~/.cache/megafm-ctl/enable-log
# log: ~/.cache/megafm-ctl/megafm-ctl.log
```

Delete `enable-log` to switch it off again.
