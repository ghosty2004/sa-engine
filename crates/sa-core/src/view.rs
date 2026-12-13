//! Typed views of the game's objects (ADR-006): the same memory and the same loads and stores as
//! [`crate::field::rd`] / [`crate::field::wr`], with names and types instead of byte offsets.
//!
//! A view is a `#[repr(transparent)]` wrapper of the object's address ([`view!`]), so it passes and
//! returns exactly like the C++ `this` pointer and costs nothing to copy. Its accessors return
//! places, never values or references: a [`Field`] is read or written when the port says so, in the
//! order the port says so, because original code and mods may write the same bytes in between.
//!
//! - [`Field<T>`]: a scalar, a flag word or a pointer of type `T` ([`Value`] maps it to the bytes).
//! - [`Bits`]: a bitfield wider than one bit inside a storage unit.
//! - [`Array<P, N>`]: `N` places of type `P` side by side (scalars, pointers or embedded objects).
//! - Embedded objects are views themselves; a derived class dereferences to its base class.
//!
//! The views of the game's classes are generated from `catalog/fields.csv` (`tools/gen/views_rs.py`).
#![allow(unsafe_code)]

use core::marker::PhantomData;

use crate::mem::{GBool, GPtr, GameData, Global};

pub use ::bitflags;


/// A typed view of one game object: its address and nothing else.
pub trait View: Copy {
    /// `sizeof` of the class in the original.
    const SIZE: usize;
    fn from_ptr(p: GPtr<u8>) -> Self;
    fn ptr(self) -> GPtr<u8>;

    /// The place of type `P` at byte offset `off` of this object.
    #[inline(always)]
    fn field<P: Place>(self, off: isize) -> P {
        P::at(self.ptr().byte_add(off))
    }

    fn is_null(self) -> bool {
        self.ptr().is_null()
    }

    /// The whole object as one value of type `T`: the original loads or stores a small struct (an RGBA, a
    /// packed pair) in one access.
    #[inline(always)]
    fn whole<T>(self) -> Field<T> {
        Field::at(self.ptr())
    }

    /// The same object as a derived class (the original's `static_cast` down the hierarchy, unchecked: the
    /// caller knows the class, e.g. from `GetTaskType` or `IsSimple`).
    #[inline(always)]
    fn downcast<D: View>(self) -> D {
        D::from_ptr(self.ptr())
    }

    /// The object `count` places further in an array of this class (wrapping, as the original's pointer
    /// arithmetic).
    #[inline(always)]
    fn offset(self, count: isize) -> Self {
        Self::from_ptr(self.ptr().byte_add(count.wrapping_mul(Self::SIZE as isize)))
    }
}

/// Something that lives at an address and has a size: a field, an embedded object, an array.
pub trait Place: Copy {
    const SIZE: usize;
    fn at(p: GPtr<u8>) -> Self;
}

/// How a Rust value is stored in game memory.
pub trait Value: Copy {
    type Raw: GameData;
    fn from_raw(raw: Self::Raw) -> Self;
    fn into_raw(self) -> Self::Raw;
}

macro_rules! plain_value {
    ($($t:ty),*) => {$(
        impl Value for $t {
            type Raw = $t;
            #[inline(always)]
            fn from_raw(raw: $t) -> $t {
                raw
            }
            #[inline(always)]
            fn into_raw(self) -> $t {
                self
            }
        }
    )*};
}
plain_value!(u8, i8, u16, i16, u32, i32, u64, i64, f32, f64, GBool);

impl<T: 'static> Value for GPtr<T> {
    type Raw = GPtr<T>;
    #[inline(always)]
    fn from_raw(raw: GPtr<T>) -> GPtr<T> {
        raw
    }
    #[inline(always)]
    fn into_raw(self) -> GPtr<T> {
        self
    }
}

impl<T: GameData, const N: usize> Value for [T; N] {
    type Raw = [T; N];
    #[inline(always)]
    fn from_raw(raw: [T; N]) -> [T; N] {
        raw
    }
    #[inline(always)]
    fn into_raw(self) -> [T; N] {
        self
    }
}

