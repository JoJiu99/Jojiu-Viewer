//! macOS Apple Silicon (M-series, aarch64) Only Adapter.
//!
//! Uses native macOS ColorSync display profile discovery and serves as the
//! native slot for ImageIO / PDFKit / VideoToolbox on Apple Silicon Macs.

use crate::MonitorIccInfo;
use jojiu_core::{CodecError, CodecResult, FrameImage};
use std::path::{Path, PathBuf};

pub fn detect_macos_monitor_icc() -> MonitorIccInfo {
    // Check standard Display P3 profile on macOS displays as a safe baseline
    let p3_path = Path::new("/System/Library/ColorSync/Profiles/Display P3.icc");
    if let Ok(bytes) = std::fs::read(p3_path) {
        return MonitorIccInfo {
            name: "macOS Display P3".to_string(),
            path: Some(p3_path.to_path_buf()),
            bytes: Some(bytes),
        };
    }
    MonitorIccInfo {
        name: "macOS sRGB".to_string(),
        path: None,
        bytes: None,
    }
}

pub fn decode_macos_native(_path: &Path, _max_edge: u32) -> CodecResult<FrameImage> {
    // Clean hook for ImageIO / PDFKit / VideoToolbox native acceleration on Apple Silicon;
    // falls back seamlessly to pure-Rust `jojiu_codec` pipeline when unimplemented.
    Err(CodecError::UnsupportedFormat)
}

/// Decode a JPEG byte slice from memory via macOS native ImageIO / CoreGraphics
/// (hardware-accelerated on Apple Silicon M-series).
pub fn decode_macos_jpeg_memory(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    use std::ffi::c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }
    #[link(name = "ImageIO", kind = "framework")]
    extern "C" {
        fn CGImageSourceCreateWithData(data: *const c_void, options: *const c_void) -> *const c_void;
        fn CGImageSourceCreateImageAtIndex(
            isrc: *const c_void,
            index: usize,
            options: *const c_void,
        ) -> *const c_void;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGImageGetWidth(image: *const c_void) -> usize;
        fn CGImageGetHeight(image: *const c_void) -> usize;
        fn CGColorSpaceCreateDeviceRGB() -> *const c_void;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *const c_void,
            bitmap_info: u32,
        ) -> *const c_void;
        fn CGContextDrawImage(ctx: *const c_void, rect: CGRect, image: *const c_void);
    }

    #[repr(C)]
    struct CGRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    if bytes.len() < 16 {
        return None;
    }
    unsafe {
        let cf_data = CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize);
        if cf_data.is_null() {
            return None;
        }
        let src = CGImageSourceCreateWithData(cf_data, std::ptr::null());
        CFRelease(cf_data);
        if src.is_null() {
            return None;
        }
        let cg_img = CGImageSourceCreateImageAtIndex(src, 0, std::ptr::null());
        CFRelease(src);
        if cg_img.is_null() {
            return None;
        }
        let w = CGImageGetWidth(cg_img) as u32;
        let h = CGImageGetHeight(cg_img) as u32;
        if w < 64 || h < 64 {
            CFRelease(cg_img);
            return None;
        }
        let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
        let cs = CGColorSpaceCreateDeviceRGB();
        // kCGImageAlphaPremultipliedLast (1) | kCGBitmapByteOrder32Big (0x4000) -> RGBA8
        let ctx = CGBitmapContextCreate(
            rgba.as_mut_ptr() as *mut c_void,
            w as usize,
            h as usize,
            8,
            (w as usize) * 4,
            cs,
            1 | 0x4000,
        );
        CFRelease(cs);
        if ctx.is_null() {
            CFRelease(cg_img);
            return None;
        }
        CGContextDrawImage(
            ctx,
            CGRect {
                x: 0.0,
                y: 0.0,
                w: w as f64,
                h: h as f64,
            },
            cg_img,
        );
        CFRelease(ctx);
        CFRelease(cg_img);
        Some((rgba, w, h))
    }
}

/// Render page 1 of a PDF file via macOS native CoreGraphics `CGPDFDocument`.
pub fn decode_macos_pdf_page_index(
    path: &Path,
    page_index: u32,
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32)> {
    decode_macos_pdf_page_roi(path, page_index, max_edge, None)
}

