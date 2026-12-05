# gdb command file for tools/e2e/scenarios/frontier.sh photo|usertracks (WRAP="gdb -q -batch -x THIS --args"): counts
# the calls the game makes through its registry and vtables (psGrabScreen, the user-track decoders: CAEWaveDecoder,
# CAEVorbisDecoder, the MP3 decoder's packets) and prints the hit counts at the end (`info breakpoints`).
set pagination off
set breakpoint pending on
handle SIGSEGV stop nopass
handle SIGUSR1 nostop noprint pass
handle SIGUSR2 nostop noprint pass
handle SIGPIPE nostop noprint pass
rbreak __sa_hook_native_ps_grab_screen$
rbreak __sa_hook_native_wave_decoder_initialise$
rbreak __sa_hook_native_wave_decoder_fill_buffer$
rbreak __sa_hook_native_wave_decoder_set_cursor$
rbreak __sa_hook_native_vorbis_initialise$
rbreak mfdecoder::Track>::decode_packet$
commands 1-60
silent
continue
end
run
info breakpoints
