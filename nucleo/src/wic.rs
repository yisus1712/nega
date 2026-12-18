//! Decodificación de PNG con WIC (windowscodecs.dll), sin crates.
//! Devuelve (ancho, alto, píxeles RGBA).

#![allow(non_snake_case, dead_code)]

use std::ffi::c_void;
use std::ptr::{null, null_mut};

type HRESULT = i32;
type UINT = u32;
type DWORD = u32;
type BYTE = u8;

const COINIT_APARTMENTTHREADED: DWORD = 0x2;
const CLSCTX_INPROC_SERVER: DWORD = 0x1;
const GENERIC_READ: DWORD = 0x8000_0000;
const WIC_DECODE_METADATA_CACHE_ON_DEMAND: i32 = 0;
const WIC_BITMAP_DITHER_TYPE_NONE: i32 = 0;
const WIC_BITMAP_PALETTE_TYPE_CUSTOM: i32 = 0;

#[repr(C)]
#[derive(Clone, Copy)]
struct GUID {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const CLSID_WIC_IMAGING_FACTORY: GUID = GUID {
    data1: 0xcacaf262,
    data2: 0x9370,
    data3: 0x4615,
    data4: [0xa1, 0x3b, 0x9f, 0x55, 0x39, 0xda, 0x4c, 0x0a],
};
const IID_IWIC_IMAGING_FACTORY: GUID = GUID {
    data1: 0xec5ec8a9,
    data2: 0xc395,
    data3: 0x4314,
    data4: [0x9c, 0x77, 0x54, 0xd7, 0xa9, 0x35, 0xff, 0x70],
};
const GUID_WICPIXELFORMAT_32BPP_BGRA: GUID = GUID {
    data1: 0x6fddc324,
    data2: 0x4e03,
    data3: 0x4bfe,
    data4: [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, 0x0f],
};

#[repr(C)]
struct WICRect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, coinit: DWORD) -> HRESULT;
    fn CoCreateInstance(
        rclsid: *const GUID,
        outer: *mut c_void,
        clsctx: DWORD,
        riid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT;
    fn CoUninitialize();
}

#[repr(C)]
struct IWICImagingFactory {
    vtbl: *const IWICImagingFactoryVtbl,
}
#[repr(C)]
struct IWICBitmapDecoder {
    vtbl: *const IWICBitmapDecoderVtbl,
}
#[repr(C)]
struct IWICBitmapFrameDecode {
    vtbl: *const IWICBitmapFrameDecodeVtbl,
}
#[repr(C)]
struct IWICBitmapSource {
    vtbl: *const IWICBitmapSourceVtbl,
}
#[repr(C)]
struct IWICFormatConverter {
    vtbl: *const IWICFormatConverterVtbl,
}

#[repr(C)]
struct IUnknownVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}
#[repr(C)]
struct IWICBitmapSourceVtbl {
    base: IUnknownVtbl,
    get_size: unsafe extern "system" fn(*mut c_void, *mut UINT, *mut UINT) -> HRESULT,
    get_pixel_format: usize,
    get_resolution: usize,
    copy_palette: usize,
    copy_pixels:
        unsafe extern "system" fn(*mut c_void, *const WICRect, UINT, UINT, *mut BYTE) -> HRESULT,
}
#[repr(C)]
struct IWICBitmapFrameDecodeVtbl {
    base: IWICBitmapSourceVtbl,
    _rest: [usize; 3],
}
#[repr(C)]
struct IWICFormatConverterVtbl {
    base: IWICBitmapSourceVtbl,
    initialize: unsafe extern "system" fn(
        *mut c_void,
        *mut IWICBitmapSource,
        *const GUID,
        i32,
        *mut c_void,
        f64,
        i32,
    ) -> HRESULT,
    _rest: usize,
}
#[repr(C)]
struct IWICBitmapDecoderVtbl {
    base: IUnknownVtbl,
    _q: usize,
    _init: usize,
    _gcf: usize,
    _gdi: usize,
    _cp: usize,
    _gmr: usize,
    _gp: usize,
    _gcc: usize,
    _gt: usize,
    get_frame_count: unsafe extern "system" fn(*mut c_void, *mut UINT) -> HRESULT,
    get_frame: unsafe extern "system" fn(*mut c_void, UINT, *mut *mut IWICBitmapFrameDecode) -> HRESULT,
}
#[repr(C)]
struct IWICImagingFactoryVtbl {
    base: IUnknownVtbl,
    create_decoder_from_filename: unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        *const GUID,
        DWORD,
        i32,
        *mut *mut IWICBitmapDecoder,
    ) -> HRESULT,
    _rest1: [usize; 6],
    create_format_converter: unsafe extern "system" fn(*mut c_void, *mut *mut IWICFormatConverter) -> HRESULT,
}