/// A C++ `bool`: any non-zero byte reads as true (MSVC tests it with `test al, al`), stores write 0 or 1.
impl Value for bool {
    type Raw = GBool;
    #[inline(always)]
    fn from_raw(raw: GBool) -> bool {
        raw.get()
    }
    #[inline(always)]
    fn into_raw(self) -> GBool {
        GBool::from_bool(self)
    }
}

/// A pointer to an object of a known class: `None` for null.
impl<V: View + 'static> Value for Option<V> {
    type Raw = GPtr<u8>;
    #[inline(always)]
    fn from_raw(raw: GPtr<u8>) -> Option<V> {
        if raw.is_null() { None } else { Some(V::from_ptr(raw)) }
    }
    #[inline(always)]
    fn into_raw(self) -> GPtr<u8> {
        match self {
            Some(v) => v.ptr(),
            None => GPtr::NULL,
        }
    }
}

impl<V: View> crate::abi::IntoAbi for Option<V> {
    type Abi = GPtr<u8>;
    const RET: crate::abi::AbiRet = crate::abi::AbiRet::Eax;
    #[inline(always)]
    fn into_abi(self) -> GPtr<u8> {
        self.map_or(GPtr::NULL, View::ptr)
    }
}

impl<V: View> crate::abi::FromAbi for Option<V> {
    #[inline(always)]
    fn from_abi(abi: GPtr<u8>) -> Option<V> {
        if abi.is_null() { None } else { Some(V::from_ptr(abi)) }
    }
}

impl<V: View> crate::regconv::RegReturn for Option<V> {
    const RET: crate::abi::AbiRet = crate::abi::AbiRet::Eax;
    #[inline(always)]
    fn put(self, out: &mut crate::regconv::RegOut, low: usize) {
        crate::regconv::RegReturn::put(self.map_or(GPtr::NULL, View::ptr), out, low)
    }
}

/// A nullable pointer as the view it points to (null: `None`), as `orig!` passes a raw pointer argument to a port
/// that takes an `Option`.
impl<V: View, T> From<GPtr<T>> for Option<V> {
    #[inline(always)]
    fn from(p: GPtr<T>) -> Option<V> {
        if p.is_null() { None } else { Some(V::from_ptr(p.cast())) }
    }
}

impl<V: View, T> From<Option<V>> for GPtr<T> {
    #[inline(always)]
    fn from(v: Option<V>) -> GPtr<T> {
        v.map_or(GPtr::NULL, View::ptr).cast()
    }
}

/// An object pointer compared with a raw pointer, as the original compares addresses (`None` is null).
impl<V: View> PartialEq<GPtr<u8>> for Option<V> {
    #[inline(always)]
    fn eq(&self, p: &GPtr<u8>) -> bool {
        self.map_or(GPtr::NULL, View::ptr) == *p
    }
}

impl<V: View> PartialEq<Option<V>> for GPtr<u8> {
    #[inline(always)]
    fn eq(&self, v: &Option<V>) -> bool {
        *v == *self
    }
}

/// A typed place in game memory: a field of an object, an element of an array, a global.
#[repr(transparent)]
pub struct Field<T>(GPtr<u8>, PhantomData<T>);

impl<T> Clone for Field<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Field<T> {}

impl<T> Field<T> {
    /// The place at `p`.
    #[inline(always)]
    pub fn at(p: GPtr<u8>) -> Field<T> {
        Field(p, PhantomData)
    }

    /// The field's address, for a callee that takes a pointer to it.
    #[inline(always)]
    pub fn ptr(self) -> GPtr<u8> {
        self.0
    }
}

impl<T: Value> Field<T> {
    #[inline(always)]
    pub fn read(self) -> T {
        T::from_raw(self.0.cast::<T::Raw>().read())
    }

    #[inline(always)]
    pub fn write(self, v: T) {
        self.0.cast::<T::Raw>().write(v.into_raw())
    }

