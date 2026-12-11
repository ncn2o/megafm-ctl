# Draft: firmware PR — exempt the NRPN control CCs from the echo filter

Target: twistedelectrons/MEGAfm, base `v5.0` (bc034f3). Not sent yet; the
numbers below are from the unit on 2026-09-09/10 (MKII, firmware 5.0).

## Title

Don't let the echo filter swallow incoming NRPN data bytes

## Problem

`handleControlChange()` (`src/midi.cpp`, around line 921) drops any incoming
CC whose number and value equal the last CC the unit itself sent:

```cpp
if ((lastSentCC[0] == number) && (lastSentCC[1] == val)) {
    // ignore same CC and DATA as sent to avoid feedback
} else {
```

Every NRPN the panel sends ends with `CC 38 = value & 0x7F`, so after any
panel move `lastSentCC` is `(38, low 7 bits of that value)`. From then on
every incoming NRPN whose data LSB has those low 7 bits loses its `CC 38`,
the receive state machine stays in `nrpn_state == 3`, and the transaction
is silently discarded — and while it waits there, every following plain CC
is consumed as well, until some later `CC 99` restarts the machine.

Measured:

| panel's last data LSB | sent from the DAW | result |
|---|---|---|
| 0 | `NRPN 2001 = 0`, `= 128`, `= 256` | ignored (all have `CC 38 = 0`) |
| 0 | `NRPN 2001 = 64`, `NRPN 10 = 1/64/127` | applied / dump returned |
| 0 | `NRPN 10 = 0` (dump request) | no dump |
| 109 (after a full OP1 Level sweep) | `NRPN 2001 = 0` | applied |
| 109 | `NRPN 2001 = 109` | ignored |
| 109 | `NRPN 2001 = 110` | applied |

A DAW that stores a patch and sends it back therefore never lands one value
in 128 — typically 0, since knobs rest there — and a preset restore over
MIDI is unreliable.

## Fix

The NRPN control numbers never need the filter: `handleNRPN()` already keeps
`lastNRPN[]` and `sendNRPN()` refuses to re-send an unchanged value, so an
echoed NRPN cannot loop.

```cpp
-		if ((lastSentCC[0] == number) && (lastSentCC[1] == val)) {
+		const bool nrpnControl = (number == 99) || (number == 98) || (number == 6) || (number == 38);
+		if (!nrpnControl && (lastSentCC[0] == number) && (lastSentCC[1] == val)) {
 			// ignore same CC and DATA as sent to avoid feedback
 		} else {
```

## To reproduce

1. Turn any panel knob until it rests on raw 0 (or press a button that
   sends 0, e.g. pickup mode off). The unit sends `... CC 38 = 0`.
2. From the DAW send `NRPN 10 = 0` (dump request): nothing comes back.
   Send `NRPN 10 = 1`: the dump comes back.
3. Send `NRPN 2001 = 0` (OP1 MUL): the MUL does not change. Turn a knob so
   the unit sends a value whose low 7 bits are not 0; send `NRPN 2001 = 0`
   again: it lands.

## Notes for us

The plugin keeps its workaround (tracking the refused LSB from panel
traffic, sending colliding values as legacy CCs, listing the rest as not
delivered — ARCHITECTURE decision 16) for units on stock 5.0.

## Possible second change (separate PR): refresh the link LEDs on a link write

`handleNRPN()` only calls `showLink()` after an `NRPN 1000–1002` write when
`showMidiFeedback` is set. The LEDs show the link state of the last pot the
user touched, not MIDI feedback, so with feedback off they stay stale until
the user moves some other pot and comes back. Measured 2026-10-17 on the
unit with feedback off. Dropping the condition for this one message is
harmless: `showLink()` touches three LEDs and nothing else.

## Possible third change (separate PR): pickup mode should not gate MIDI values

`movedPot()` (`src/pots.cpp`, "not setup mode") runs the pickup check
before anything else and does not look at `isMidi`:

```cpp
if ((pickupMode) && (!pickup[number])) {
    doPickup(number, data);
} else {
```

Pickup exists so a physical pot whose position does not reflect the stored
value has to catch up before it takes over. A value arriving over MIDI has
no position to catch up from — it is the value — but with pickup on it is
held to the same ±21 window (`src/pickup.cpp`), and `loadPreset()` clears
every pickup flag. So after any preset change, every NRPN a DAW sends is
silently dropped unless it happens to land within 21 of the current value.
Measured 2026-10-17: a 74-parameter write after a preset change left
138 of 211 values unapplied; with pickup off, 211 of 211 land.

```cpp
-				if ((pickupMode) && (!pickup[number])) {
+				if ((pickupMode) && (!pickup[number]) && (!isMidi)) {
```

