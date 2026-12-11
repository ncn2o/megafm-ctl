#!/usr/bin/env python3
"""Side effects of the 100 ms echo window (firmware 5.3 + echo fix).

  window      : nudge one panel knob once. We send Fine Tune with the same
                low 7 bits as the unit's last CC 38, (a) at once, (b) 300 ms
                after the knob stops. Expect (a) REFUSED, (b) APPLIED.
  echo MS     : for 30 s every byte the unit sends is written back after MS
                milliseconds (a DAW monitoring loop). Turn knobs, then stop.
                Reports whether the unit keeps talking after you stop (a
                feedback storm) and how long the traffic took to die out.

Opens the raw MIDI device directly: Bitwig must be closed."""
import os, select, sys, time

DEV = "/dev/snd/midiC1D0"  # hw:1,0,0, UCX Port 1
CH, FT = 6, 220
fd = os.open(DEV, os.O_RDWR | os.O_NONBLOCK)


def now():
    return time.monotonic()


def write(bs):
    os.write(fd, bytes(bs))


def read_for(secs):
    out, end = [], now() + secs
    while (t := end - now()) > 0:
        r, _, _ = select.select([fd], [], [], t)
        if r:
            out += os.read(fd, 4096)
    return out


def nrpn(n, v):
    b = 0xB0 | CH
    return [b, 99, n >> 7, b, 98, n & 0x7F, b, 6, v >> 7, b, 38, v & 0x7F]


def dump():
    read_for(0.05)
    write(nrpn(10, 5))
    data = read_for(2.5)
    for k in range(len(data) - 4):
        if data[k:k + 5] == [0xF0, 0, 33, 68, 92]:
            m = data[k:data.index(0xF7, k) + 1]
            al = m[5]
            body = m[6 + 2 * al:-1]
            return {(body[i] << 7) | body[i + 1]: (body[i + 2] << 7) | body[i + 3] for i in range(0, len(body) - 3, 4)}
    sys.exit(f"no dump ({len(data)} bytes)")


class CC:
    """Pull complete CC messages on our channel out of a byte stream."""
    def __init__(self):
        self.msg = []

    def feed(self, bs):
        got = []
        for b in bs:
            if b & 0x80:
                self.msg = [b] if b == 0xB0 | CH else []
            elif self.msg:
                self.msg.append(b)
                if len(self.msg) == 3:
                    got.append((self.msg[1], self.msg[2]))
                    self.msg = [self.msg[0]]  # running status
        return got


def wait_quiet(parser, quiet=0.3, limit=300):
    """Until no CC for `quiet` s; returns the last CC 38 value seen."""
    last38, last_t, start = None, None, now()
    while now() - start < limit:
        for n, v in parser.feed(read_for(0.02)):
            last_t = now()
            if n == 38:
                last38 = v
        if last_t and now() - last_t > quiet:
            return last38
    sys.exit("no panel movement")


def window():
    base = dump()[FT]
    print(f"baseline fine_tune={base}")
    print(">> nudge one panel knob (not Fine Tune) a little, once...", flush=True)
    p = CC()
    while True:
        cc = [v for n, v in p.feed(read_for(0.002)) if n == 38]
        if cc:
            v = cc[-1]
            write(nrpn(FT, v))  # within a few ms of the unit's CC 38
            t_imm = now()
            break
    last = wait_quiet(p)
    got = dump()[FT]
    print(f"a  sent {v} right after the unit's CC 38/{v} (<5 ms): unit {got} -> {'APPLIED' if got == v else 'REFUSED'}")
    write(nrpn(FT, base)); time.sleep(0.05)
    if last is None:
        sys.exit("no CC 38 at the end")
    # Only we sent since; the unit's last CC is still 38/last.
    time.sleep(0.3)
    write(nrpn(FT, last))
    got = dump()[FT]
    print(f"b  sent {last} >300 ms after the unit's CC 38/{last}: unit {got} -> {'APPLIED' if got == last else 'REFUSED'}")
    write(nrpn(FT, base)); time.sleep(0.05)
    print(f"restored fine_tune -> {dump()[FT]}")


def check_final(sent):
    """Every parameter the panel sent: does the unit now hold the last value
    it sent (not an older one brought back by a late echo)?"""
    if not sent:
        print("no panel NRPN seen")
        return
    d = dump()
    bad = {n: (v, d.get(n)) for n, v in sent.items() if d.get(n) != v}
    for n, v in sent.items():
        print(f"   NRPN {n}: last sent {v}, unit holds {d.get(n)}")
    print("-> final values " + ("all match the knob: no jump back" if not bad else f"DIFFER: {bad}"))


def echo(ms):
    """Echo every byte back after `ms`. Starts at the first knob move, ends
    after 3 s of silence (settled) or 60 s of traffic (storm, or you kept turning)."""
    delay = ms / 1000
    print(f">> echo loop {ms} ms: turn some knobs for 3-5 s, then let go (waits up to 5 min)", flush=True)
    queue, rx, first, last = [], 0, None, None
    parser, nrpn_st, sent = CC(), {}, {}
    give_up = now() + 300
    while True:
        t = now()
        if first is None and t > give_up:
            sys.exit("no knob moved")
        if last is not None and t - last > 3:
            print(f"unit sent {rx} bytes over {last - first:.1f} s, all echoed back")
            print(f"-> settled: silent 3 s after the last byte, no feedback storm")
            check_final(sent)
            return
        if first is not None and t - first > 60:
            print(f"unit sent {rx} bytes in 60 s and was still sending at {t - last:.2f} s ago")
            print("-> STILL TALKING after 60 s: storm (or the knob kept moving)")
            return
        wait = min(0.01, max(0.0, queue[0][0] - t)) if queue else 0.01
        r, _, _ = select.select([fd], [], [], wait)
        if r:
            bs = os.read(fd, 4096)
            rx += len(bs)
            last = now()
            first = first or last
            queue.append((last + delay, bs))
            for n, v in parser.feed(bs):
                nrpn_st[n] = v
                if n == 38 and 99 in nrpn_st and 98 in nrpn_st and 6 in nrpn_st:
                    sent[(nrpn_st[99] << 7) | nrpn_st[98]] = (nrpn_st[6] << 7) | v
        while queue and queue[0][0] <= now():
            write(queue.pop(0)[1])


if __name__ == "__main__":
    if sys.argv[1] == "window":
        window()
    else:
        echo(int(sys.argv[2]))