    /// Reads, applies `f`, writes back: one load and one store.
    #[inline(always)]
    pub fn update(self, f: impl FnOnce(T) -> T) {
        self.write(f(self.read()))
    }
}

/// A flag word where the original loads or stores only the byte that holds the flags it touches (`test byte`,
/// `or byte`, `and byte`): the same width, named by the word's flags. The flags must lie in one byte.
impl<F> Field<F>
where
    F: Value + bitflags::Flags,
    F::Bits: Into<u64>,
{
    #[inline(always)]
    fn flag_byte(self, f: F) -> (Field<u8>, u8) {
        let bits: u64 = f.bits().into();
        let byte = bits.trailing_zeros() / 8;
        let mask = bits >> (byte * 8);
        assert!(mask != 0 && mask <= 0xFF, "flags in more than one byte");
        (Field::at(self.0.byte_add(byte as isize)), mask as u8)
    }

    /// Whether any of `f` is set, reading only its byte.
    #[inline(always)]
    pub fn byte_intersects(self, f: F) -> bool {
        let (b, m) = self.flag_byte(f);
        b.read() & m != 0
    }

    /// Sets `f`: a read-modify-write of its byte.
    #[inline(always)]
    pub fn byte_insert(self, f: F) {
        let (b, m) = self.flag_byte(f);
        b.update(|v| v | m)
    }

    /// Clears `f`: a read-modify-write of its byte.
    #[inline(always)]
    pub fn byte_remove(self, f: F) {
        let (b, m) = self.flag_byte(f);
        b.update(|v| v & !m)
    }

    /// Byte `i` of the flag word, for the original's whole-byte loads and stores of it.
    #[inline(always)]
    pub fn byte(self, i: usize) -> Field<u8> {
        Field::at(self.0.byte_add(i as isize))
    }
}

impl<T: Value> Field<T>
where
    T::Raw: Value,
{
    /// The value as stored, for the original's compares and copies of it as a plain number.
    #[inline(always)]
    pub fn raw(self) -> Field<T::Raw> {
        Field::at(self.0)
    }
}

impl Field<f32> {
    /// The float's bits, for the original's dword moves of it (a copy through the FPU could change a NaN).
    #[inline(always)]
    pub fn bits(self) -> Field<u32> {
        Field::at(self.0)
    }
}

impl Field<bool> {
    /// The byte as stored, for code that passes or compares it unchanged.
    #[inline(always)]
    pub fn read_raw(self) -> u8 {
        self.0.read()
    }

    /// Stores the byte a C++ caller passed for a `bool`, unchanged (any non-zero value is true).
    #[inline(always)]
    pub fn write_raw(self, raw: u8) {
        self.0.write(raw)
    }
}

impl<V: View + 'static> Field<Option<V>> {
    /// The object the pointer points at, dereferenced as the original does where it does not test
    /// for null first.
    #[inline(always)]
    pub fn get(self) -> V {
        V::from_ptr(self.0.cast::<GPtr<u8>>().read())
    }

    /// Whether the pointer is set: a test of the original's 32-bit word, also where a host build's pointers are
    /// wider than the layout's.
    #[inline(always)]
    pub fn is_some(self) -> bool {
        self.0.cast::<u32>().read() != 0
    }

    /// Stores a pointer to `v`.
    #[inline(always)]
    pub fn set(self, v: V) {
        self.0.cast::<GPtr<u8>>().write(v.ptr())
    }

    /// Stores a pointer as a call returned it, null or not, without testing it first.
    #[inline(always)]
    pub fn set_raw(self, p: GPtr<u8>) {
        self.0.cast::<GPtr<u8>>().write(p)
    }

    /// Stores a null pointer: a store of the original's 32-bit word, also where a host build's pointers are
    /// wider than the layout's.
    #[inline(always)]
    pub fn clear(self) {
        self.0.cast::<u32>().write(0)
    }
}

impl<T> Field<Option<T>> {
    /// The pointer as the original's 32-bit word, for its dword moves and compares of it.
    #[inline(always)]
    pub fn bits(self) -> Field<u32> {
        Field::at(self.0)
    }
}

