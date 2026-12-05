#!/usr/bin/env python3
"""Which of usertrack-tones.sh's test tones a run played: reads the 44.1 kHz stereo 16-bit WAV that SA_GAME_AUDIO_WAV
wrote and prints, per second of audio, the dominant frequency when it is one of the tones (330, 440, 480, 550, 660, 880 Hz,
within 3 Hz) and holds at least a tenth of that second's energy (the car's engine plays along).

Usage: python3 -I tools/e2e/scenarios/usertrack-tones-found.py AUDIO.wav
"""
import struct
import sys

import numpy as np

TONES = (330, 440, 480, 550, 660, 880)


def main():
    data = open(sys.argv[1], 'rb').read()
    pcm = np.frombuffer(data[44:44 + (len(data) - 44) // 4 * 4], dtype='<i2').astype(np.float64)
    mono = (pcm[0::2] + pcm[1::2]) / 2
    rate = struct.unpack_from('<I', data, 24)[0]
    seen = {}
    for s in range(len(mono) // rate):
        w = mono[s * rate:(s + 1) * rate]
        spec = np.abs(np.fft.rfft(w)) ** 2
        total = spec[1:].sum()
        if total <= 0:
            continue
        peak = int(np.argmax(spec[1:])) + 1
        share = spec[max(1, peak - 3):peak + 4].sum() / total
        tone = next((t for t in TONES if abs(peak - t) <= 3), None)
        if tone and share > 0.1:
            print(f'{s:5d} s: {tone} Hz ({share:.0%} of the energy)')
            seen[tone] = seen.get(tone, 0) + 1
    print('tones heard (seconds):', seen or 'none')


if __name__ == '__main__':
    main()