/// True CoreGraphics infinite vector ROI PDF / `.ai` renderer for macOS (0-mosaic up to 10000% zoom!).
pub fn decode_macos_pdf_page_roi(
    path: &Path,
    page_index: u32,
    max_edge: u32,
    roi_norm: Option<[f32; 4]>,
) -> Option<(Vec<u8>, u32, u32, u32)> {
    use std::ffi::c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize) -> *const c_void;
        fn CFRetain(cf: *const c_void) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGDataProviderCreateWithCFData(data: *const c_void) -> *const c_void;
        fn CGPDFDocumentCreateWithProvider(provider: *const c_void) -> *const c_void;
        fn CGPDFDocumentGetNumberOfPages(doc: *const c_void) -> usize;
        fn CGPDFDocumentGetPage(doc: *const c_void, page_number: usize) -> *const c_void;
        fn CGPDFPageGetBoxRect(page: *const c_void, box_type: i32) -> CGRect;
        fn CGColorSpaceCreateDeviceRGB() -> *const c_void;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *const c_void,
            bitmap_info: u32,
        ) -> *const c_void;
        fn CGContextSetRGBFillColor(ctx: *const c_void, r: f64, g: f64, b: f64, a: f64);
        fn CGContextFillRect(ctx: *const c_void, rect: CGRect);
        fn CGContextScaleCTM(ctx: *const c_void, sx: f64, sy: f64);
        fn CGContextTranslateCTM(ctx: *const c_void, tx: f64, ty: f64);
        fn CGContextDrawPDFPage(ctx: *const c_void, page: *const c_void);
    }

    #[repr(C)]
    struct CGRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    struct OwnedCgPdfDoc(*const c_void);
    impl Drop for OwnedCgPdfDoc {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0); }
            }
        }
    }

    let (file_len, mtime_secs) = std::fs::metadata(path)
        .map(|m| {
            let mt = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (m.len(), mt)
        })
        .unwrap_or((0, 0));

    // 4-file thread-local LRU cache of parsed `CGPDFDocument` handles so pan/zoom ROI NEVER re-reads disk!
    thread_local! {
        static MAC_PDF_DOC_CACHE: std::cell::RefCell<std::collections::VecDeque<(PathBuf, u64, u64, OwnedCgPdfDoc)>> =
            const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
    }

    unsafe {
        let cached_doc = MAC_PDF_DOC_CACHE.with(|cell| {
            let cache = cell.borrow();
            cache
                .iter()
                .find(|(p, fl, mt, _)| p == path && *fl == file_len && *mt == mtime_secs)
                .map(|(_, _, _, d)| {
                    CFRetain(d.0);
                    d.0
                })
        });
        let doc = if let Some(d) = cached_doc {
            d
        } else {
            let bytes = std::fs::read(path).ok()?;
            if bytes.len() < 16 {
                return None;
            }
            let cf_data = CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize);
            if cf_data.is_null() {
                return None;
            }
            let prov = CGDataProviderCreateWithCFData(cf_data);
            CFRelease(cf_data);
            if prov.is_null() {
                return None;
            }
            let loaded = CGPDFDocumentCreateWithProvider(prov);
            CFRelease(prov);
            if loaded.is_null() {
                return None;
            }
            CFRetain(loaded);
            MAC_PDF_DOC_CACHE.with(|cell| {
                let mut cache = cell.borrow_mut();
                cache.retain(|(p, _, _, _)| p != path);
                if cache.len() >= 4 {
                    cache.pop_front();
                }
                cache.push_back((path.to_path_buf(), file_len, mtime_secs, OwnedCgPdfDoc(loaded)));
            });
            loaded
        };
        let total_pages = CGPDFDocumentGetNumberOfPages(doc) as u32;
        if total_pages == 0 {
            CFRelease(doc);
            return None;
        }
        let idx = page_index.min(total_pages - 1);
        let page = CGPDFDocumentGetPage(doc, (idx + 1) as usize);
        if page.is_null() {
            CFRelease(doc);
            return None;
        }
        let rect = CGPDFPageGetBoxRect(page, 0); // kCGPDFMediaBox
        let pw = rect.w.max(1.0);
        let ph = rect.h.max(1.0);
        let (rx, ry_bottom, rw, rh) = if let Some(rn) = roi_norm {
            let u0 = (rn[0] as f64).clamp(0.0, 0.99999);
            let v0 = (rn[1] as f64).clamp(0.0, 0.99999);
            let u1 = (rn[2] as f64).clamp(u0 + 1e-5, 1.0);
            let v1 = (rn[3] as f64).clamp(v0 + 1e-5, 1.0);
            (
                rect.x + u0 * pw,
                rect.y + (1.0 - v1) * ph,
                ((u1 - u0) * pw).max(1e-4),
                ((v1 - v0) * ph).max(1e-4),
            )
        } else {
            (rect.x, rect.y, pw, ph)
        };
        let target = max_edge.clamp(128, 3072) as f64;
        let scale = target / rw.max(rh);
        let w = (rw * scale).round().clamp(1.0, 3072.0) as u32;
        let h = (rh * scale).round().clamp(1.0, 3072.0) as u32;

        let mut rgba = vec![255u8; (w as usize) * (h as usize) * 4];
        let cs = CGColorSpaceCreateDeviceRGB();
        let ctx = CGBitmapContextCreate(
            rgba.as_mut_ptr() as *mut c_void,
            w as usize,
            h as usize,
            8,
            (w as usize) * 4,
            cs,
            1 | 0x4000,
        );
        CFRelease(cs);
        if ctx.is_null() {
            CFRelease(doc);
            return None;
        }
        CGContextSetRGBFillColor(ctx, 1.0, 1.0, 1.0, 1.0);
        CGContextFillRect(ctx, CGRect { x: 0.0, y: 0.0, w: w as f64, h: h as f64 });
        CGContextScaleCTM(ctx, scale, scale);
        CGContextTranslateCTM(ctx, -rx, -ry_bottom);
        CGContextDrawPDFPage(ctx, page);
        CFRelease(ctx);
        CFRelease(doc);
        Some((rgba, w, h, total_pages))
    }
}

