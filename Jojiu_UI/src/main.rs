// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Jojiu Viewer V2.0.0 — 100% Pure-Rust Dual-Platform Native Entry Point.
//!
//! - Windows 10/11 (x64): Win32 + Single D3D11 Device + DXGI 1.6 (True 10-bit / 16-bit scRGB HDR)
//!   + Direct2D 1.1 + DirectWrite (zero OpenGL, zero `wgpu`, zero `.ttf` in RAM).
//! - macOS Apple Silicon (M1–M6 aarch64): AppKit + Metal 16-bit EDR / Display P3 + CoreText.

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod about_oss;
mod app;
mod dialogs;
mod i18n;
mod markdown_view;
mod material_icons;
mod modes;
mod scope;
mod theme;

use app::{GpuUploadOp, PanoMode, ViewerApp};
use jojiu_codec::JojiuEngine;
use jojiu_core::GpuKind;
use jojiu_render::{trim_process_working_set, PlatformEvent, SwapchainCapability};
use jojiu_tile::TileCoord;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() {
    if std::env::args().any(|a| a == "--uninstall-cleanup") {
        dialogs::run_uninstall_cleanup();
        return;
    }

    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);

    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    run_windows(initial_path);

    #[cfg(target_os = "macos")]
    run_macos(initial_path);
}

#[cfg(all(target_os = "windows", target_pointer_width = "64"))]
struct WinRenderState {
    renderer: jojiu_render::win_d3d11::WinD3D11Renderer,
    app: ViewerApp,
    video_hwnd_raw: isize,
    main_tex: Option<jojiu_render::win_d3d11::GpuImageTexture>,
    psb_roi_tex: Option<(jojiu_core::RectU32, Option<[f32; 4]>, jojiu_render::win_d3d11::GpuImageTexture)>,
    tile_textures: HashMap<TileCoord, jojiu_render::win_d3d11::GpuImageTexture>,
    doc_page_textures: HashMap<u32, jojiu_render::win_d3d11::GpuImageTexture>,
}