impl<T: 'static> Field<GPtr<T>> {
    /// The pointer as the original's 32-bit word, for its dword moves and compares of it.
    #[inline(always)]
    pub fn bits(self) -> Field<u32> {
        Field::at(self.0)
    }

    /// Stores a null pointer: a store of the original's 32-bit word, also where a host build's pointers are
    /// wider than the layout's.
    #[inline(always)]
    pub fn clear(self) {
        self.0.cast::<u32>().write(0)
    }
}

impl<T: Value> Place for Field<T> {
    const SIZE: usize = core::mem::size_of::<T::Raw>();
    #[inline(always)]
    fn at(p: GPtr<u8>) -> Self {
        Field::at(p)
    }
}

/// A bitfield of `WIDTH` bits starting at bit `LO` of a storage unit `S`.
#[repr(transparent)]
pub struct Bits<S, const LO: u32, const WIDTH: u32>(GPtr<u8>, PhantomData<S>);

impl<S, const LO: u32, const WIDTH: u32> Clone for Bits<S, LO, WIDTH> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S, const LO: u32, const WIDTH: u32> Copy for Bits<S, LO, WIDTH> {}

/// The integer types a bitfield is stored in.
pub trait BitStorage: GameData + Copy {
    fn to_u32(self) -> u32;
    fn from_u32(v: u32) -> Self;
}

macro_rules! bit_storage {
    ($($t:ty),*) => {$(
        impl BitStorage for $t {
            #[inline(always)]
            fn to_u32(self) -> u32 {
                self as u32
            }
            #[inline(always)]
            fn from_u32(v: u32) -> $t {
                v as $t
            }
        }
    )*};
}
bit_storage!(u8, u16, u32, i8, i16, i32);

impl<S: BitStorage, const LO: u32, const WIDTH: u32> Bits<S, LO, WIDTH> {
    const MASK: u32 = if WIDTH >= 32 { u32::MAX } else { (1 << WIDTH) - 1 };

    #[inline(always)]
    pub fn get(self) -> S {
        S::from_u32((self.0.cast::<S>().read().to_u32() >> LO) & Self::MASK)
    }

    /// Changes these bits and keeps the others of the storage unit (one load, one store).
    #[inline(always)]
    pub fn set(self, v: S) {
        let p = self.0.cast::<S>();
        let keep = p.read().to_u32() & !(Self::MASK << LO);
        p.write(S::from_u32(keep | ((v.to_u32() & Self::MASK) << LO)))
    }
}

impl<S: BitStorage, const LO: u32, const WIDTH: u32> Place for Bits<S, LO, WIDTH> {
    const SIZE: usize = core::mem::size_of::<S>();
    #[inline(always)]
    fn at(p: GPtr<u8>) -> Self {
        Bits(p, PhantomData)
    }
}

/// `N` places of type `P`, side by side.
#[repr(transparent)]
pub struct Array<P, const N: usize>(GPtr<u8>, PhantomData<P>);

impl<P, const N: usize> Clone for Array<P, N> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<P, const N: usize> Copy for Array<P, N> {}

impl<P: Place, const N: usize> Array<P, N> {
    pub const LEN: usize = N;

    /// Element `i`, unchecked like the original's indexing (an index past the end addresses the
    /// bytes that follow).
    #[inline(always)]
    pub fn at(self, i: usize) -> P {
        P::at(self.0.byte_add(i.wrapping_mul(P::SIZE) as isize))
    }

    /// The first element's address.
    #[inline(always)]
    pub fn ptr(self) -> GPtr<u8> {
        self.0
    }

    pub fn iter(self) -> impl Iterator<Item = P> {
        (0..N).map(move |i| self.at(i))
    }
}

impl<P: Place, const N: usize> Place for Array<P, N> {
    const SIZE: usize = N * P::SIZE;
    #[inline(always)]
    fn at(p: GPtr<u8>) -> Self {
        Array(p, PhantomData)
    }
}