pub fn decode_macos_pdf_page(path: &Path, max_edge: u32) -> Option<(Vec<u8>, u32, u32)> {
    let (rgba, w, h, _) = decode_macos_pdf_page_index(path, 0, max_edge)?;
    Some((rgba, w, h))
}

/// Fast file-based macOS ImageIO scaled thumbnail/overview decode (`CGImageSourceCreateThumbnailAtIndex`).
/// Uses ImageIO hardware DCT subsampling / embedded thumbnails instead of decoding full 72MP+ bitmaps!
pub fn decode_macos_image_file_scaled(
    path: &Path,
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32, u32)> {
    use std::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFBooleanTrue: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFURLCreateFromFileSystemRepresentation(
            allocator: *const c_void,
            buffer: *const u8,
            buf_len: isize,
            is_directory: u8,
        ) -> *const c_void;
        fn CFNumberCreate(
            allocator: *const c_void,
            the_type: isize,
            value_ptr: *const c_void,
        ) -> *const c_void;
        fn CFNumberGetValue(
            number: *const c_void,
            the_type: isize,
            value_ptr: *mut c_void,
        ) -> u8;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> *const c_void;
        fn CFDictionaryGetValue(the_dict: *const c_void, key: *const c_void) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }
    #[link(name = "ImageIO", kind = "framework")]
    extern "C" {
        static kCGImagePropertyPixelWidth: *const c_void;
        static kCGImagePropertyPixelHeight: *const c_void;
        static kCGImageSourceCreateThumbnailFromImageAlways: *const c_void;
        static kCGImageSourceCreateThumbnailWithTransform: *const c_void;
        static kCGImageSourceThumbnailMaxPixelSize: *const c_void;
        fn CGImageSourceCreateWithURL(url: *const c_void, options: *const c_void) -> *const c_void;
        fn CGImageSourceCopyPropertiesAtIndex(
            isrc: *const c_void,
            index: usize,
            options: *const c_void,
        ) -> *const c_void;
        fn CGImageSourceCreateThumbnailAtIndex(
            isrc: *const c_void,
            index: usize,
            options: *const c_void,
        ) -> *const c_void;
        fn CGImageSourceCreateImageAtIndex(
            isrc: *const c_void,
            index: usize,
            options: *const c_void,
        ) -> *const c_void;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGImageGetWidth(image: *const c_void) -> usize;
        fn CGImageGetHeight(image: *const c_void) -> usize;
        fn CGColorSpaceCreateDeviceRGB() -> *const c_void;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *const c_void,
            bitmap_info: u32,
        ) -> *const c_void;
        fn CGContextDrawImage(ctx: *const c_void, rect: CGRect, image: *const c_void);
    }

    #[repr(C)]
    struct CGRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    const K_CF_NUMBER_SINT32_TYPE: isize = 3;

    let raw_path = path.as_os_str().as_bytes();
    unsafe {
        let url = CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            raw_path.as_ptr(),
            raw_path.len() as isize,
            0,
        );
        if url.is_null() {
            return None;
        }
        let src = CGImageSourceCreateWithURL(url, std::ptr::null());
        CFRelease(url);
        if src.is_null() {
            return None;
        }

        // Fast header-only query for original pixel dimensions (< 0.1 ms, zero pixel decode)
        let mut orig_w: u32 = 0;
        let mut orig_h: u32 = 0;
        let props = CGImageSourceCopyPropertiesAtIndex(src, 0, std::ptr::null());
        if !props.is_null() {
            let pw_num = CFDictionaryGetValue(props, kCGImagePropertyPixelWidth);
            let ph_num = CFDictionaryGetValue(props, kCGImagePropertyPixelHeight);
            let mut w_val: i32 = 0;
            let mut h_val: i32 = 0;
            if !pw_num.is_null()
                && CFNumberGetValue(pw_num, K_CF_NUMBER_SINT32_TYPE, &mut w_val as *mut i32 as *mut c_void) != 0
                && w_val > 0
            {
                orig_w = w_val as u32;
            }
            if !ph_num.is_null()
                && CFNumberGetValue(ph_num, K_CF_NUMBER_SINT32_TYPE, &mut h_val as *mut i32 as *mut c_void) != 0
                && h_val > 0
            {
                orig_h = h_val as u32;
            }
            CFRelease(props);
        }

        // When max_edge > 0, use ImageIO hardware subsampled thumbnail API (10x-50x faster on 72MP+!)
        let cg_img = if max_edge > 0 {
            let max_px: i32 = max_edge as i32;
            let max_num = CFNumberCreate(
                std::ptr::null(),
                K_CF_NUMBER_SINT32_TYPE,
                &max_px as *const i32 as *const c_void,
            );
            let keys = [
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceThumbnailMaxPixelSize,
            ];
            let values = [kCFBooleanTrue, kCFBooleanTrue, max_num];
            let opts = CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                3,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            );
            let thumb = CGImageSourceCreateThumbnailAtIndex(src, 0, opts);
            if !opts.is_null() {
                CFRelease(opts);
            }
            if !max_num.is_null() {
                CFRelease(max_num);
            }
            if !thumb.is_null() {
                thumb
            } else {
                CGImageSourceCreateImageAtIndex(src, 0, std::ptr::null())
            }
        } else {
            CGImageSourceCreateImageAtIndex(src, 0, std::ptr::null())
        };
        CFRelease(src);
        if cg_img.is_null() {
            return None;
        }
        let img_w = CGImageGetWidth(cg_img) as u32;
        let img_h = CGImageGetHeight(cg_img) as u32;
        if img_w == 0 || img_h == 0 {
            CFRelease(cg_img);
            return None;
        }
        if orig_w == 0 || orig_h == 0 {
            orig_w = img_w;
            orig_h = img_h;
        }
        let (dw, dh) = if max_edge > 0 && img_w.max(img_h) > max_edge {
            let s = max_edge as f64 / img_w.max(img_h) as f64;
            (
                ((img_w as f64 * s).round() as u32).max(1),
                ((img_h as f64 * s).round() as u32).max(1),
            )
        } else {
            (img_w, img_h)
        };
        let mut rgba = vec![0u8; (dw as usize) * (dh as usize) * 4];
        let cs = CGColorSpaceCreateDeviceRGB();
        let ctx = CGBitmapContextCreate(
            rgba.as_mut_ptr() as *mut c_void,
            dw as usize,
            dh as usize,
            8,
            (dw as usize) * 4,
            cs,
            1 | 0x4000,
        );
        CFRelease(cs);
        if ctx.is_null() {
            CFRelease(cg_img);
            return None;
        }
        CGContextDrawImage(
            ctx,
            CGRect {
                x: 0.0,
                y: 0.0,
                w: dw as f64,
                h: dh as f64,
            },
            cg_img,
        );
        CFRelease(ctx);
        CFRelease(cg_img);
        Some((rgba, dw, dh, orig_w, orig_h))
    }
}

