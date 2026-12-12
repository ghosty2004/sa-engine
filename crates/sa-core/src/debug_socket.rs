//! The leftover debug TCP socket wrapper (vtable 0x866DB0, a derived vtable 0x866DC4): Winsock calls through the
//! import thunks. Its catalogue names (`vt_866db0::...`) are slot guesses; the bodies are connect, close, send
//! and a receive loop. Ported from the 1.0 US bytes.

use crate::abi::HookReg;
use crate::bindings::crt_free_8214bd as operator_delete;
use crate::mem::GPtr;
use crate::{hook, orig};

orig! {
    /// WS2_32 `socket(af, type, protocol)` (import thunk 0x8180B0)
    fn ws_socket(af: i32, kind: i32, protocol: i32) -> u32 = stdcall 0x8180B0 => unported;
    /// WS2_32 `htons` (import thunk 0x8180AA)
    fn ws_htons(v: u32) -> u16 = stdcall 0x8180AA => unported;
    /// WS2_32 `inet_addr` (import thunk 0x8180A4)
    fn ws_inet_addr(host: GPtr<u8>) -> u32 = stdcall 0x8180A4 => unported;
    /// WS2_32 `connect(s, addr, len)` (import thunk 0x81809E)
    fn ws_connect(s: u32, addr: u32, len: i32) -> i32 = stdcall 0x81809E => unported;
    /// WS2_32 `closesocket` (import thunk 0x8180B6)
    fn ws_closesocket(s: u32) -> i32 = stdcall 0x8180B6 => unported;
    /// WS2_32 `send(s, buf, len, flags)` (import thunk 0x8180BC)
    fn ws_send(s: u32, buf: GPtr<u8>, len: i32, flags: i32) -> i32 = stdcall 0x8180BC => unported;
    /// WS2_32 `recv(s, buf, len, flags)` (import thunk 0x8180C2)
    fn ws_recv(s: u32, buf: GPtr<u8>, len: i32, flags: i32) -> i32 = stdcall 0x8180C2 => unported;
}

/// The base vtable
const SOCKET_VTABLE: u32 = 0x866DB0;
/// `AF_INET`, `SOCK_STREAM`
const AF_INET: i32 = 2;
const SOCK_STREAM: i32 = 1;
/// `SOCKET_ERROR`
const SOCKET_ERROR: i32 = -1;

/// `sockaddr_in` as the original builds it on its stack.
#[repr(C)]
struct SockAddrIn {
    family: u16,
    port: u16,
    addr: u32,
    zero: [u8; 8],
}

/// The base scalar deleting destructor: the vtable, freed when bit 0 of `flags`. Returns this.
#[hook(addr = 0x59cb70, conv = thiscall, name = "vt_866db0::Destructor", expect = "F6 44 24 04 01 56",
       unverified = "frontier-rest-4", route = "L2", hazards = "heap-writes")]
pub fn socket_deleting_destructor(this: GPtr<u8>, flags: u32) -> GPtr<u8> {
    this.cast::<u32>().write(SOCKET_VTABLE);
    if flags & 1 != 0 {
        operator_delete(this);
    }
    this
}

/// The derived scalar deleting destructor: the base vtable, freed when bit 0 of `flags`. Returns this.
#[hook(addr = 0x59cd50, conv = thiscall, name = "vt_866db0::Play", expect = "56 8B F1 E8 48 FE FF FF",
       unverified = "frontier-rest-4", route = "L2", hazards = "heap-writes")]
pub fn derived_socket_deleting_destructor(this: GPtr<u8>, flags: u32) -> GPtr<u8> {
    socket_deleting_destructor(this, flags)
}

/// Connects a TCP socket to `host:port`: the socket, or 0 when `connect` fails (the socket is not closed).
#[hook(addr = 0x59cc70, conv = thiscall, name = "vt_866db0::SynchPlayback", expect = "83 EC 10 56 6A 00",
       unverified = "frontier-rest-4", route = "L3-only", hazards = "none", note = "Winsock calls")]
pub fn socket_connect(_this: GPtr<u8>, port: u32, host: GPtr<u8>) -> u32 {
    let s = ws_socket(AF_INET, SOCK_STREAM, 0);
    let mut sa = SockAddrIn { family: AF_INET as u16, port: 0, addr: 0, zero: [0; 8] };
    sa.port = ws_htons(port);
    sa.addr = ws_inet_addr(host);
    let sa_addr = GPtr::<SockAddrIn>::from_raw(&mut sa).addr() as u32;
    if ws_connect(s, sa_addr, 0x10) == SOCKET_ERROR { 0 } else { s }
}

/// `closesocket(s)`; 1.
#[hook(addr = 0x59ccc0, conv = thiscall, name = "vt_866db0::Stop", expect = "8B 44 24 04 50 E8 EC B3 27 00",
       unverified = "frontier-rest-4", route = "L3-only", hazards = "none", note = "Winsock call")]
pub fn socket_close(_this: GPtr<u8>, s: u32) -> i32 {
    ws_closesocket(s);
    1
}

/// `send(s, buf, len, 0)`; 0 on `SOCKET_ERROR`.
#[hook(addr = 0x59cce0, conv = thiscall, name = "vt_866db0::SetFrequencyScalingFactor",
       expect = "8B 44 24 0C 8B 4C 24 08",
       unverified = "frontier-rest-4", route = "L3-only", hazards = "none", note = "Winsock call")]
pub fn socket_send(_this: GPtr<u8>, s: u32, buf: GPtr<u8>, len: i32) -> i32 {
    let r = ws_send(s, buf, len, 0);
    if r == SOCKET_ERROR { 0 } else { r }
}

/// Receives until `len` bytes arrived or `recv` returns 0 or an error; the last `recv` result (0 for a
/// non-positive `len`).
#[hook(addr = 0x59cd10, conv = thiscall, name = "vt_866db0::vfunc_9", expect = "53 56 8B 74 24 14",
       unverified = "frontier-rest-4", route = "L3-only", hazards = "heap-writes", note = "Winsock calls")]
pub fn socket_receive(_this: GPtr<u8>, s: u32, mut buf: GPtr<u8>, mut len: i32) -> i32 {
    let mut r = 0;
    while len > 0 {
        r = ws_recv(s, buf, len, 0);
        if r <= 0 {
            break;
        }
        len -= r;
        buf = buf.byte_add(r as isize);
    }
    r
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_SOCKET_DELETING_DESTRUCTOR,
    HOOK_DERIVED_SOCKET_DELETING_DESTRUCTOR,
    HOOK_SOCKET_CONNECT,
    HOOK_SOCKET_CLOSE,
    HOOK_SOCKET_SEND,
    HOOK_SOCKET_RECEIVE,
];
