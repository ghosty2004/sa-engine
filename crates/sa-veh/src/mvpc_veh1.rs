//! Vehicle file loaders on the boot/loading path
//! (`CTrain::ReadAndInterpretTrackFile`). Ported from the 1.0 US bytes (gta-reversed a reading aid
//! only). Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::rdata::{EIGHT, ONE_EIGHTH, THREE, ZERO};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{g, rd, wr};

const LINE: usize = 0xB71670;

use sa_core::bindings::crt_free;
use sa_core::bindings::crt_new_821195 as crt_new;
use sa_world::bindings::vector_ctor_iterator;
orig! {
    fn file_load(path: GPtr<u8>, buf: GPtr<u8>, size: i32, mode: u32) -> i32 = cdecl 0x538890 => unported;
    fn sscanf1(s: u32, fmt: u32, a: GPtr<u8>) -> i32 = cdecl 0x8220AD => unported;
    fn sscanf4(s: u32, fmt: u32, a: GPtr<u8>, b: GPtr<u8>, c: GPtr<u8>, d: GPtr<u8>) -> i32 = cdecl 0x8220AD => unported;
}

use sa_core::field::ptr_of as local;

/// Copies the bytes from `buf + pos` up to the next `'\n'` into the line buffer (no terminator) and
/// returns the position after the `'\n'`.
fn read_line(buf: GPtr<u8>, mut pos: i32) -> (i32, i32) {
    let mut n = 0;
    loop {
        let c = rd::<u8>(buf, pos as isize);
        if c == b'\n' {
            break;
        }
        g::<u8>(LINE + n as usize).write(c);
        n += 1;
        pos += 1;
    }
    (pos + 1, n)
}

fn coord16(v: f32) -> i16 {
    X87::from_f32(v).fmul_m(EIGHT.get()).ftol() as u32 as i16
}

/// Always: the total length from 0.0: for each node `+6 = _ftol(total * 3)` (i16), then `total +=
/// sqrt(dx*dx + dy*dy)` with `d = node - next` (`next = (i + 1) % n`, coordinates `i16 * 0.125`,
/// x87); `*totalLength = total` (0.0 without nodes).
#[hook(addr = 0x6F55D0, conv = cdecl, name = "CTrain::ReadAndInterpretTrackFile", expect = "64 A1 00 00 00 00 6A FF",
       route = "split", hazards = "heap-writes,uninit-locals", recs = "grove-walk",
       note = "file read (tracks*.dat); the station flag local is uninitialised when sscanf matches fewer than 4 fields")]
pub fn read_and_interpret_track_file(filename: GPtr<u8>, nodes: GPtr<u8>, count: GPtr<u8>, length: GPtr<u8>, skip: i32) {
    if rd::<u32>(nodes, 0) == 0 {
        let buf = crt_new(0xB530);
        file_load(filename, buf, 0xB530, 0x859C6C);
        let (mut pos, n) = read_line(buf, 0);
        g::<u8>(LINE + n as usize).write(0);
        let processed = (0..10).all(|i| g::<u8>(LINE + i).read() == g::<u8>(0x872484 + i).read());
        if processed {
            let (p, n) = read_line(buf, pos);
            g::<u8>(LINE + n as usize).write(0);
            pos = p;
        }
        sscanf1(LINE as u32, 0x859508, count);
        let n = rd::<i32>(count, 0);
        let p = crt_new((n.wrapping_mul(10)) as u32);
        if !p.is_null() {
            vector_ctor_iterator(p, 10, n as u32, 0x6F5370);
        }
        wr::<GPtr<u8>>(nodes, 0, p);
        let mut station = GPtr::<u8>::from_addr(0x8D48F8);
        let mut vals = [0u32; 4];
        let mut i = 0;
        let mut off = 0isize;
        while i < rd::<i32>(count, 0) {
            let (np, _) = read_line(buf, pos);
            pos = np;
            let v = local(&mut vals);
            sscanf4(LINE as u32, 0x872478, v, v.byte_add(4), v.byte_add(8), v.byte_add(0xC));
            let arr = rd::<GPtr<u8>>(nodes, 0);
            wr::<i16>(arr, off, coord16(f32::from_bits(vals[0])));
            wr::<i16>(arr, off + 2, coord16(f32::from_bits(vals[1])));
            wr::<i16>(arr, off + 4, coord16(f32::from_bits(vals[2])));
            if skip == 0 && vals[3] != 0 {
                wr::<u32>(station, 0, vals[0]);
                wr::<u32>(station, 4, vals[1]);
                wr::<u32>(station, 8, vals[2]);
                station = station.byte_add(0xC);
            }
            i += 1;
            off += 10;
        }
        crt_free(buf);
    }
    let mut total = X87::from_f32(ZERO.get());
    let n = rd::<i32>(count, 0);
    if n > 0 {
        let k3 = THREE.get();
        let k8 = ONE_EIGHTH.get();
        let mut i = 0i32;
        loop {
            let arr = rd::<GPtr<u8>>(nodes, 0);
            let cur = arr.byte_add(i as isize * 10);
            wr::<i16>(cur, 6, X87::from_f32(k3).fmul(total).ftol() as u32 as i16);
            let arr = rd::<GPtr<u8>>(nodes, 0);
            let cur = arr.byte_add(i as isize * 10);
            let n2 = rd::<i32>(count, 0);
            let next = arr.byte_add(((i + 1) % n2) as isize * 10);
            let dy = X87::from_i32(rd::<i16>(cur, 2) as i32)
                .fmul_m(k8)
                .fsub(X87::from_i32(rd::<i16>(next, 2) as i32).fmul_m(k8));
            let dx = X87::from_i32(rd::<i16>(cur, 0) as i32)
                .fmul_m(k8)
                .fsub(X87::from_i32(rd::<i16>(next, 0) as i32).fmul_m(k8));
            let len = dx.fmul(dx).fadd(dy.fmul(dy)).fsqrt();
            total = total.fadd(len);
            i += 1;
            if i >= n2 {
                break;
            }
        }
    }
    wr::<f32>(length, 0, total.to_f32());
}

pub const HOOKS: &[HookReg] = &[HOOK_READ_AND_INTERPRET_TRACK_FILE];