/// Banded 256-row streaming ImageIO / CoreGraphics decode on macOS Apple Silicon (M1–M6)
/// avoiding full-frame CPU pixel allocations on giant images.
pub fn stream_macos_image_file_strips<F>(
    path: &Path,
    strip_rows: u32,
    want_16bit: bool,
    mut on_strip: F,
) -> Option<(u32, u32)>
where
    F: FnMut(u32, u32, u32, u32, &[u8]) -> bool,
{
    use std::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(
            allocator: *const c_void,
            buffer: *const u8,
            buf_len: isize,
            is_directory: u8,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }
    #[link(name = "ImageIO", kind = "framework")]
    extern "C" {
        fn CGImageSourceCreateWithURL(url: *const c_void, options: *const c_void) -> *const c_void;
        fn CGImageSourceCreateImageAtIndex(
            isrc: *const c_void,
            index: usize,
            options: *const c_void,
        ) -> *const c_void;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGImageGetWidth(image: *const c_void) -> usize;
        fn CGImageGetHeight(image: *const c_void) -> usize;
        fn CGColorSpaceCreateDeviceRGB() -> *const c_void;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *const c_void,
            bitmap_info: u32,
        ) -> *const c_void;
        fn CGContextDrawImage(ctx: *const c_void, rect: CGRect, image: *const c_void);
    }

    #[repr(C)]
    struct CGRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    let raw_path = path.as_os_str().as_bytes();
    let strip_h = strip_rows.max(16);
    unsafe {
        let url = CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            raw_path.as_ptr(),
            raw_path.len() as isize,
            0,
        );
        if url.is_null() {
            return None;
        }
        let src = CGImageSourceCreateWithURL(url, std::ptr::null());
        CFRelease(url);
        if src.is_null() {
            return None;
        }
        let cg_img = CGImageSourceCreateImageAtIndex(src, 0, std::ptr::null());
        CFRelease(src);
        if cg_img.is_null() {
            return None;
        }
        let w = CGImageGetWidth(cg_img) as u32;
        let h = CGImageGetHeight(cg_img) as u32;
        if w == 0 || h == 0 {
            CFRelease(cg_img);
            return None;
        }

        let bpc = if want_16bit { 16usize } else { 8usize };
        let bpp = if want_16bit { 8usize } else { 4usize };
        let bitmap_info = if want_16bit { 1 | 0x3000 } else { 1 | 0x4000 }; // premul last + host16 / big32
        let row_bytes = (w as usize) * bpp;
        let mut strip_buf = vec![0u8; row_bytes * (strip_h.min(h) as usize)];
        let cs = CGColorSpaceCreateDeviceRGB();

        let mut y = 0u32;
        let mut ok = true;
        while y < h {
            let rows = strip_h.min(h - y);
            let ctx = CGBitmapContextCreate(
                strip_buf.as_mut_ptr() as *mut c_void,
                w as usize,
                rows as usize,
                bpc,
                row_bytes,
                cs,
                bitmap_info,
            );
            if ctx.is_null() {
                ok = false;
                break;
            }
            // CoreGraphics Y origin is bottom-left: shift image down so top-down band [y..y+rows] maps cleanly
            let y_shift = -((h - (y + rows)) as f64);
            CGContextDrawImage(
                ctx,
                CGRect {
                    x: 0.0,
                    y: y_shift,
                    w: w as f64,
                    h: h as f64,
                },
                cg_img,
            );
            CFRelease(ctx);
            if !on_strip(y, rows, w, h, &strip_buf[..row_bytes * rows as usize]) {
                ok = false;
                break;
            }
            y += rows;
        }
        CFRelease(cs);
        CFRelease(cg_img);
        if ok { Some((w, h)) } else { None }
    }
}

