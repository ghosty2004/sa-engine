//! `CAEWMADecoder` (vtable 0x862D90): the user-track decoder reading Windows Media files through
//! wmvcore.dll's `IWMSyncReader`. Ported from the 1.0 US bytes (gta-reversed `AEWMADecoder.cpp` as a reading
//! aid); every Windows Media call goes through the COM vtables as in the original.

use sa_core::abi::HookReg;
use sa_core::bindings::{crt_free_8214bd as operator_delete, crt_new as operator_new, memory_free, memory_malloc};
use sa_core::mem::GPtr;
use sa_core::rdata::ONE_OVER_10000;
use sa_core::view::{Field, View};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::data::UNKNOWN_B6BAD8;
use crate::port4_init::co_initialize;
use crate::views::{AeStreamingDecoder, AeWmaDecoder};

sa_core::globals! {
    list GLOBALS;
    /// `WMMEDIATYPE_Audio`
    pub static WMMEDIATYPE_AUDIO @ 0x85FB70: [u32; 4] = [0x7364_7561, 0x0010_0000, 0xAA00_0080, 0x719B_3800];
    /// `IID_IWMProfile`
    pub static IID_IWM_PROFILE @ 0x85F840: [u8; 16] =
        [0xDB, 0x6B, 0x40, 0x96, 0x2B, 0x2B, 0xD3, 0x11, 0xB3, 0x6B, 0x00, 0xC0, 0x4F, 0x61, 0x08, 0xFF];
    /// `IID_IWMHeaderInfo3`
    pub static IID_IWM_HEADER_INFO3 @ 0x85F880: [u8; 16] =
        [0xE3, 0x68, 0xCC, 0x15, 0xCC, 0x27, 0xCD, 0x4E, 0xB2, 0x22, 0x3F, 0x5D, 0x02, 0xD8, 0x0B, 0xD5];
    /// `CAEWMADecoder`'s vtable
    pub static WMA_DECODER_VTABLE @ 0x862D90: [u32; 7] =
        [0x502C60, 0x5027D0, 0x502AD0, 0x502AF0, 0x502B50, 0x502AB0, 0x502C40];
    /// `L"Duration"`
    pub static DURATION_NAME @ 0x862DD0: [u16; 9] = [0x44, 0x75, 0x72, 0x61, 0x74, 0x69, 0x6F, 0x6E, 0];
}

