# Firmware echo-filter patch

`0001-echo-window.patch` is a change against the
[MEGAfm firmware](https://github.com/twistedelectrons/MEGAfm) 5.3 sources. It
limits the firmware's echo filter to a short time window, so a value sent over
MIDI is no longer discarded merely because it matches the last message the unit
sent. The plugin's "5.3 echo fix" firmware profile assumes a unit running it.

The plugin does not need it: on stock firmware it detects refused values and
works around them (see the manual, "Values the unit refuses").

No built firmware image is distributed in the public repository. To use the patch, apply it to the
upstream sources and build them as upstream describes. Flashing firmware is at
your own risk. `echo_tests.py` holds the test cases used to check the change;
`docs/firmware-eval-2026-11-11.md` and `docs/firmware-pr-echo-filter.md` record
the reasoning.

The patched files are covered by the upstream firmware's licence (ISC,
Copyright 2021 - 2022 Alex Smith), not by this repository's.
