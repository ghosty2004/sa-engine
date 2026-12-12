//! The bodies shared by the game's `std::vector<T>` instantiations (MSVC 7.1 STL): every instantiation's `push_back`,
//! `_Insert_n`, `uninitialized_fill_n`, `uninitialized_copy`, `std::fill` and `std::copy_backward` are byte-identical
//! up to their callees' addresses and the element size. Each instantiation names its callees in an [`Inst`]; the
//! ports at the original addresses (sa-ai's attractor vectors, sa-audio's user-track offsets) call these.
//!
//! Layout: +0 allocator, +4 first, +8 last, +0xC end.

use crate::bindings::crt_free_8214bd as operator_delete;
use crate::bindings::crt_new as operator_new;
use crate::field::{rd, wr};
use crate::mem::GPtr;

/// One instantiation's callees.
pub struct Inst {
    /// dwords per element
    pub w: u32,
    /// `max_size()`
    pub max: u32,
    /// the out-of-line `size()` the growth path calls (`vector<CVector>` only)
    pub size: Option<fn(GPtr<u8>) -> u32>,
    pub xlen: fn(GPtr<u8>),
    pub ucopy: fn(GPtr<u8>, u32, u32, u32) -> u32,
    pub ufill: fn(GPtr<u8>, u32, u32, GPtr<u8>) -> u32,
    pub copy_backward: fn(GPtr<u8>, u32, u32, u32) -> GPtr<u8>,
    pub fill: fn(u32, u32, GPtr<u8>),
    pub fill_n: fn(u32, u32, GPtr<u8>) -> u32,
    pub copy: fn(u32, u32, u32) -> u32,
    pub insert_n: fn(GPtr<u8>, u32, u32, GPtr<u8>),
}

/// Element count of a byte difference: `sar 2` for pointers, the signed `imul 0x2AAAAAAB` division by 12 (truncating)
/// for 3-dword elements.
fn count(w: u32, diff: u32) -> u32 {
    if w == 1 {
        ((diff as i32) >> 2) as u32
    } else {
        ((diff as i32) / (w * 4) as i32) as u32
    }
}

/// Element count from two pointers, 0 when `first` is null (MSVC's `size()` / `capacity()`).
fn span(i: &Inst, v: GPtr<u8>, hi: isize) -> u32 {
    let first = rd::<u32>(v, 4);
    if first == 0 {
        0
    } else {
        count(i.w, rd::<u32>(v, hi).wrapping_sub(first))
    }
}

/// Copies one element of `w` dwords (+0, +4, ... in order).
fn copy_elem(w: u32, d: u32, s: u32) {
    for k in 0..w {
        let o = (k * 4) as usize;
        GPtr::<u32>::from_addr(d as usize + o).write(GPtr::<u32>::from_addr(s as usize + o).read());
    }
}

/// `uninitialized_fill_n(dest, count, &val)`: count (unsigned) elements of `w` dwords from `dest`, a null slot pointer
/// skipped but still advanced. Returns the end (0 for a zero count: the original returns the count).
pub fn fill_n_w(w: u32, dest: u32, n: u32, val: GPtr<u8>) -> u32 {
    if n == 0 {
        return 0;
    }
    let mut p = dest;
    for _ in 0..n {
        if p != 0 {
            copy_elem(w, p, val.addr() as u32);
        }
        p = p.wrapping_add(w * 4);
    }
    p
}

/// `uninitialized_copy(first, last, dest)` of `w`-dword elements: null destination slots skipped but advanced.
/// Returns the end.
pub fn copy_w(w: u32, first: u32, last: u32, dest: u32) -> u32 {
    let (mut s, mut d) = (first, dest);
    while s != last {
        if d != 0 {
            copy_elem(w, d, s);
        }
        s = s.wrapping_add(w * 4);
        d = d.wrapping_add(w * 4);
    }
    d
}

/// `std::fill(first, last, const T&)` of `w`-dword elements: every element becomes `*val` (re-read each time).
pub fn fill_w(w: u32, first: u32, last: u32, val: GPtr<u8>) {
    let mut p = first;
    while p != last {
        copy_elem(w, p, val.addr() as u32);
        p = p.wrapping_add(w * 4);
    }
}

/// `std::copy_backward(first, last, dest_last)` of `w`-dword elements, the iterator result through `out`: elements
/// moved from the back (dwords +0, +4, ... of each); `*out` = the destination start. Returns `out`.
pub fn copy_backward_w(w: u32, out: GPtr<u8>, first: u32, last: u32, dest_last: u32) -> GPtr<u8> {
    let (mut s, mut d) = (last, dest_last);
    while s != first {
        s = s.wrapping_sub(w * 4);
        d = d.wrapping_sub(w * 4);
        copy_elem(w, d, s);
    }
    wr::<u32>(out, 0, d);
    out
}

/// [`fill_n_w`] for pointers.
pub fn fill_n(dest: u32, n: u32, val: GPtr<u8>) -> u32 {
    fill_n_w(1, dest, n, val)
}

/// [`copy_w`] for pointers.
pub fn copy(first: u32, last: u32, dest: u32) -> u32 {
    copy_w(1, first, last, dest)
}

