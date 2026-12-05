#!/usr/bin/env python3
"""Polls a Wine run's streaming channel through sa-hook's control channel (`det`, `peek`) and logs one line per
change: the frame, CAEStreamingChannel's state (+0x60074), status (+0x5C), decoder (+0x6006C) and queued next
decoder (+0x60070) with their vtables (0x862D70 CAEVorbisDecoder, 0x862DE8 CAEWaveDecoder, 0x85F370 CAEMFDecoder).
The channel is CAEAudioHardware (0xB5F8B8) +0xE10. Run it next to tools/e2e/record-program.sh; it stops two minutes
after the control channel goes away.

Usage: python3 -I tools/e2e/scenarios/stream-channel-poll.py PORT OUT   (PORT: 47800 + LANE)
"""
import socket
import struct
import sys
import time

AUDIO_HARDWARE = 0xB5F8B8


def ctl(port, cmd):
    try:
        with socket.create_connection(('127.0.0.1', port), timeout=2) as s:
            s.settimeout(5)
            s.sendall((cmd + '\n').encode())
            return s.makefile().readline().strip()
    except OSError:
        return None


def u32(port, addr):
    r = ctl(port, f'peek {addr:#x} 4')
    if not r or not r.startswith('peek'):
        return None
    try:
        return struct.unpack('<I', bytes.fromhex(r.split()[-1]))[0]
    except ValueError:
        return None


def signed(v):
    return v - (1 << 32) if v is not None and v >= 1 << 31 else v


def main():
    port, out = int(sys.argv[1]), open(sys.argv[2], 'w', buffering=1)
    last, misses, t0 = None, 0, time.time()
    while misses < 120:
        det = ctl(port, 'det')
        if det is None:
            misses += 1
            time.sleep(1)
            continue
        misses = 0
        frame = next((w for w in det.split() if w.startswith('frame=')), 'frame=?')
        ch = u32(port, AUDIO_HARDWARE + 0xE10)
        if ch:
            dec, nxt = u32(port, ch + 0x6006C), u32(port, ch + 0x60070)
            cur = (signed(u32(port, ch + 0x60074)), u32(port, ch + 0x5C), dec, u32(port, dec) if dec else 0, nxt,
                   u32(port, nxt) if nxt else 0)
            if cur != last and None not in cur:
                out.write(f'{time.time() - t0:7.1f}s {frame} state={cur[0]} status={cur[1]:#x} dec={cur[2]:#x} '
                          f'vt={cur[3]:#x} next={cur[4]:#x} nvt={cur[5]:#x}\n')
                last = cur
        time.sleep(0.2)


if __name__ == '__main__':
    main()
