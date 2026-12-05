# gdb command file for tools/e2e/scenarios/frontier.sh (WRAP="gdb -q -batch -x THIS --args"): counts the calls of
# the MatFX bump render ports under any frontier.sh scenario (bump: the Las Venturas tiki torches) and prints the hit
# counts at the end. Each pattern also matches the port's `__sa_hook_native_` entry, the symbol a dispatched call hits
# when the body is inlined into it.
set pagination off
set breakpoint pending on
handle SIGSEGV stop nopass
handle SIGUSR1 nostop noprint pass
handle SIGUSR2 nostop noprint pass
handle SIGPIPE nostop noprint pass
rbreak sa_rwcore::matfx_bump::.*matfx_render_bump$
rbreak sa_rwcore::matfx_bump::.*matfx_bump_vertices$
rbreak sa_rwcore::matfx::.*rp_matfx_d3d9_atomic_render_callback$
rbreak sa_rwcore::matfx_env::.*matfx_render_env$
commands 1-8
silent
continue
end
run
info breakpoints