fn check(hr: HRESULT) -> Result<(), HRESULT> {
    if hr < 0 {
        Err(hr)
    } else {
        Ok(())
    }
}

pub fn decode(path: &str) -> Result<(u32, u32, Vec<u8>), HRESULT> {
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();

    let init_hr = unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED) };
    let should_uninit = init_hr >= 0;

    let mut factory: *mut IWICImagingFactory = null_mut();
    let mut decoder: *mut IWICBitmapDecoder = null_mut();
    let mut frame: *mut IWICBitmapFrameDecode = null_mut();
    let mut converter: *mut IWICFormatConverter = null_mut();
    let mut width: u32 = 0;
    let mut height: u32 = 0;
    let mut pixels: Vec<u8> = Vec::new();

    let result = (|| -> Result<(), HRESULT> {
        unsafe {
            check(CoCreateInstance(
                &CLSID_WIC_IMAGING_FACTORY,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IWIC_IMAGING_FACTORY,
                &mut factory as *mut *mut IWICImagingFactory as *mut *mut c_void,
            ))?;

            let fvt = &*(*factory).vtbl;
            check((fvt.create_decoder_from_filename)(
                factory.cast(),
                wide.as_ptr(),
                null(),
                GENERIC_READ,
                WIC_DECODE_METADATA_CACHE_ON_DEMAND,
                &mut decoder,
            ))?;

            let dvt = &*(*decoder).vtbl;
            check((dvt.get_frame)(decoder.cast(), 0, &mut frame))?;

            let frvt = &*(*frame).vtbl;
            check((frvt.base.get_size)(frame.cast(), &mut width, &mut height))?;

            check((fvt.create_format_converter)(factory.cast(), &mut converter))?;
            let cvt = &*(*converter).vtbl;
            check((cvt.initialize)(
                converter.cast(),
                frame.cast::<IWICBitmapSource>(),
                &GUID_WICPIXELFORMAT_32BPP_BGRA,
                WIC_BITMAP_DITHER_TYPE_NONE,
                null_mut(),
                0.0,
                WIC_BITMAP_PALETTE_TYPE_CUSTOM,
            ))?;

            let stride = width.checked_mul(4).ok_or(-1)?;
            let len = (stride as usize).checked_mul(height as usize).ok_or(-1)?;
            let cb = u32::try_from(len).map_err(|_| -1i32)?;
            pixels.resize(len, 0);

            check((cvt.base.copy_pixels)(
                converter.cast(),
                null(),
                stride,
                cb,
                pixels.as_mut_ptr(),
            ))?;
            Ok(())
        }
    })();

    unsafe {
        if !converter.is_null() {
            let v = &*(*converter).vtbl;
            (v.base.base.release)(converter.cast());
        }
        if !frame.is_null() {
            let v = &*(*frame).vtbl;
            (v.base.base.release)(frame.cast());
        }
        if !decoder.is_null() {
            let v = &*(*decoder).vtbl;
            (v.base.release)(decoder.cast());
        }
        if !factory.is_null() {
            let v = &*(*factory).vtbl;
            (v.base.release)(factory.cast());
        }
    }
    if should_uninit {
        unsafe { CoUninitialize(); }
    }

    result?;
    // Se devuelve en BGRA, que es el orden de GDI (DIB de 32 bits). Antes se pasaba a RGBA y el
    // menú pintaba el rojo y el azul cambiados (el icono naranja de Claude salía azul).
    Ok((width, height, pixels))
}