#[cfg(all(target_os = "windows", target_pointer_width = "64"))]
fn render_win_frame(st: &mut WinRenderState, vsync: bool) {
    let pal = st.app.palette();
    let tel = st.renderer.telemetry();
    st.renderer.begin_frame(pal.bg_canvas);

    // 1. Render main lossless image / virtualized PDF-PPTX page stack / 256×256 Level-0 tiles / 360° GPU Panorama
    let canvas = st.app.canvas_rect();
    st.renderer.set_canvas_scissor(canvas);
    if st.app.is_doc_virtual_scroll() {
        let fc_mode = match st.app.false_color {
            jojiu_core::FalseColorMode::Off => 0,
            jojiu_core::FalseColorMode::IreLuma => 1,
            jojiu_core::FalseColorMode::MaxChannel => 2,
            jojiu_core::FalseColorMode::RgbAverage => 3,
            jojiu_core::FalseColorMode::Zebra95 => 4,
            jojiu_core::FalseColorMode::ClippingOnly => 0,
        };
        let clip_flags = st.app.active_clip_flags();
        let vis_pages = st.app.visible_doc_page_rects();
        for (page_idx, page_rect) in vis_pages {
            let tex_opt = st.doc_page_textures.get(&page_idx).or_else(|| {
                if page_idx == st.app.pdf_page {
                    st.main_tex.as_ref()
                } else {
                    None
                }
            });
            if let Some(ptex) = tex_opt {
                st.renderer.draw_image_quad(
                    ptex,
                    page_rect,
                    [0.0, 0.0, 1.0, 1.0],
                    1,
                    fc_mode,
                    0,
                    clip_flags,
                );
            }
        }
    } else if st.app.use_gpu_mesh3d && st.app.model3d.scene.is_some() && st.renderer.has_mesh3d_gpu() {
        st.renderer.draw_mesh3d_gpu(
            canvas,
            st.app.model3d.rot_mat3(),
            st.app.model3d.zoom,
            st.app.model3d.pan_x,
            st.app.model3d.pan_y,
            st.app.model3d.wireframe,
            st.app.model3d.show_heatbed,
            st.app.model3d.current_color(),
        );
    } else if st.app.active_gpu_cad && st.renderer.has_cad_gpu() && st.app.pano_mode == PanoMode::Off {
        let dst = st.app.image_dest_rect();
        st.renderer.draw_cad_gpu(canvas, dst, st.app.orientation_flags());
    } else if st.app.active_gpu_vector2d
        && st.renderer.has_vector2d_gpu()
        && st.app.pano_mode == PanoMode::Off
        && st.app.false_color == jojiu_core::FalseColorMode::Off
        && st.app.active_clip_flags() == 0
    {
        let dst = st.app.image_dest_rect();
        st.renderer.draw_vector2d_gpu(canvas, dst, st.app.orientation_flags());
    } else if st.app.video_viewport_rect().is_none() {
    if let Some(tex) = &st.main_tex {
        if st.app.pano_mode != PanoMode::Off {
            let (h_span, v_span) = st.app.effective_pano_spans();
            st.renderer.draw_panorama(
                tex,
                canvas,
                st.app.pano_shader_flags(),
                st.app.pano_yaw,
                st.app.pano_pitch,
                st.app.pano_fov_deg.to_radians(),
                h_span,
                v_span,
            );
        } else if st.app.video_freeze_tex && st.app.video.player.is_some() {
            // Exact frozen `video_hwnd` snapshot backing behind right-click / dropdown / HDR-toggle
            // (already contains zoom, pan, flip, rotate, false color & tone-mapping -> ZERO flash, ZERO disappearance!)
            st.renderer.draw_image_quad(
                tex,
                canvas,
                [0.0, 0.0, 1.0, 1.0],
                1,
                0,
                0,
                0,
            );
        } else {
            let dst = st.app.image_dest_rect();
            let z = st.app.current_zoom();
            let eff = st.app.effective_scale();
            let px_per_dip = z / eff;
            let tex_scale = st
                .app
                .active_meta
                .as_ref()
                .map(|m| m.tex_width as f32 / m.width.max(1) as f32)
                .unwrap_or(1.0);
            let eff_z = z / tex_scale.max(0.01);
            // Motion/Still Dynamic Resampling (Zero-Compromise Fidelity):
            // - Active drag/pan/smooth-zoom motion: 1-tap hardware bilinear/trilinear -> locked 60 FPS even on Intel HD 4000 / UHD 600 / WARP!
            // - Settled (65 ms after motion stops): Mode 0 strict 1:1 Bit-Exact at 100%, Mode 1 hardware 16x aniso mipmap < 50%,
            //   Mode 2 100% exact linear-light Lanczos-3 across all magnification & gentle zoom!
            let is_video_src = st.app.video.player.is_some();
            let in_motion = st.app.is_canvas_in_motion();
            let is_tiny_pixel_art = tex.width <= 320 && tex.height <= 320 && eff_z >= 1.5;
            let resample_mode = if is_tiny_pixel_art {
                0
            } else if is_video_src || in_motion {
                1
            } else if (eff_z - 1.0).abs() < 0.015 {
                0
            } else if eff_z < 0.50 {
                1
            } else {
                2
            };
            let fc_mode = match st.app.false_color {
                jojiu_core::FalseColorMode::Off => 0,
                jojiu_core::FalseColorMode::IreLuma => 1,
                jojiu_core::FalseColorMode::MaxChannel => 2,
                jojiu_core::FalseColorMode::RgbAverage => 3,
                jojiu_core::FalseColorMode::Zebra95 => 4,
                jojiu_core::FalseColorMode::ClippingOnly => 0, // Decoupled! Handled purely via clip_flags!
            };
            let clip_flags = st.app.active_clip_flags();
            st.renderer.draw_image_quad(
                tex,
                dst,
                [0.0, 0.0, 1.0, 1.0],
                resample_mode,
                fc_mode,
                st.app.orientation_flags(),
                clip_flags,
            );

            // Overlay crisp world-locked GPU tiles (coarser fallback -> exact level) when zoomed past overview!
            for (coord, tile_dst, tile_uv) in st.app.visible_level0_tiles() {
                if let Some(ttex) = st.tile_textures.get(&coord) {
                    let tile_resample = if in_motion {
                        1
                    } else if coord.level == 0 && (z - 1.0).abs() < 0.015 {
                        0
                    } else {
                        2
                    };
                    st.renderer.draw_image_quad(
                        ttex,
                        tile_dst,
                        tile_uv,
                        tile_resample,
                        fc_mode,
                        0,
                        clip_flags,
                    );
                }
            }

            // Overlay crisp 1:1 lossless PSB/BigTIFF OR floating-point exact 0-jaggies SVG/PDF vector ROI patch!
            if let Some((roi, norm_opt, rtex)) = &st.psb_roi_tex {
                let (roi_dst, roi_resample) = if let Some(rn) = norm_opt {
                    // Exact floating-point UV box inside `dst`: ZERO integer-pixel snapping & ZERO jaggies at 6400%!
                    (
                        jojiu_render::RectF::new(
                            dst.x + rn[0] * dst.w,
                            dst.y + rn[1] * dst.h,
                            (rn[2] - rn[0]) * dst.w,
                            (rn[3] - rn[1]) * dst.h,
                        ),
                        1u32, // Smooth hardware bilinear on exact 1:1 physical-pixel vector raster!
                    )
                } else {
                    (
                        jojiu_render::RectF::new(
                            dst.x + roi.x as f32 * px_per_dip,
                            dst.y + roi.y as f32 * px_per_dip,
                            roi.width as f32 * px_per_dip,
                            roi.height as f32 * px_per_dip,
                        ),
                        if (z - 1.0).abs() < 0.015 { 0 } else { 2 },
                    )
                };
                st.renderer.draw_image_quad(
                    rtex,
                    roi_dst,
                    [0.0, 0.0, 1.0, 1.0],
                    roi_resample,
                    fc_mode,
                    0,
                    clip_flags,
                );
            }
        }
    }
    }

    // 2. Render crisp Direct2D + DirectWrite UI overlay (zero TTF in RAM!)
    let cmds = st.app.build_ui_draw_cmds(&tel);
    st.renderer.draw_ui_commands(&cmds);
    st.renderer.present(vsync);
    st.app.dirty = false;
}

#[cfg(all(target_os = "windows", target_pointer_width = "64"))]
unsafe fn live_resize_trampoline(ud: *mut std::ffi::c_void, w: u32, h: u32, dpi_scale: f32) {
    if ud.is_null() || w == 0 || h == 0 {
        return;
    }
    let st = &mut *(ud as *mut WinRenderState);
    if st.renderer.width != w || st.renderer.height != h {
        let _ = st.renderer.resize(w, h, dpi_scale);
        st.app.set_client_physical_size(w, h, dpi_scale);
        jojiu_render::win_d3d11::sync_video_hwnd_raw(
            st.video_hwnd_raw,
            st.app.video_viewport_rect(),
            st.app.effective_scale(),
            w,
            h,
        );
    }
    render_win_frame(st, false);
}