orig! {
    /// `WMCreateSyncReader(unk, rights, &reader)` through the pointer `InitLibrary` stored
    fn create_sync_reader(f: u32, unk: u32, rights: u32, out: u32) -> i32 = stdcall dyn => unported;
    /// `IUnknown::QueryInterface(iid, out)`
    fn com_query_interface(obj: GPtr<u8>, iid: GPtr<u8>, out: u32) -> i32 = stdcall vslot 0x00 => unported;
    /// `IUnknown::Release()`
    fn com_release(obj: GPtr<u8>) -> u32 = stdcall vslot 0x08 => unported;
    /// `IWMSyncReader::Close()`
    fn reader_close(r: GPtr<u8>) -> i32 = stdcall vslot 0x10 => unported;
    /// `IWMSyncReader::SetRange(start, duration)` (two qwords as dword pairs)
    fn reader_set_range(r: GPtr<u8>, start_lo: u32, start_hi: u32, dur_lo: u32, dur_hi: u32) -> i32 = stdcall vslot 0x14 => unported;
    /// `IWMSyncReader::GetNextSample(stream, &sample, &time, &duration, &flags, &output, &stream)`
    fn reader_get_next_sample(r: GPtr<u8>, stream: u32, sample: u32, time: u32, duration: u32, flags: u32,
                              output: u32, stream_out: u32) -> i32 = stdcall vslot 0x1C => unported;
    /// `IWMSyncReader::SetStreamsSelected(count, streams, selections)`
    fn reader_set_streams_selected(r: GPtr<u8>, count: u32, streams: u32, selections: u32) -> i32 = stdcall vslot 0x20 => unported;
    /// `IWMSyncReader::SetReadStreamSamples(stream, compressed)`
    fn reader_set_read_stream_samples(r: GPtr<u8>, stream: u32, compressed: u32) -> i32 = stdcall vslot 0x28 => unported;
    /// `IWMSyncReader::GetOutputProps(output, &props)`
    fn reader_get_output_props(r: GPtr<u8>, output: u32, props: u32) -> i32 = stdcall vslot 0x3C => unported;
    /// `IWMSyncReader::GetOutputNumberForStream(stream, &output)`
    fn reader_get_output_number_for_stream(r: GPtr<u8>, stream: u32, output: u32) -> i32 = stdcall vslot 0x4C => unported;
    /// `IWMSyncReader::OpenStream(stream)`
    fn reader_open_stream(r: GPtr<u8>, stream: GPtr<u8>) -> i32 = stdcall vslot 0x5C => unported;
    /// `INSSBuffer::GetBufferAndLength(&buffer, &length)`
    fn buffer_get_buffer_and_length(b: GPtr<u8>, buffer: u32, length: u32) -> i32 = stdcall vslot 0x1C => unported;
    /// `IWMProfile::GetStreamCount(&count)`
    fn profile_get_stream_count(p: GPtr<u8>, count: u32) -> i32 = stdcall vslot 0x20 => unported;
    /// `IWMProfile::GetStream(index, &config)`
    fn profile_get_stream(p: GPtr<u8>, index: u32, config: u32) -> i32 = stdcall vslot 0x24 => unported;
    /// `IWMStreamConfig::GetStreamType(&guid)`
    fn config_get_stream_type(c: GPtr<u8>, guid: u32) -> i32 = stdcall vslot 0x0C => unported;
    /// `IWMStreamConfig::GetStreamNumber(&number)`
    fn config_get_stream_number(c: GPtr<u8>, number: u32) -> i32 = stdcall vslot 0x10 => unported;
    /// `IWMOutputMediaProps::GetMediaType(type, &size)`
    fn props_get_media_type(p: GPtr<u8>, media_type: GPtr<u8>, size: u32) -> i32 = stdcall vslot 0x10 => unported;
    /// `IWMHeaderInfo3::GetAttributeIndices(stream, name, &lang, indices, &count)`
    fn header_get_attribute_indices(h: GPtr<u8>, stream: u32, name: GPtr<u8>, lang: u32, indices: GPtr<u8>,
                                    count: u32) -> i32 = stdcall vslot 0x48 => unported;
    /// `IWMHeaderInfo3::GetAttributeByIndexEx(stream, index, name, &name_len, &type, &lang, value, &length)`
    fn header_get_attribute_by_index_ex(h: GPtr<u8>, stream: u32, index: u32, name: u32, name_len: u32,
                                        attr_type: u32, lang: u32, value: u32, length: u32) -> i32 = stdcall vslot 0x4C => unported;
    /// the decoder's `GetStreamLengthMs()` (vtable slot 2)
    fn decoder_get_stream_length_ms(d: GPtr<u8>) -> i32 = thiscall vslot 0x08 => unported;
    /// CRT `__aulldiv` (0x823050)
    fn aulldiv(a_lo: u32, a_hi: u32, b_lo: u32, b_hi: u32) -> u64 = stdcall 0x823050 => unported;
}

/// `E_INVALIDARG`
const E_INVALIDARG: i32 = 0x8007_0057_u32 as i32;
/// Size of the leftover buffer at +0x20
const TEMP_BUFFER_SIZE: u32 = 0x20000;
/// `WMT_ON`
const WMT_ON: u32 = 2;
/// The shortest track the game plays (ms)
const MIN_LENGTH_MS: i32 = 7000;

fn addr<T>(p: &mut T) -> u32 {
    GPtr::<T>::from_raw(p).addr() as u32
}

fn copy_bytes(dst: GPtr<u8>, src: GPtr<u8>, n: u32) {
    for k in 0..n as isize {
        dst.byte_add(k).write(src.byte_add(k).read());
    }
}

fn p(a: u32) -> GPtr<u8> {
    GPtr::from_addr(a as usize)
}

sa_core::view!(pub struct WaveFormatEx, size 0x12);

impl WaveFormatEx {
    #[inline(always)]
    fn channels(self) -> Field<u16> {
        self.field(0x2)
    }

    #[inline(always)]
    fn samples_per_sec(self) -> Field<i32> {
        self.field(0x4)
    }

