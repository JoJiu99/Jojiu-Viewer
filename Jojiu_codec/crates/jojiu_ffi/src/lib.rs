//! Clean C-ABI FFI surface for reusing `jojiu_codec` V2 on Windows 10/11 (64-bit)
//! and macOS Apple Silicon (M-series).

use jojiu_codec::JojiuEngine;
use jojiu_core::ColorGrade;
use std::ffi::CStr;
use std::os::raw::c_char;
use std::path::Path;

#[repr(C)]
pub struct JojiuImageOut {
    pub width: u32,
    pub height: u32,
    pub rgba_ptr: *mut u8,
    pub rgba_len: usize,
}

#[no_mangle]
pub extern "C" fn jojiu_engine_create() -> *mut JojiuEngine {
    match JojiuEngine::try_new() {
        Ok(engine) => Box::into_raw(Box::new(engine)),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn jojiu_engine_destroy(ptr: *mut JojiuEngine) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr));
    }
}

#[no_mangle]
pub unsafe extern "C" fn jojiu_decode_file_rgba8(
    engine: *const JojiuEngine,
    path_utf8: *const c_char,
    max_edge: u32,
    out: *mut JojiuImageOut,
) -> i32 {
    if engine.is_null() || path_utf8.is_null() || out.is_null() {
        return -1;
    }
    let Ok(path_str) = CStr::from_ptr(path_utf8).to_str() else {
        return -2;
    };
    let eng = &*engine;
    let edge = if max_edge == 0 { None } else { Some(max_edge) };
    let Ok(frame) = eng.load_frame(Path::new(path_str), edge, None) else {
        return -3;
    };
    let boxed: Box<[u8]> = eng
        .render_display_rgba8(&frame, &ColorGrade::default())
        .into_boxed_slice();
    let len = boxed.len();
    let ptr = Box::into_raw(boxed) as *mut u8;
    *out = JojiuImageOut {
        width: frame.width,
        height: frame.height,
        rgba_ptr: ptr,
        rgba_len: len,
    };
    0
}

#[no_mangle]
pub unsafe extern "C" fn jojiu_image_free(rgba_ptr: *mut u8, rgba_len: usize) {
    if !rgba_ptr.is_null() && rgba_len > 0 {
        let slice_ptr = std::ptr::slice_from_raw_parts_mut(rgba_ptr, rgba_len);
        drop(Box::from_raw(slice_ptr));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_boxed_slice_roundtrip_free_is_sound() {
        for &n in &[1usize, 4, 17, 1024, 65537] {
            let mut v = Vec::with_capacity(n + 37); // intentionally over-allocated capacity != len
            v.resize(n, 0xAB);
            let boxed = v.into_boxed_slice();
            let len = boxed.len();
            let ptr = Box::into_raw(boxed) as *mut u8;
            unsafe {
                jojiu_image_free(ptr, len);
            }
        }
        unsafe {
            jojiu_image_free(std::ptr::null_mut(), 0);
        }
    }
}