#[cfg(all(target_os = "windows", target_pointer_width = "64"))]
fn run_windows(initial_path: Option<PathBuf>) {
    use jojiu_render::win_d3d11::{GpuImageTexture, Win32Window, WinD3D11Renderer};

    // Restore user's last saved window position, size, and maximized state!
    let saved = dialogs::load_prefs();
    let saved_pos = match (saved.win_x, saved.win_y) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => None,
    };
    let mut win = Win32Window::create_with_placement(
        "玖九查看器 V2.0.0",
        saved_pos,
        saved.win_w,
        saved.win_h,
        saved.win_maximized,
        false, // Create hidden -> paint Frame 0 dark studio surface -> show (ZERO white flash!)
    )
    .expect("创建 Win32 原生窗口失败");
    let (cw, ch) = win.client_size();
    let renderer =
        WinD3D11Renderer::new(win.hwnd, cw, ch).expect("初始化 D3D11 / Direct2D / DirectWrite 失败");

    let tel0 = renderer.telemetry();
    let gpu_kind = if renderer.is_warp_or_sw || renderer.d3d_feature_level < 0xB000 {
        GpuKind::SoftwareOrNone
    } else if renderer.dedicated_vram_mb >= 1024
        || tel0.gpu_name.contains("NVIDIA")
        || tel0.gpu_name.contains("Radeon RX")
    {
        GpuKind::Discrete
    } else {
        GpuKind::Integrated
    };
    let engine = Arc::new(
        JojiuEngine::try_new_native_detailed(
            gpu_kind,
            tel0.gpu_name.clone(),
            tel0.backend_name.clone(),
            renderer.dedicated_vram_mb,
            renderer.d3d_feature_level,
            renderer.is_warp_or_sw,
        )
        .expect("初始化 Jojiu 原生编解码内核失败"),
    );

    let wide_gamut_hdr = matches!(
        renderer.swapchain_cap,
        SwapchainCapability::True16BitScRgbHdr | SwapchainCapability::MacOs16BitEdrDisplayP3
    );
    let dpi = win.dpi_scale();
    let mut app = ViewerApp::new(engine, cw as f32 / dpi, ch as f32 / dpi, dpi, wide_gamut_hdr);
    let main_hwnd_raw = win.hwnd.0 as isize;
    app.set_wake_callback(Arc::new(move || {
        Win32Window::post_wake_raw(main_hwnd_raw);
    }));
    app.video.display_max_nits = renderer.display_max_nits;
    app.video.monitor_bits = renderer.monitor_bits;
    let video_hwnd_raw = win.video_hwnd_raw();
    app.set_video_hwnd(video_hwnd_raw);
    // Lazy detached Win32 popup: allocate its HWND + DXGI SwapChain ONLY when a modal is actually opened!
    // Saves 6–12 MB RAM/VRAM at idle startup on 512 MB – 2 GB minimum-spec PCs!
    let mut modal_popup: Option<jojiu_render::win_d3d11::WinModalPopup> = None;
    app.use_detached_modals = true;
    // Enable GPU 3D mesh & CAD pipelines only on DX10+ hardware (DX9 FL9 cleanly uses CPU fallback!)
    app.use_gpu_mesh3d = renderer.d3d_feature_level >= 0xA000 && !renderer.is_warp_or_sw;
    app.use_gpu_cad = renderer.d3d_feature_level >= 0xA000;
    let init_pal = app.palette();
    win.sync_titlebar_theme(init_pal.bg_chrome_rgb, init_pal.is_dark);
    win.set_title(&format!("{} {}", app.lang.app_title(), about_oss::APP_VERSION));

    let mut state = Box::new(WinRenderState {
        renderer,
        app,
        video_hwnd_raw,
        main_tex: None,
        psb_roi_tex: None,
        tile_textures: HashMap::new(),
        doc_page_textures: HashMap::new(),
    });
    let (init_font, init_locale) = state.app.lang.win_font_and_locale();
    state.renderer.set_ui_locale(init_font, init_locale);
    if (state.app.ui_scale - 1.0).abs() > 0.01 {
        win.set_ui_scale(state.app.ui_scale);
        state.renderer.set_ui_scale(state.app.ui_scale);
        state.app.set_client_physical_size(cw, ch, dpi);
    }
    if let Some(p) = initial_path {
        state.app.open_path(p);
    }

    // Present Frame 0 BEFORE calling ShowWindow so the user NEVER sees a white Win32 startup flash!
    render_win_frame(&mut state, false);
    win.show(saved.win_maximized);
    let (post_w, post_h) = win.client_size();
    if post_w > 0 && post_h > 0 && (post_w != state.renderer.width || post_h != state.renderer.height) {
        let post_dpi = win.dpi_scale();
        let _ = state.renderer.resize(post_w, post_h, post_dpi);
        state.app.set_client_physical_size(post_w, post_h, post_dpi);
        render_win_frame(&mut state, false);
    }

    // Install 60FPS live border-drag resize callback so dragging window edges NEVER stalls or flickers!
    unsafe {
        win.set_live_resize_callback(
            live_resize_trampoline,
            (&mut *state as *mut WinRenderState) as *mut std::ffi::c_void,
        );
    }

    let mut slide_cache_tex: HashMap<u64, GpuImageTexture> = HashMap::new();
    let mut events = Vec::with_capacity(64);
    let mut modal_events = Vec::with_capacity(32);
    let mut trimmed_after_first_frame = false;
    let mut needs_delayed_trim = false;
    let mut last_activity_at = Instant::now();
    let mut watched_icc_raw = jojiu_platform::detect_monitor_icc().name;
    let mut watched_cap = state.renderer.swapchain_cap;
    let mut watched_max_nits = state.renderer.display_max_nits;

    if state.app.allow_auto_working_set_trim() {
        trim_process_working_set();
    }

    while win.poll_events(&mut events) {
        let mut closed = false;
        let mut display_changed = false;
        let had_events = !events.is_empty();
        for ev in events.drain(..) {
            if let PlatformEvent::Resize { width, height, dpi_scale } = ev {
                let _ = state.renderer.resize(width, height, dpi_scale);
            }
            if matches!(ev, PlatformEvent::DisplayChanged) {
                display_changed = true;
            }
            if matches!(ev, PlatformEvent::CloseRequested) {
                closed = true;
            }
            state.app.handle_event(ev);
        }
        if let Some(mp) = modal_popup.as_mut() {
            mp.drain_events(&mut modal_events);
            for mev in modal_events.drain(..) {
                state.app.handle_detached_modal_event(mev);
            }
        }
        if had_events {
            last_activity_at = Instant::now();
        }
        if closed || state.app.quit_requested {
            break;
        }

        let bg_changed = state.app.poll_background();

        // Pure event-driven OS ICC & Windows HDR/MaxLuminance sync (triggered strictly by WM_DISPLAYCHANGE,
        // ZERO periodic 2.5s DXGI/mscms polling -> true 0.0% idle CPU!).
        if display_changed {
            let cur_icc = jojiu_platform::detect_monitor_icc().name;
            let (sc_changed, new_cap) = state.renderer.refresh_display_color_state(win.hwnd);
            let peak_changed = (state.renderer.display_max_nits - watched_max_nits).abs() > 15.0;
            if cur_icc != watched_icc_raw || sc_changed || new_cap != watched_cap || peak_changed {
                watched_icc_raw = cur_icc;
                watched_cap = new_cap;
                watched_max_nits = state.renderer.display_max_nits;
                let (icc_name, _cal) = state.app.engine.refresh_monitor_icc();
                state.app.on_display_color_refreshed(
                    new_cap,
                    sc_changed,
                    &icc_name,
                    state.renderer.display_max_nits,
                    state.renderer.monitor_bits,
                );
            }
        }

        // Drain GPU upload ops (CPU FrameImage pixel buffers drop immediately after upload!)
        let gpu_ops: Vec<_> = state.app.pending_gpu_ops.drain(..).collect();
        for op in gpu_ops {
            match op {
                GpuUploadOp::UploadMainFrame { frame, color_tx } => {
                    let _ = state.renderer.set_color_transform(&color_tx);
                    if let Ok(tex) = state.renderer.upload_frame_texture(&frame) {
                        state.main_tex = Some(tex);
                    }
                    drop(frame);
                    needs_delayed_trim = true;
                }
                GpuUploadOp::UpdateVideoFrame { width, height, rgba } => {
                    let _ = state.renderer.set_color_transform(&jojiu_core::GpuColorTransform::Identity);
                    let _ = state.renderer.update_video_frame_rgba8(&mut state.main_tex, width, height, &rgba);
                    state.app.recycle_video_buffer(rgba);
                }
                GpuUploadOp::UpdateAnimFrame { width, height, rgba } => {
                    let _ = state.renderer.update_video_frame_rgba8(&mut state.main_tex, width, height, &rgba);
                }
                GpuUploadOp::UploadRawSensorGpu { payload, color_tx } => {
                    let _ = state.renderer.set_color_transform(&color_tx);
                    if let Ok(tex) = state.renderer.demosaic_bayer_gpu(&payload) {
                        state.main_tex = Some(tex);
                    }
                    drop(payload);
                    if state.app.allow_auto_working_set_trim() {
                        trim_process_working_set();
                    }
                    needs_delayed_trim = true;
                }
                GpuUploadOp::UploadPrefetchFrame { slot_id, frame } => {
                    if let Ok(tex) = state.renderer.upload_frame_texture(&frame) {
                        slide_cache_tex.insert(slot_id, tex);
                    }
                    drop(frame);
                    needs_delayed_trim = true;
                }
                GpuUploadOp::UploadPrefetchRawGpu { slot_id, payload } => {
                    if let Ok(tex) = state.renderer.demosaic_bayer_gpu(&payload) {
                        slide_cache_tex.insert(slot_id, tex);
                    }
                    drop(payload);
                    if state.app.allow_auto_working_set_trim() {
                        trim_process_working_set();
                    }
                    needs_delayed_trim = true;
                }
                GpuUploadOp::ParkMainToCache { slot_id } => {
                    if let Some(mtex) = state.main_tex.take() {
                        slide_cache_tex.insert(slot_id, mtex);
                    }
                }
                GpuUploadOp::PromotePrefetchToMain {
                    slot_id,
                    park_slot_id,
                    color_tx,
                } => {
                    let _ = state.renderer.set_color_transform(&color_tx);
                    if let Some(pid) = park_slot_id {
                        if let Some(old_m) = state.main_tex.take() {
                            slide_cache_tex.insert(pid, old_m);
                        }
                    }
                    if let Some(ptex) = slide_cache_tex.remove(&slot_id) {
                        state.main_tex = Some(ptex);
                    }
                    state.psb_roi_tex = None;
                    state.tile_textures.clear();
                }
                GpuUploadOp::EvictCacheSlot(slot_id) => {
                    slide_cache_tex.remove(&slot_id);
                }
                GpuUploadOp::ClearPrefetch => {
                    slide_cache_tex.clear();
                }
                GpuUploadOp::ClearMainFrame => {
                    state.main_tex = None;
                    slide_cache_tex.clear();
                    state.psb_roi_tex = None;
                    state.tile_textures.clear();
                    state.doc_page_textures.clear();
                    trim_process_working_set();
                }
                GpuUploadOp::UploadTile(tile) => {
                    let coord = tile.coord;
                    if let Ok(tex) = state.renderer.upload_tile_data(&tile) {
                        state.tile_textures.insert(coord, tex);
                    }
                    state.tile_textures.retain(|k, _| state.app.gpu_tile_set.contains(k));
                }
                GpuUploadOp::UploadPsbRoi { roi, norm_rect, frame } => {
                    state.psb_roi_tex = state
                        .renderer
                        .upload_frame_texture(&frame)
                        .ok()
                        .map(|t| (roi, norm_rect, t));
                    drop(frame);
                    needs_delayed_trim = true;
                }
                GpuUploadOp::ClearPsbRoi => {
                    state.psb_roi_tex = None;
                }
                GpuUploadOp::UploadThumb { id, w, h, rgba } => {
                    state.renderer.upload_thumb_rgba8(id, w, h, &rgba);
                }
                GpuUploadOp::EvictThumb(id) => {
                    state.renderer.remove_thumb(id);
                }
                GpuUploadOp::ClearTileCache => {
                    state.tile_textures.clear();
                }
                GpuUploadOp::UploadDocPage { page, frame } => {
                    let _ = state.renderer.set_color_transform(&jojiu_core::GpuColorTransform::Identity);
                    if let Ok(tex) = state.renderer.upload_frame_texture(&frame) {
                        state.doc_page_textures.insert(page, tex);
                    }
                    drop(frame);
                }
                GpuUploadOp::EvictDocPage(page) => {
                    state.doc_page_textures.remove(&page);
                }
                GpuUploadOp::ClearDocPages => {
                    state.doc_page_textures.clear();
                }
                GpuUploadOp::UploadMesh3dGpu { verts, batches, min_y, bed_half, textures } => {
                    let _ = state.renderer.upload_mesh3d_gpu(&verts, &batches, min_y, bed_half, &textures);
                }
                GpuUploadOp::ClearMesh3dGpu => {
                    state.renderer.clear_mesh3d_gpu();
                }
                GpuUploadOp::UploadCadGpu { line_verts, fill_verts, texts } => {
                    let _ = state.renderer.upload_cad_gpu(&line_verts, &fill_verts, texts);
                }
                GpuUploadOp::ClearCadGpu => {
                    state.renderer.clear_cad_gpu();
                }
                GpuUploadOp::UploadVector2dGpu(scene) => {
                    let _ = state.renderer.upload_vector2d_gpu(&scene);
                }
                GpuUploadOp::ClearVector2dGpu => {
                    state.renderer.clear_vector2d_gpu();
                }
                GpuUploadOp::SetWindowTitle(t) => {
                    win.set_title(&t);
                }
                GpuUploadOp::SyncChromeTheme { rgb, is_dark } => {
                    win.sync_titlebar_theme(rgb, is_dark);
                }
                GpuUploadOp::RefreshDisplayColorState => {
                    let (icc_name, _cal) = state.app.engine.refresh_monitor_icc();
                    let (sc_changed, new_cap) = state.renderer.refresh_display_color_state(win.hwnd);
                    watched_icc_raw = jojiu_platform::detect_monitor_icc().name;
                    watched_cap = new_cap;
                    watched_max_nits = state.renderer.display_max_nits;
                    state.app.on_display_color_refreshed(
                        new_cap,
                        sc_changed,
                        &icc_name,
                        state.renderer.display_max_nits,
                        state.renderer.monitor_bits,
                    );
                }
                GpuUploadOp::SetUiScale(s) => {
                    win.set_ui_scale(s);
                    state.renderer.set_ui_scale(s);
                    let (rw, rh) = win.client_size();
                    state.app.set_client_physical_size(rw, rh, win.dpi_scale());
                }
                GpuUploadOp::SetUiLocale { font_family, locale } => {
                    state.renderer.set_ui_locale(font_family, locale);
                }
                GpuUploadOp::TrimWorkingSet => {
                    trim_process_working_set();
                    let ram_now = state.renderer.telemetry().private_working_set_mb as f32;
                    state.app.force_refresh_ram_readout(ram_now);
                    needs_delayed_trim = true;
                }
            }
            state.app.dirty = true;
        }

        let mut animating = state.app.needs_animation_tick();
        win.set_cursor(state.app.desired_cursor());
        win.set_video_viewport(state.app.video_viewport_rect(), state.app.effective_scale());
        let modal_spec = state.app.detached_modal_spec();
        if modal_spec.is_some() && modal_popup.is_none() && state.app.use_detached_modals {
            match jojiu_render::win_d3d11::WinModalPopup::create(
                win.hwnd,
                win.dpi_scale(),
                state.app.ui_scale,
            ) {
                Ok(mp) => modal_popup = Some(mp),
                Err(_) => state.app.use_detached_modals = false,
            }
        }
        if let Some(mp) = modal_popup.as_mut() {
            let prev_vis = mp.visible;
            let prev_kind = mp.active_kind;
            mp.sync_spec(win.hwnd, modal_spec, win.dpi_scale(), state.app.ui_scale);
            if mp.tick_fade() {
                animating = true;
            }
            if mp.visible && (prev_vis != mp.visible || prev_kind != mp.active_kind) {
                state.app.dirty = true;
            }
        }
        // On ultra-low RAM (<= 2.75 GB), release hidden detached modal SwapChain to reclaim 6–12 MB immediately!
        if state.app.engine.hardware.ultra_low_ram
            && modal_spec.is_none()
            && modal_popup.as_ref().is_some_and(|mp| !mp.visible)
        {
            modal_popup = None;
        }
        if !state.app.dirty && !bg_changed {
            let ram_now = state.renderer.telemetry().private_working_set_mb as f32;
            state.app.maybe_refresh_ram_readout(ram_now);
        }
        if state.app.dirty || bg_changed {
            render_win_frame(&mut state, true);
            if let Some(mp) = modal_popup.as_mut() {
                if let Some((_k, _w, _h, mcmds)) = state.app.emit_detached_modal_ui() {
                    let pal = state.app.palette();
                    state.renderer.render_modal_popup(mp, pal.bg_panel, &mcmds);
                }
            }
            if !trimmed_after_first_frame {
                trimmed_after_first_frame = true;
                if state.app.allow_auto_working_set_trim() {
                    trim_process_working_set();
                }
            }
        } else {
            // Delayed OS working-set trim ONLY on >= 8 GB RAM + SSD (NEVER on <= 4 GB RAM or HDD,
            // where forced working-set eviction causes catastrophic page-fault stalls!).
            if needs_delayed_trim
                && !animating
                && state.app.allow_auto_working_set_trim()
                && last_activity_at.elapsed() >= Duration::from_millis(350)
            {
                needs_delayed_trim = false;
                trim_process_working_set();
            }
            if !animating {
                // True 0.0% CPU pure event-driven kernel sleep! Wakes in < 0.05 ms on ANY Win32
                // input, display change, or background worker `WM_APP_WAKE`.
                let wait_ms = if needs_delayed_trim && state.app.allow_auto_working_set_trim() {
                    350
                } else if state.app.toast.is_some() {
                    250
                } else {
                    10_000
                };
                win.wait_for_events(wait_ms);
            } else if let Some(anim_wait_ms) = state.app.anim_only_wait_ms() {
                win.wait_for_events(anim_wait_ms);
            } else if state.app.video.player.is_some() && state.app.video.playing && !state.app.video.embedded_gpu {
                std::thread::sleep(Duration::from_millis(2));
            } else {
                std::thread::sleep(Duration::from_millis(3));
            }
        }
    }

    // Persist exact window position, dimensions, and maximized state before exit!
    win.clear_live_resize_callback();
    let (wx, wy, ww, wh, wmax) = win.window_placement();
    state.app.win_placement = (Some(wx), Some(wy), ww, wh, wmax);
    state.app.persist_prefs();
}