impl<T: GameData> Global<T> {
    /// The global as a typed place: an object or an array of objects at a fixed address.
    #[inline(always)]
    pub fn place<P: Place>(&self) -> P {
        P::at(self.ptr().cast())
    }
}

/// `&derived` as `&base`: both are transparent wrappers of the same address.
#[doc(hidden)]
#[inline(always)]
pub fn upcast<D: View, B: View>(d: &D) -> &B {
    const { assert!(core::mem::size_of::<D>() == core::mem::size_of::<B>()) };
    // SAFETY: `D` and `B` are `#[repr(transparent)]` over `GPtr<u8>` (`view!`), so a `&D` is a
    // valid `&B`.
    unsafe { &*(d as *const D).cast::<B>() }
}

/// Declares a view type: `#[repr(transparent)]` over the object's address, `Copy`, passed and
/// returned like a C++ pointer by hooks and `orig!` calls, convertible from and to `GPtr<u8>`, and
/// dereferencing to the view of its base class when it has one.
///
/// ```ignore
/// sa_core::view!(pub struct Ped: Physical, size 0x7C4);
/// ```
#[macro_export]
macro_rules! view {
    ($(#[$m:meta])* $vis:vis struct $name:ident $(: $base:ty)?, size $size:literal) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(transparent)]
        $vis struct $name($crate::mem::GPtr<u8>);

        impl $crate::view::View for $name {
            const SIZE: usize = $size;
            #[inline(always)]
            fn from_ptr(p: $crate::mem::GPtr<u8>) -> Self {
                $name(p)
            }
            #[inline(always)]
            fn ptr(self) -> $crate::mem::GPtr<u8> {
                self.0
            }
        }

        impl $crate::view::Place for $name {
            const SIZE: usize = $size;
            #[inline(always)]
            fn at(p: $crate::mem::GPtr<u8>) -> Self {
                $name(p)
            }
        }

        impl<T> From<$crate::mem::GPtr<T>> for $name {
            #[inline(always)]
            fn from(p: $crate::mem::GPtr<T>) -> Self {
                $name(p.cast())
            }
        }

        impl<T> From<$name> for $crate::mem::GPtr<T> {
            #[inline(always)]
            fn from(v: $name) -> Self {
                v.0.cast()
            }
        }

        impl PartialEq<$crate::mem::GPtr<u8>> for $name {
            #[inline(always)]
            fn eq(&self, p: &$crate::mem::GPtr<u8>) -> bool {
                self.0 == *p
            }
        }

        #[allow(unsafe_code)]
        // SAFETY: transparent over a game pointer.
        unsafe impl $crate::mem::GameData for $name {}

        impl $crate::view::Value for $name {
            type Raw = $crate::mem::GPtr<u8>;
            #[inline(always)]
            fn from_raw(raw: $crate::mem::GPtr<u8>) -> Self {
                $name(raw)
            }
            #[inline(always)]
            fn into_raw(self) -> $crate::mem::GPtr<u8> {
                self.0
            }
        }

        impl $crate::abi::IntoAbi for $name {
            type Abi = $crate::mem::GPtr<u8>;
            const RET: $crate::abi::AbiRet = $crate::abi::AbiRet::Eax;
            #[inline(always)]
            fn into_abi(self) -> $crate::mem::GPtr<u8> {
                self.0
            }
        }

        impl $crate::abi::FromAbi for $name {
            #[inline(always)]
            fn from_abi(abi: $crate::mem::GPtr<u8>) -> Self {
                $name(abi)
            }
        }

        impl $crate::regconv::FromRegWord for $name {
            #[inline(always)]
            fn from_reg_word(w: u32) -> Self {
                $name($crate::mem::GPtr::from_addr(w as usize))
            }
        }

        impl $crate::regconv::RegReturn for $name {
            const RET: $crate::abi::AbiRet = $crate::abi::AbiRet::Eax;
            #[inline(always)]
            fn put(self, out: &mut $crate::regconv::RegOut, low: usize) {
                $crate::regconv::RegReturn::put(self.0, out, low)
            }
        }

        impl $crate::regconv::FromRegFrame for $name {
            fn from_frame(f: &$crate::regconv::RegFrame) -> Self {
                $name(<$crate::mem::GPtr<u8> as $crate::regconv::FromRegFrame>::from_frame(f))
            }
        }

        $(
            impl From<$name> for $base {
                #[inline(always)]
                fn from(v: $name) -> $base {
                    <$base as $crate::view::View>::from_ptr(v.0)
                }
            }

            impl ::core::ops::Deref for $name {
                type Target = $base;
                #[inline(always)]
                fn deref(&self) -> &$base {
                    $crate::view::upcast(self)
                }
            }
        )?
    };
}

/// `From` a derived view to its indirect base classes (the direct base comes with [`view!`]).
#[macro_export]
macro_rules! view_upcasts {
    ($name:ident => $($base:ty),+) => {$(
        impl From<$name> for $base {
            #[inline(always)]
            fn from(v: $name) -> $base {
                <$base as $crate::view::View>::from_ptr($crate::view::View::ptr(v))
            }
        }
    )+};
}

/// An object pointer the original dereferences without testing it for null.
pub trait OrNull<V> {
    /// The view, null when there is no object: the original reads through it regardless.
    fn or_null(self) -> V;
}

impl<V: View> OrNull<V> for Option<V> {
    #[inline(always)]
    fn or_null(self) -> V {
        self.unwrap_or(V::from_ptr(GPtr::NULL))
    }
}

/// Declares how a flag word type (from [`bitflags`]) is stored: its bits, read and written whole.
#[macro_export]
macro_rules! flags_value {
    ($($t:ty),* $(,)?) => {$(
        impl $crate::view::Value for $t {
            type Raw = <$t as $crate::view::bitflags::Flags>::Bits;
            #[inline(always)]
            fn from_raw(raw: Self::Raw) -> Self {
                <$t>::from_bits_retain(raw)
            }
            #[inline(always)]
            fn into_raw(self) -> Self::Raw {
                self.bits()
            }
        }
    )*};
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::view!(struct Base, size 8);
    crate::view!(struct Derived: Base, size 24);

    impl Base {
        fn a(self) -> Field<u32> {
            self.field(0)
        }
    }
    impl Derived {
        fn b(self) -> Field<bool> {
            self.field(8)
        }
        fn next(self) -> Field<Option<Derived>> {
            self.field(16)
        }
        fn words(self) -> Array<Field<u16>, 2> {
            self.field(4)
        }
        fn nibble(self) -> Bits<u8, 4, 4> {
            self.field(9)
        }
    }

    ::bitflags::bitflags! {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        struct Flags: u8 {
            const ONE = 1;
            const TWO = 2;
        }
    }
    crate::flags_value!(Flags);

    #[test]
    fn places_read_and_write_the_original_bytes() {
        let mut mem = [0u32; 6];
        let d = Derived::from_ptr(GPtr::from_raw(mem.as_mut_ptr()).cast());
        d.a().write(0x1234_5678);
        assert_eq!(mem[0], 0x1234_5678);
        d.words().at(1).write(0xBEEF);
        assert_eq!(mem[1] >> 16, 0xBEEF);
        d.b().write(true);
        assert_eq!(mem[2] & 0xFF, 1);
        d.nibble().set(0xA);
        assert_eq!((mem[2] >> 8) & 0xFF, 0xA0);
        assert_eq!(d.nibble().get(), 0xA);
        assert!(d.next().read().is_none());
        d.next().set(d);
        assert_eq!(d.next().read(), Some(d));
        let f: Field<Flags> = Field::at(d.ptr().byte_add(8));
        assert!(f.read().contains(Flags::ONE));
        f.update(|v| v | Flags::TWO);
        assert_eq!(mem[2] & 0xFF, 3);
        assert_eq!(GPtr::<u8>::from(d), d.ptr());
    }
}