    #[inline(always)]
    fn bits_per_sample(self) -> Field<u16> {
        self.field(0xE)
    }
}

sa_core::view!(pub struct WmMediaType, size 0x48);

impl WmMediaType {
    /// `pbFormat`
    #[inline(always)]
    fn format(self) -> Field<Option<WaveFormatEx>> {
        self.field(0x44)
    }
}

#[hook]
impl AeWmaDecoder {
    /// The `CAEStreamingDecoder` part, not initialised, no leftover bytes, the vtable. Returns this.
    #[hook(addr = 0x502720, conv = thiscall, name = "CAEWMADecoder::Constructor", expect = "8B 44 24 04 56 50 8B F1",
           unverified = "frontier-rest-4", route = "split", hazards = "heap-writes",
           note = "the base constructor opens the track file")]
    pub fn constructor(self, stream: GPtr<u8>) -> GPtr<u8> {
        AeStreamingDecoder::from(self.ptr()).constructor(stream);
        self.initialized().write(false);
        self.temp_buffer_used().write(0u32.to_le_bytes());
        AeStreamingDecoder::from(self.ptr()).vtable().write(WMA_DECODER_VTABLE.ptr().addr() as u32);
        self.ptr()
    }

    /// The vtable; an initialised reader closed and released; then the `CAEStreamingDecoder` part.
    #[hook(addr = 0x502760, conv = thiscall, name = "CAEWMADecoder::Destructor", expect = "6A FF 68 08 C5 83 00",
           unverified = "frontier-rest-4", route = "split", hazards = "heap-writes",
           note = "closes the track file")]
    pub fn destructor(self) {
        AeStreamingDecoder::from(self.ptr()).vtable().write(WMA_DECODER_VTABLE.ptr().addr() as u32);
        if self.initialized().read() {
            reader_close(self.sync_reader().read());
            com_release(self.sync_reader().read());
        }
        AeStreamingDecoder::from(self.ptr()).destructor();
    }

    /// The scalar deleting destructor. Returns this.
    #[hook(addr = 0x502c40, conv = thiscall, name = "CAEWMADecoder::~CAEWMADecoder", expect = "56 8B F1 E8 18 FB FF FF",
           unverified = "frontier-rest-4", route = "split", hazards = "heap-writes")]
    pub fn deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.destructor();
        if flags & 1 != 0 {
            operator_delete(self.ptr());
        }
        self.ptr()
    }

    /// Fills `size` bytes: the leftover bytes first (what does not fit moved down), then samples of the selected
    /// stream until full or `GetNextSample` fails (samples of other streams skipped, unreleased); the part of a
    /// sample that does not fit is kept (at most 0x20000 bytes). Returns the bytes written.
    #[hook(addr = 0x5027d0, conv = thiscall, name = "CAEWMADecoder::FillBuffer", expect = "83 EC 1C 53 55",
           unverified = "frontier-rest-4", route = "L3-only", hazards = "heap-writes",
           note = "decodes through wmvcore.dll")]
    pub fn fill_buffer(self, dest: GPtr<u8>, size: u32) -> u32 {
        let temp = self.buffer().ptr();
        let used = u32::from_le_bytes(self.temp_buffer_used().read());
        let mut filled = 0u32;
        if used > 0 {
            if used < size {
                copy_bytes(dest, temp, used);
                filled = used;
                self.temp_buffer_used().write(0u32.to_le_bytes());
            } else {
                copy_bytes(dest, temp, size);
                copy_bytes(temp, temp.byte_add(size as isize), used - size);
                filled = size;
                self.temp_buffer_used().write((used - size).to_le_bytes());
            }
        }
        let (mut sample, mut flags, mut output, mut stream) = (0u32, 0u32, 0u32, 0u32);
        let (mut data, mut length) = (0u32, 0u32);
        while filled < size {
            let hr = reader_get_next_sample(self.sync_reader().read(), self.stream_number().read() as u32,
                                            addr(&mut sample), self.sample_time().ptr().addr() as u32,
                                            self.sample_duration().ptr().addr() as u32, addr(&mut flags),
                                            addr(&mut output), addr(&mut stream));
            if hr < 0 {
                break;
            }
            if self.stream_number().read() != stream as u16 {
                continue;
            }
            buffer_get_buffer_and_length(p(sample), addr(&mut data), addr(&mut length));
            let room = size - filled;
            copy_bytes(dest.byte_add(filled as isize), p(data), length.min(room));
            if length > room {
                let keep = (length - room).min(TEMP_BUFFER_SIZE);
                self.temp_buffer_used().write(keep.to_le_bytes());
                copy_bytes(temp, p(data).byte_add(room as isize), keep);
            } else {
                self.temp_buffer_used().write(0u32.to_le_bytes());
            }
            filled += length.min(room);
            com_release(p(sample));
        }
        filled
    }

    /// The first audio stream of `profile` selected: E_INVALIDARG without a profile or when none is found, else
    /// the last HRESULT. Each other stream's config is released; the audio one's is not.
    #[hook(addr = 0x502990, conv = thiscall, name = "CAEWMADecoder::SelectStreamIndex", expect = "83 EC 20 55 8B 6C 24 28",
           unverified = "frontier-rest-4", route = "L3-only", hazards = "none", note = "wmvcore.dll calls")]
    pub fn select_stream_index(self, profile: GPtr<u8>) -> i32 {
        if profile.is_null() {
            return E_INVALIDARG;
        }
        let mut count = 0u32;
        let mut hr = profile_get_stream_count(profile, addr(&mut count));
        if hr < 0 {
            return hr;
        }
        self.stream_number().write(0);
        let mut config = 0u32;
        let mut i = 0u32;
        while i < count {
            hr = profile_get_stream(profile, i, addr(&mut config));
            if hr < 0 {
                break;
            }
            let mut number = 0u32;
            hr = config_get_stream_number(p(config), addr(&mut number));
            if hr < 0 {
                break;
            }
            let mut guid = [0u32; 4];
            hr = config_get_stream_type(p(config), addr(&mut guid));
            if hr < 0 {
                break;
            }
            if guid == WMMEDIATYPE_AUDIO.get() {
                self.stream_number().write(number as u16);
                break;
            }
            if config != 0 {
                com_release(p(config));
            }
            config = 0;
            i += 1;
        }
        if self.stream_number().read() == 0 {
            hr = E_INVALIDARG;
        }
        hr
    }

    /// -1 before `Initialise`; else (time + duration of the last sample, 100 ns units, unsigned) * 0.0001,
    /// truncated.
    #[hook(addr = 0x502af0, conv = thiscall, name = "CAEWMADecoder::GetStreamPlayTimeMs", expect = "8A 41 08 83 EC 08",
           unverified = "frontier-rest-4", route = "L2", hazards = "none",
           note = "the x87 sum is exact below 2^53 (100 ns units: 28 years)")]
    pub fn get_stream_play_time_ms(self) -> i32 {
        if !self.initialized().read() {
            return -1;
        }
        let end = self.sample_time().read().wrapping_add(self.sample_duration().read());
        X87::from_f64_exact(end as f64).fmul_m(ONE_OVER_10000.get()).ftol() as u32 as i32
    }

    /// When initialised: `SetRange(ms * 10000 (32-bit), 0)`.
    #[hook(addr = 0x502b50, conv = thiscall, name = "CAEWMADecoder::SetCursor", expect = "8A 41 08 84 C0 74 1D",
           unverified = "frontier-rest-4", route = "L3-only", hazards = "none", note = "wmvcore.dll call")]
    pub fn set_cursor(self, ms: u32) {
        if self.initialized().read() {
            reader_set_range(self.sync_reader().read(), ms.wrapping_mul(10000), 0, 0, 0);
        }
    }

    /// `CoInitialize(NULL)`; without `WMCreateSyncReader` not initialised. Else a reader (+0x20030) opened on the
    /// stream object (+4), its audio stream selected (through `IWMProfile`), read uncompressed from the start;
    /// the output format must be 16-bit stereo (its rate kept); the length from the `Duration` attribute
    /// (100 ns / 10000). Initialised when it is at least 7 s.
    #[hook(addr = 0x502c60, conv = thiscall, name = "CAEWMADecoder::Initialise", expect = "83 EC 30 55 57 6A 00",
           unverified = "frontier-rest-4", route = "L3-only", hazards = "heap-writes",
           note = "opens the track through wmvcore.dll")]
    pub fn initialise(self) -> bool {
        let mut ok = false;
        let mut profile = 0u32;
        let mut selection = WMT_ON;
        co_initialize(0);
        let create = UNKNOWN_B6BAD8.get();
        if create == 0 {
            self.initialized().write(ok);
            return ok;
        }
        let reader_field = self.sync_reader();
        if create_sync_reader(create, 0, 0, reader_field.ptr().addr() as u32) < 0 {
            self.initialized().write(ok);
            return ok;
        }
        let stream = AeStreamingDecoder::from(self.ptr()).data_stream().read();
        if reader_open_stream(reader_field.read(), GPtr::from(stream)) < 0 {
            let reader = reader_field.read();
            if !reader.is_null() {
                com_release(reader);
            }
            reader_field.write(GPtr::NULL);
            self.initialized().write(ok);
            return ok;
        }
        if com_query_interface(reader_field.read(), IID_IWM_PROFILE.ptr().cast(), addr(&mut profile)) < 0 {
            self.initialized().write(ok);
            return ok;
        }
        let hr = self.select_stream_index(p(profile));
        if profile != 0 {
            com_release(p(profile));
        }
        if hr < 0 {
            self.initialized().write(ok);
            return ok;
        }
        let reader = reader_field.read();
        let number = self.stream_number();
        reader_set_streams_selected(reader, 1, number.ptr().addr() as u32, addr(&mut selection));
        reader_set_read_stream_samples(reader_field.read(), number.read() as u32, 0);
        reader_set_range(reader_field.read(), 0, 0, 0, 0);
        let mut output = 0u32;
        reader_get_output_number_for_stream(reader_field.read(), number.read() as u32, addr(&mut output));
        let mut props = 0u32;
        if reader_get_output_props(reader_field.read(), output, addr(&mut props)) >= 0 {
            let mut size = 0u32;
            props_get_media_type(p(props), GPtr::NULL, addr(&mut size));
            let media = memory_malloc(size, 0);
            props_get_media_type(p(props), media, addr(&mut size));
            let format = WmMediaType::from_ptr(media).format().read();
            if let Some(format) = format.filter(|f| f.channels().read() == 2 && f.bits_per_sample().read() == 16) {
                self.sample_rate().write(format.samples_per_sec().read());
                let mut header = 0u32;
                if com_query_interface(reader_field.read(), IID_IWM_HEADER_INFO3.ptr().cast(), addr(&mut header)) >= 0 {
                    let mut count = 0u32;
                    let name = DURATION_NAME.ptr().cast();
                    header_get_attribute_indices(p(header), 0, name, 0, GPtr::NULL, addr(&mut count));
                    let indices = operator_new((count & 0xFFFF) * 2);
                    header_get_attribute_indices(p(header), 0, name, 0, indices, addr(&mut count));
                    let mut attr_type = 4u32;
                    let mut value = [0u32; 2];
                    let mut length = 8u32;
                    header_get_attribute_by_index_ex(p(header), 0, indices.cast::<u16>().read() as u32, 0,
                                                     addr(&mut count), addr(&mut attr_type), 0, addr(&mut value),
                                                     addr(&mut length));
                    self.length_ms().write(aulldiv(value[0], value[1], 10000, 0) as i32);
                    operator_delete(indices);
                    com_release(p(header));
                    self.initialized().write(true);
                    if decoder_get_stream_length_ms(self.ptr()) >= MIN_LENGTH_MS {
                        ok = true;
                    }
                }
            }
            memory_free(media);
        }
        com_release(p(props));
        self.initialized().write(ok);
        ok
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_AE_WMA_DECODER_CONSTRUCTOR,
    HOOK_AE_WMA_DECODER_DESTRUCTOR,
    HOOK_AE_WMA_DECODER_DELETING_DESTRUCTOR,
    HOOK_AE_WMA_DECODER_FILL_BUFFER,
    HOOK_AE_WMA_DECODER_SELECT_STREAM_INDEX,
    HOOK_AE_WMA_DECODER_GET_STREAM_PLAY_TIME_MS,
    HOOK_AE_WMA_DECODER_SET_CURSOR,
    HOOK_AE_WMA_DECODER_INITIALISE,
];