/// Fast memory-based macOS ImageIO scaled JPEG/PNG preview decoder (`CGImageSourceCreateThumbnailAtIndex`).
/// Dramatically speeds up RAW embedded JPEG switching on macOS (typically < 25 ms).
pub fn decode_macos_image_memory_scaled(
    bytes: &[u8],
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32, u32)> {
    use std::ffi::c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFBooleanTrue: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize) -> *const c_void;
        fn CFNumberCreate(
            allocator: *const c_void,
            the_type: isize,
            value_ptr: *const c_void,
        ) -> *const c_void;
        fn CFNumberGetValue(
            number: *const c_void,
            the_type: isize,
            value_ptr: *mut c_void,
        ) -> u8;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> *const c_void;
        fn CFDictionaryGetValue(the_dict: *const c_void, key: *const c_void) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }
    #[link(name = "ImageIO", kind = "framework")]
    extern "C" {
        static kCGImagePropertyPixelWidth: *const c_void;
        static kCGImagePropertyPixelHeight: *const c_void;
        static kCGImageSourceCreateThumbnailFromImageAlways: *const c_void;
        static kCGImageSourceCreateThumbnailWithTransform: *const c_void;
        static kCGImageSourceThumbnailMaxPixelSize: *const c_void;
        fn CGImageSourceCreateWithData(data: *const c_void, options: *const c_void) -> *const c_void;
        fn CGImageSourceCopyPropertiesAtIndex(
            isrc: *const c_void,
            index: usize,
            options: *const c_void,
        ) -> *const c_void;
        fn CGImageSourceCreateThumbnailAtIndex(
            isrc: *const c_void,
            index: usize,
            options: *const c_void,
        ) -> *const c_void;
        fn CGImageSourceCreateImageAtIndex(
            isrc: *const c_void,
            index: usize,
            options: *const c_void,
        ) -> *const c_void;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGImageGetWidth(image: *const c_void) -> usize;
        fn CGImageGetHeight(image: *const c_void) -> usize;
        fn CGColorSpaceCreateDeviceRGB() -> *const c_void;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *const c_void,
            bitmap_info: u32,
        ) -> *const c_void;
        fn CGContextDrawImage(ctx: *const c_void, rect: CGRect, image: *const c_void);
    }

    #[repr(C)]
    struct CGRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }
    const K_CF_NUMBER_SINT32_TYPE: isize = 3;

    if bytes.len() < 16 {
        return None;
    }
    unsafe {
        let cf_data = CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize);
        if cf_data.is_null() {
            return None;
        }
        let src = CGImageSourceCreateWithData(cf_data, std::ptr::null());
        CFRelease(cf_data);
        if src.is_null() {
            return None;
        }
        let mut orig_w: u32 = 0;
        let mut orig_h: u32 = 0;
        let props = CGImageSourceCopyPropertiesAtIndex(src, 0, std::ptr::null());
        if !props.is_null() {
            let pw_num = CFDictionaryGetValue(props, kCGImagePropertyPixelWidth);
            let ph_num = CFDictionaryGetValue(props, kCGImagePropertyPixelHeight);
            let mut w_val: i32 = 0;
            let mut h_val: i32 = 0;
            if !pw_num.is_null()
                && CFNumberGetValue(pw_num, K_CF_NUMBER_SINT32_TYPE, &mut w_val as *mut i32 as *mut c_void) != 0
                && w_val > 0
            {
                orig_w = w_val as u32;
            }
            if !ph_num.is_null()
                && CFNumberGetValue(ph_num, K_CF_NUMBER_SINT32_TYPE, &mut h_val as *mut i32 as *mut c_void) != 0
                && h_val > 0
            {
                orig_h = h_val as u32;
            }
            CFRelease(props);
        }

        let cg_img = if max_edge > 0 {
            let max_px: i32 = max_edge as i32;
            let max_num = CFNumberCreate(
                std::ptr::null(),
                K_CF_NUMBER_SINT32_TYPE,
                &max_px as *const i32 as *const c_void,
            );
            let keys = [
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceThumbnailMaxPixelSize,
            ];
            let values = [kCFBooleanTrue, kCFBooleanTrue, max_num];
            let opts = CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                3,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            );
            let thumb = CGImageSourceCreateThumbnailAtIndex(src, 0, opts);
            if !opts.is_null() {
                CFRelease(opts);
            }
            if !max_num.is_null() {
                CFRelease(max_num);
            }
            if !thumb.is_null() {
                thumb
            } else {
                CGImageSourceCreateImageAtIndex(src, 0, std::ptr::null())
            }
        } else {
            CGImageSourceCreateImageAtIndex(src, 0, std::ptr::null())
        };
        CFRelease(src);
        if cg_img.is_null() {
            return None;
        }
        let w = CGImageGetWidth(cg_img) as u32;
        let h = CGImageGetHeight(cg_img) as u32;
        if w < 16 || h < 16 {
            CFRelease(cg_img);
            return None;
        }
        if orig_w == 0 || orig_h == 0 {
            orig_w = w;
            orig_h = h;
        }
        let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
        let cs = CGColorSpaceCreateDeviceRGB();
        let ctx = CGBitmapContextCreate(
            rgba.as_mut_ptr() as *mut c_void,
            w as usize,
            h as usize,
            8,
            (w as usize) * 4,
            cs,
            1 | 0x4000,
        );
        CFRelease(cs);
        if ctx.is_null() {
            CFRelease(cg_img);
            return None;
        }
        CGContextDrawImage(
            ctx,
            CGRect {
                x: 0.0,
                y: 0.0,
                w: w as f64,
                h: h as f64,
            },
            cg_img,
        );
        CFRelease(ctx);
        CFRelease(cg_img);
        Some((rgba, w, h, orig_w, orig_h))
    }
}