/// `std::fill(first, last, const T&)` for a pointer vector: every dword of `[first, last)` becomes `*val` (re-read
/// for each element, `mov esi, [edx]; mov [eax], esi`).
pub fn fill_ptrs(first: u32, last: u32, val: GPtr<u8>) {
    fill_w(1, first, last, val);
}

/// `std::copy_backward(first, last, dest_last)` for a pointer vector, the iterator result through `out`: dwords
/// moved from the back (`last` down to `first`); `*out` = the destination start. Returns `out`.
pub fn copy_backward_ptrs(out: GPtr<u8>, first: u32, last: u32, dest_last: u32) -> GPtr<u8> {
    copy_backward_w(1, out, first, last, dest_last)
}

/// `push_back(const T&)`: with storage and size below capacity (unsigned) the value goes to `last` (`fill_n`) and
/// last += 4; otherwise `_Insert_n(last, 1, &val)`.
pub fn push_back(i: &Inst, v: GPtr<u8>, val: GPtr<u8>) {
    let size = span(i, v, 8);
    if rd::<u32>(v, 4) != 0 && size < span(i, v, 0xC) {
        let last = rd::<u32>(v, 8);
        (i.fill_n)(last, 1, val);
        wr::<u32>(v, 8, last.wrapping_add(4));
    } else {
        (i.insert_n)(v, rd::<u32>(v, 8), 1, val);
    }
}

/// `_Insert_n(where, count, const T& val)`. The value is copied first (pointers: into the original's argument slot;
/// `CVector`: into a local; the copy is what gets inserted). count 0 → nothing; size + count over `max_size()` →
/// `_Xlen`. Capacity below size + count: new capacity = cap + cap/2 (0 when that overflows `max_size()`), at least
/// size + count (`CVector`: the size then taken by the call 0x5E9850); `operator new`, copy [first, where), fill
/// count, copy [where, last), `operator delete` of the old block, first / last / end set. Otherwise in place through
/// the instantiation's `_Ucopy` / `_Ufill` / `copy_backward` / `fill`.
pub fn insert_n(i: &Inst, v: GPtr<u8>, at: u32, n: u32, valp: GPtr<u8>) {
    let mut val = [0u32; 3];
    for (k, d) in val.iter_mut().take(i.w as usize).enumerate() {
        *d = rd::<u32>(valp, k as isize * 4);
    }
    let vp: GPtr<u8> = GPtr::from_raw(val.as_mut_ptr()).cast();
    let es = i.w * 4;
    let cap = span(i, v, 0xC);
    if n == 0 {
        return;
    }
    let size = span(i, v, 8);
    if i.max - size < n {
        (i.xlen)(v);
        return;
    }
    if cap < size.wrapping_add(n) {
        let half = cap >> 1;
        let mut new_cap = if i.max - half < cap { 0 } else { cap + half };
        let need = span(i, v, 8).wrapping_add(n);
        if new_cap < need {
            new_cap = match i.size {
                Some(f) => f(v).wrapping_add(n),
                None => need,
            };
        }
        let bytes = new_cap.wrapping_mul(es);
        let buf = GPtr::<u8>::addr(operator_new(bytes)) as u32;
        let p = (i.copy)(rd::<u32>(v, 4), at, buf);
        (i.fill_n)(p, n, vp);
        (i.copy)(at, rd::<u32>(v, 8), p.wrapping_add(n.wrapping_mul(es)));
        let new_size = n.wrapping_add(span(i, v, 8));
        let old = rd::<u32>(v, 4);
        if old != 0 {
            operator_delete(GPtr::from_addr(old as usize));
        }
        wr::<u32>(v, 0xC, buf.wrapping_add(bytes));
        wr::<u32>(v, 8, buf.wrapping_add(new_size.wrapping_mul(es)));
        wr::<u32>(v, 4, buf);
        return;
    }
    let last = rd::<u32>(v, 8);
    let fill_end = if count(i.w, last.wrapping_sub(at)) >= n {
        let mid = last.wrapping_sub(n.wrapping_mul(es));
        let e = (i.ucopy)(v, mid, last, last);
        wr::<u32>(v, 8, e);
        let mut out = 0u32;
        (i.copy_backward)(GPtr::from_raw(&raw mut out).cast(), at, mid, last);
        at.wrapping_add(n.wrapping_mul(es))
    } else {
        (i.ucopy)(v, at, last, at.wrapping_add(n.wrapping_mul(es)));
        let tail = count(i.w, rd::<u32>(v, 8).wrapping_sub(at));
        (i.ufill)(v, rd::<u32>(v, 8), n.wrapping_sub(tail), vp);
        let nl = rd::<u32>(v, 8).wrapping_add(n.wrapping_mul(es));
        wr::<u32>(v, 8, nl);
        nl.wrapping_sub(n.wrapping_mul(es))
    };
    (i.fill)(at, fill_end, vp);
}

/// `_Tidy()`: the storage freed when there is one; first, last and end cleared.
pub fn tidy(v: GPtr<u8>) {
    let first = rd::<u32>(v, 4);
    if first != 0 {
        operator_delete(GPtr::from_addr(first as usize));
    }
    wr::<u32>(v, 4, 0);
    wr::<u32>(v, 8, 0);
    wr::<u32>(v, 0xC, 0);
}