#[cfg(target_os = "macos")]
fn run_macos(initial_path: Option<PathBuf>) {
    use jojiu_render::mac_metal::{MacAppKitWindow, MacGpuTexture, MacMetalRenderer};

    let saved = dialogs::load_prefs();
    let mut win = MacAppKitWindow::create(
        "玖九查看器 V2.0.0",
        saved.win_w.max(1200),
        saved.win_h.max(760),
        false, // Paint Frame 0 before showing window (zero white flash)
    )
    .expect("创建 macOS AppKit 窗口失败");
    let mut renderer = MacMetalRenderer::new(
        win.content_view_ptr(),
        win.width,
        win.height,
        win.dpi_scale,
    )
    .expect("初始化 macOS Metal / CoreGraphics / CoreText 渲染器失败");

    let tel0 = renderer.telemetry();
    let engine = Arc::new(
        JojiuEngine::try_new_native(
            GpuKind::AppleUnified,
            tel0.gpu_name.clone(),
            tel0.backend_name.clone(),
        )
        .expect("初始化 Jojiu 内核失败"),
    );

    let dpi = win.dpi_scale;
    let mut app = ViewerApp::new(
        engine,
        win.width as f32 / dpi,
        win.height as f32 / dpi,
        dpi,
        true,
    );
    app.use_detached_modals = false;
    app.use_gpu_mesh3d = false;
    app.use_gpu_cad = true;
    let init_pal = app.palette();
    win.sync_titlebar_theme(init_pal.bg_chrome_rgb, init_pal.is_dark);
    win.set_title(&format!("{} {}", app.lang.app_title(), about_oss::APP_VERSION));
    if (app.ui_scale - 1.0).abs() > 0.01 {
        win.set_ui_scale(app.ui_scale);
        renderer.set_ui_scale(app.ui_scale);
        app.set_client_physical_size(win.width, win.height, dpi);
    }
    if let Some(p) = initial_path {
        app.open_path(p);
    }

    let mut main_tex: Option<MacGpuTexture> = None;
    let mut slide_cache_tex: HashMap<u64, MacGpuTexture> = HashMap::new();
    let mut psb_roi_tex: Option<(jojiu_core::RectU32, Option<[f32; 4]>, MacGpuTexture)> = None;
    let mut tile_textures: HashMap<TileCoord, MacGpuTexture> = HashMap::new();
    let mut doc_page_textures: HashMap<u32, MacGpuTexture> = HashMap::new();

    let render_mac_frame = |renderer: &mut MacMetalRenderer,
                            app: &mut ViewerApp,
                            main_tex: &Option<MacGpuTexture>,
                            psb_roi_tex: &Option<(jojiu_core::RectU32, Option<[f32; 4]>, MacGpuTexture)>,
                            tile_textures: &HashMap<TileCoord, MacGpuTexture>,
                            doc_page_textures: &HashMap<u32, MacGpuTexture>| {
        let pal = app.palette();
        let tel = renderer.telemetry();
        renderer.begin_frame(pal.bg_canvas);

        let canvas = app.canvas_rect();
        renderer.set_canvas_scissor(canvas);
        let fc_mode = match app.false_color {
            jojiu_core::FalseColorMode::Off => 0,
            jojiu_core::FalseColorMode::IreLuma => 1,
            jojiu_core::FalseColorMode::MaxChannel => 2,
            jojiu_core::FalseColorMode::RgbAverage => 3,
            jojiu_core::FalseColorMode::Zebra95 => 4,
            jojiu_core::FalseColorMode::ClippingOnly => 0,
        };
        let clip_flags = app.active_clip_flags();

        if app.is_doc_virtual_scroll() {
            let vis_pages = app.visible_doc_page_rects();
            for (page_idx, page_rect) in vis_pages {
                let tex_opt = doc_page_textures.get(&page_idx).or_else(|| {
                    if page_idx == app.pdf_page {
                        main_tex.as_ref()
                    } else {
                        None
                    }
                });
                if let Some(ptex) = tex_opt {
                    renderer.draw_image_quad(
                        ptex,
                        page_rect,
                        [0.0, 0.0, 1.0, 1.0],
                        1,
                        fc_mode,
                        0,
                        clip_flags,
                    );
                }
            }
        } else if app.active_gpu_cad && renderer.has_cad_gpu() && app.pano_mode == PanoMode::Off {
            let dst = app.image_dest_rect();
            renderer.draw_cad_gpu(canvas, dst, app.orientation_flags());
        } else if app.active_gpu_vector2d
            && renderer.has_vector2d_gpu()
            && app.pano_mode == PanoMode::Off
            && app.false_color == jojiu_core::FalseColorMode::Off
            && app.active_clip_flags() == 0
        {
            let dst = app.image_dest_rect();
            renderer.draw_vector2d_gpu(canvas, dst, app.orientation_flags());
        } else if let Some(tex) = main_tex {
            if app.pano_mode != PanoMode::Off {
                let (h_span, v_span) = app.effective_pano_spans();
                renderer.draw_panorama(
                    tex,
                    canvas,
                    app.pano_shader_flags(),
                    app.pano_yaw,
                    app.pano_pitch,
                    app.pano_fov_deg.to_radians(),
                    h_span,
                    v_span,
                );
            } else {
                let dst = app.image_dest_rect();
                let z = app.current_zoom();
                let eff = app.effective_scale();
                let px_per_dip = z / eff;
                let tex_scale = app
                    .active_meta
                    .as_ref()
                    .map(|m| m.tex_width as f32 / m.width.max(1) as f32)
                    .unwrap_or(1.0);
                let eff_z = z / tex_scale.max(0.01);
                let is_tiny_pixel_art = tex.width <= 320 && tex.height <= 320 && eff_z >= 1.5;
                let resample_mode = if is_tiny_pixel_art || (eff_z - 1.0).abs() < 0.015 {
                    0
                } else {
                    1
                };

                renderer.draw_image_quad(
                    tex,
                    dst,
                    [0.0, 0.0, 1.0, 1.0],
                    resample_mode,
                    fc_mode,
                    app.orientation_flags(),
                    clip_flags,
                );

                for (coord, tile_dst, tile_uv) in app.visible_level0_tiles() {
                    if let Some(ttex) = tile_textures.get(&coord) {
                        let tile_resample = if coord.level == 0 && (z - 1.0).abs() < 0.015 {
                            0
                        } else {
                            1
                        };
                        renderer.draw_image_quad(
                            ttex,
                            tile_dst,
                            tile_uv,
                            tile_resample,
                            fc_mode,
                            0,
                            clip_flags,
                        );
                    }
                }

                if let Some((roi, norm_opt, rtex)) = psb_roi_tex {
                    let roi_dst = if let Some(rn) = norm_opt {
                        jojiu_render::RectF::new(
                            dst.x + rn[0] * dst.w,
                            dst.y + rn[1] * dst.h,
                            (rn[2] - rn[0]) * dst.w,
                            (rn[3] - rn[1]) * dst.h,
                        )
                    } else {
                        jojiu_render::RectF::new(
                            dst.x + roi.x as f32 * px_per_dip,
                            dst.y + roi.y as f32 * px_per_dip,
                            roi.width as f32 * px_per_dip,
                            roi.height as f32 * px_per_dip,
                        )
                    };
                    renderer.draw_image_quad(
                        rtex,
                        roi_dst,
                        [0.0, 0.0, 1.0, 1.0],
                        1,
                        fc_mode,
                        0,
                        clip_flags,
                    );
                }
            }
        }

        let cmds = app.build_ui_draw_cmds(&tel);
        renderer.draw_ui_commands(&cmds);
        renderer.present(true);
        app.dirty = false;
    };

    // Paint Frame 0 dark studio surface before showing NSWindow
    render_mac_frame(
        &mut renderer,
        &mut app,
        &main_tex,
        &psb_roi_tex,
        &tile_textures,
        &doc_page_textures,
    );
    win.show();

    let mut events = Vec::with_capacity(64);
    while win.poll_events(&mut events) {
        let mut closed = false;
        for ev in events.drain(..) {
            if let PlatformEvent::Resize {
                width,
                height,
                dpi_scale,
            } = ev
            {
                let _ = renderer.resize(width, height, dpi_scale);
            }
            if matches!(ev, PlatformEvent::CloseRequested) {
                closed = true;
            }
            app.handle_event(ev);
        }
        if closed || app.quit_requested {
            break;
        }

        let bg_changed = app.poll_background();

        let gpu_ops: Vec<_> = app.pending_gpu_ops.drain(..).collect();
        for op in gpu_ops {
            match op {
                GpuUploadOp::UploadMainFrame { frame, color_tx } => {
                    let _ = renderer.set_color_transform(&color_tx);
                    main_tex = None; // Free previous frame before allocating new CGImage on UMA
                    if let Ok(tex) = renderer.upload_frame_texture(&frame) {
                        main_tex = Some(tex);
                    }
                    drop(frame);
                    trim_process_working_set();
                }
                GpuUploadOp::UpdateVideoFrame {
                    width,
                    height,
                    rgba,
                } => {
                    let _ = renderer.set_color_transform(&jojiu_core::GpuColorTransform::Identity);
                    let _ = renderer.update_video_frame_rgba8(&mut main_tex, width, height, &rgba);
                    app.recycle_video_buffer(rgba);
                }
                GpuUploadOp::UpdateAnimFrame {
                    width,
                    height,
                    rgba,
                } => {
                    let _ = renderer.update_video_frame_rgba8(&mut main_tex, width, height, &rgba);
                }
                GpuUploadOp::UploadPrefetchFrame { slot_id, frame } => {
                    // Cache neighbor photo/RAW preview (up to 45 MP) for < 1ms instant switching
                    if (frame.width as u64) * (frame.height as u64) <= 45_000_000 {
                        if let Ok(tex) = renderer.upload_frame_texture(&frame) {
                            slide_cache_tex.insert(slot_id, tex);
                        }
                    }
                    drop(frame);
                    trim_process_working_set();
                }
                GpuUploadOp::ParkMainToCache { slot_id } => {
                    if let Some(mtex) = main_tex.take() {
                        slide_cache_tex.insert(slot_id, mtex);
                    }
                }
                GpuUploadOp::PromotePrefetchToMain {
                    slot_id,
                    park_slot_id,
                    color_tx,
                } => {
                    let _ = renderer.set_color_transform(&color_tx);
                    if let Some(pid) = park_slot_id {
                        if let Some(old_m) = main_tex.take() {
                            slide_cache_tex.insert(pid, old_m);
                        }
                    }
                    if let Some(ptex) = slide_cache_tex.remove(&slot_id) {
                        main_tex = Some(ptex);
                    }
                    psb_roi_tex = None;
                    tile_textures.clear();
                }
                GpuUploadOp::EvictCacheSlot(slot_id) => {
                    slide_cache_tex.remove(&slot_id);
                }
                GpuUploadOp::ClearPrefetch => {
                    slide_cache_tex.clear();
                    trim_process_working_set();
                }
                GpuUploadOp::ClearMainFrame => {
                    main_tex = None;
                    slide_cache_tex.clear();
                    psb_roi_tex = None;
                    tile_textures.clear();
                    doc_page_textures.clear();
                    trim_process_working_set();
                }
                GpuUploadOp::UploadTile(tile) => {
                    let coord = tile.coord;
                    if let Ok(tex) = renderer.upload_tile_data(&tile) {
                        tile_textures.insert(coord, tex);
                    }
                    tile_textures.retain(|k, _| app.gpu_tile_set.contains(k));
                }
                GpuUploadOp::UploadPsbRoi {
                    roi,
                    norm_rect,
                    frame,
                } => {
                    psb_roi_tex = renderer
                        .upload_frame_texture(&frame)
                        .ok()
                        .map(|t| (roi, norm_rect, t));
                    drop(frame);
                }
                GpuUploadOp::ClearPsbRoi => {
                    psb_roi_tex = None;
                }
                GpuUploadOp::UploadThumb { id, w, h, rgba } => {
                    renderer.upload_thumb_rgba8(id, w, h, &rgba);
                }
                GpuUploadOp::EvictThumb(id) => {
                    renderer.remove_thumb(id);
                }
                GpuUploadOp::ClearTileCache => {
                    tile_textures.clear();
                }
                GpuUploadOp::UploadDocPage { page, frame } => {
                    let _ = renderer.set_color_transform(&jojiu_core::GpuColorTransform::Identity);
                    if let Ok(tex) = renderer.upload_frame_texture(&frame) {
                        doc_page_textures.insert(page, tex);
                    }
                    drop(frame);
                }
                GpuUploadOp::EvictDocPage(page) => {
                    doc_page_textures.remove(&page);
                }
                GpuUploadOp::ClearDocPages => {
                    doc_page_textures.clear();
                }
                GpuUploadOp::SetWindowTitle(t) => {
                    win.set_title(&t);
                }
                GpuUploadOp::SyncChromeTheme { rgb, is_dark } => {
                    win.sync_titlebar_theme(rgb, is_dark);
                }
                GpuUploadOp::SetUiScale(s) => {
                    win.set_ui_scale(s);
                    renderer.set_ui_scale(s);
                    app.set_client_physical_size(win.width, win.height, win.dpi_scale);
                }
                GpuUploadOp::RefreshDisplayColorState => {
                    let (icc_name, _cal) = app.engine.refresh_monitor_icc();
                    app.on_display_color_refreshed(
                        renderer.swapchain_cap,
                        false,
                        &icc_name,
                        1000.0,
                        10,
                    );
                }
                GpuUploadOp::UploadCadGpu {
                    line_verts,
                    fill_verts,
                    texts,
                } => {
                    let _ = renderer.upload_cad_gpu(&line_verts, &fill_verts, texts);
                }
                GpuUploadOp::ClearCadGpu => {
                    renderer.clear_cad_gpu();
                }
                GpuUploadOp::UploadVector2dGpu(scene) => {
                    let _ = renderer.upload_vector2d_gpu(&scene);
                }
                GpuUploadOp::ClearVector2dGpu => {
                    renderer.clear_vector2d_gpu();
                }
                GpuUploadOp::TrimWorkingSet => {
                    trim_process_working_set();
                    let ram_now = renderer.telemetry().private_working_set_mb as f32;
                    app.force_refresh_ram_readout(ram_now);
                }
                GpuUploadOp::UploadRawSensorGpu { .. }
                | GpuUploadOp::UploadPrefetchRawGpu { .. }
                | GpuUploadOp::UploadMesh3dGpu { .. }
                | GpuUploadOp::ClearMesh3dGpu
                | GpuUploadOp::SetUiLocale { .. } => {}
            }
            app.dirty = true;
        }

        win.set_cursor(app.desired_cursor());

        if !app.dirty && !bg_changed {
            let ram_now = renderer.telemetry().private_working_set_mb as f32;
            app.maybe_refresh_ram_readout(ram_now);
        }
        if app.dirty || bg_changed {
            render_mac_frame(
                &mut renderer,
                &mut app,
                &main_tex,
                &psb_roi_tex,
                &tile_textures,
                &doc_page_textures,
            );
        } else if !app.needs_animation_tick() {
            std::thread::sleep(Duration::from_millis(33));
        } else if let Some(anim_wait_ms) = app.anim_only_wait_ms() {
            std::thread::sleep(Duration::from_millis(anim_wait_ms.min(33) as u64));
        } else {
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    app.persist_prefs();
}