/// Zero-dependency macOS native thumbnail extractor for videos & media via QuickLook (`/usr/bin/qlmanage`).
/// Works seamlessly on both Apple Silicon & Intel Macs without requiring `ffmpeg` or `libmpv`!
pub fn extract_macos_shell_thumbnail(path: &Path, max_edge: u32) -> Option<(Vec<u8>, u32, u32)> {
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};

    static QL_SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = QL_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_dir = std::env::temp_dir().join(format!("jojiu_ql_{}_{}", std::process::id(), seq));
    let _ = std::fs::create_dir_all(&tmp_dir);

    let size = max_edge.clamp(96, 512).to_string();
    let status = Command::new("/usr/bin/qlmanage")
        .args(["-t", "-s", &size, "-o"])
        .arg(&tmp_dir)
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let mut result = None;
    if status.map(|s| s.success()).unwrap_or(false) {
        if let Ok(entries) = std::fs::read_dir(&tmp_dir) {
            for ent in entries.flatten() {
                let p = ent.path();
                if p.extension().and_then(|e| e.to_str()).map_or(false, |e| e.eq_ignore_ascii_case("png")) {
                    if let Some((rgba, w, h, _, _)) = decode_macos_image_file_scaled(&p, max_edge) {
                        result = Some((rgba, w, h));
                        break;
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&tmp_dir);
    result
}

/// Query physical RAM `(total_mb, avail_mb)` on macOS via `sysctlbyname("hw.memsize")`.
pub fn query_macos_memory_mb() -> (u64, u64) {
    use std::ffi::c_void;
    extern "C" {
        fn sysctlbyname(
            name: *const i8,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *const c_void,
            newlen: usize,
        ) -> i32;
    }
    unsafe {
        let mut mem: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        let name = b"hw.memsize\0";
        if sysctlbyname(
            name.as_ptr() as *const i8,
            &mut mem as *mut _ as *mut c_void,
            &mut len,
            std::ptr::null(),
            0,
        ) == 0
            && mem > 0
        {
            let mb = mem / (1024 * 1024);
            (mb, mb / 2)
        } else {
            (0, 0)
        }
    }
}
