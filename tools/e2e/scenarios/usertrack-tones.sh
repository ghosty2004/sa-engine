#!/bin/sh
# Test tones for the user-track scenario (generated, never committed): DOCS/GTA San Andreas User Files/User Tracks
# gets a 440 Hz WAV (16-bit stereo, canonical 44-byte header), a 660 Hz MP3, an 880 Hz OGG, a 550 Hz WAV in a
# subfolder, a 330 Hz mono WAV (rejected by CAEWaveDecoder::Initialise) and a text file (no known extension), 10 s
# each; 480 (not in the default set) is a 480 Hz WAV at 48 kHz. TONES (default "440 660 880 550 330") picks
# the tones.
set -eu
D="$1/GTA San Andreas User Files/User Tracks"
mkdir -p "$D/Sub"
gen() { # gen FREQ CHANNELS OUT CODEC-ARGS... (RATE: the sample rate, default 44100)
    f=$1; c=$2; o=$3; shift 3
    ffmpeg -hide_banner -loglevel error -y -f lavfi -i "sine=frequency=$f:duration=10:sample_rate=${RATE:-44100}" \
        -ac "$c" -map_metadata -1 -bitexact "$@" "$o"
}
for t in ${TONES:-440 660 880 550 330}; do
    case $t in
    440) gen 440 2 "$D/a440.wav" -c:a pcm_s16le ;;
    660) gen 660 2 "$D/b660.mp3" -c:a libmp3lame -b:a 128k ;;
    880) gen 880 2 "$D/c880.ogg" -c:a libvorbis ;;
    550) gen 550 2 "$D/Sub/d550.wav" -c:a pcm_s16le ;;
    330) gen 330 1 "$D/mono330.wav" -c:a pcm_s16le ;;
    480) RATE=48000 gen 480 2 "$D/e480-48k.wav" -c:a pcm_s16le ;;
    esac
done
echo "not a track" > "$D/notes.txt"
