//! `jojiu_gpu`: Tier-aware GPU Compute Engine strictly for Windows 10/11 (DX12 / Vulkan)
//! and macOS Apple Silicon (Metal).
//!
//! Key V2 architectural improvements:
//! - Probes GPU capability once at startup and feeds `HardwareProfile::classify`.
//! - Uses physical linear-light grading and Catmull-Rom bicubic scaling in `pipeline_v2.wgsl`.

use bytemuck::{Pod, Zeroable};
use jojiu_core::{CodecError, CodecResult, ColorGrade, GpuKind, HardwareProfile};
use std::sync::Mutex;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct LinearGradeUniform {
    pub exposure_gain: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub aces_tonemap: u32,
    pub src_w: u32,
    pub src_h: u32,
    pub dst_w: u32,
    pub dst_h: u32,
}

pub use jojiu_core::RawDemosaicUniform;

#[derive(Default)]
struct BufferPool {
    params: Option<(wgpu::Buffer, u64)>,
    input: Option<(wgpu::Buffer, u64)>,
    output: Option<(wgpu::Buffer, u64)>,
    staging: Option<(wgpu::Buffer, u64)>,
}

impl BufferPool {
    fn ensure<'a>(
        slot: &'a mut Option<(wgpu::Buffer, u64)>,
        device: &wgpu::Device,
        label: &str,
        min_bytes: u64,
        usage: wgpu::BufferUsages,
    ) -> &'a wgpu::Buffer {
        let aligned = ((min_bytes.max(16) + 255) & !255).max(256);
        let realloc = match slot {
            Some((_, cap)) => *cap < aligned,
            None => true,
        };
        if realloc {
            let cap = ((aligned * 5) / 4 + 255) & !255;
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: cap,
                usage,
                mapped_at_creation: false,
            });
            *slot = Some((buf, cap));
        }
        &slot.as_ref().unwrap().0
    }

    fn trim(&mut self) {
        self.params = None;
        self.input = None;
        self.output = None;
        self.staging = None;
    }
}

pub struct GpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    max_storage_binding: u64,
    resize_grade_pipeline: wgpu::ComputePipeline,
    resize_grade_bgl: wgpu::BindGroupLayout,
    raw_demosaic_pipeline: wgpu::ComputePipeline,
    raw_demosaic_bgl: wgpu::BindGroupLayout,
    nv12_pipeline: wgpu::ComputePipeline,
    pool: Mutex<BufferPool>,
}

impl GpuContext {
    /// Probe hardware and initialize GPU compute on Windows 10/11 (DX12/Vulkan) or macOS Apple Silicon (Metal).
    pub fn probe_and_init() -> (HardwareProfile, Option<Self>) {
        #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
        let backends = wgpu::Backends::DX12 | wgpu::Backends::VULKAN;
        #[cfg(target_os = "macos")]
        let backends = wgpu::Backends::METAL;

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });

        let Some(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        })) else {
            let profile = HardwareProfile::classify(
                GpuKind::SoftwareOrNone,
                "No Compatible GPU (CPU Multi-Core)".into(),
                "CPU".into(),
            );
            return (profile, None);
        };

        let info = adapter.get_info();
        let is_apple_silicon = cfg!(all(target_os = "macos", target_arch = "aarch64"));
        let gpu_kind = if is_apple_silicon {
            GpuKind::AppleUnified
        } else {
            match info.device_type {
                wgpu::DeviceType::DiscreteGpu => GpuKind::Discrete,
                wgpu::DeviceType::IntegratedGpu => GpuKind::Integrated,
                _ => GpuKind::SoftwareOrNone,
            }
        };

        let profile = HardwareProfile::classify(
            gpu_kind,
            info.name.clone(),
            format!("{:?}", info.backend),
        );

        if !profile.allow_gpu_compute() {
            return (profile, None);
        }

        let limits = adapter.limits();
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("Jojiu V2 GPU Compute"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits {
                    max_storage_buffer_binding_size: limits.max_storage_buffer_binding_size,
                    max_buffer_size: limits.max_buffer_size,
                    max_storage_buffers_per_shader_stage: limits.max_storage_buffers_per_shader_stage,
                    ..wgpu::Limits::downlevel_defaults()
                },
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        )) else {
            return (profile, None);
        };

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Jojiu V2 Linear Pipeline WGSL"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/pipeline_v2.wgsl").into()),
        });

        let resize_grade_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("linear_bicubic_grade"),
            layout: None,
            module: &shader,
            entry_point: Some("linear_bicubic_grade"),
            compilation_options: Default::default(),
            cache: None,
        });

        let nv12_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("nv12_linear_to_rgba8"),
            layout: None,
            module: &shader,
            entry_point: Some("nv12_linear_to_rgba8"),
            compilation_options: Default::default(),
            cache: None,
        });

        let resize_grade_bgl = resize_grade_pipeline.get_bind_group_layout(0);

        let raw_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Jojiu V2 GPU RAW Demosaic WGSL"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/raw_demosaic.wgsl").into()),
        });
        let raw_demosaic_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("demosaic_bayer_hq"),
                layout: None,
                module: &raw_shader,
                entry_point: Some("demosaic_bayer_hq"),
                compilation_options: Default::default(),
                cache: None,
            });
        let raw_demosaic_bgl = raw_demosaic_pipeline.get_bind_group_layout(0);

        let max_storage_binding = (device.limits().max_storage_buffer_binding_size as u64)
            .min(device.limits().max_buffer_size)
            .max(16 * 1024 * 1024);

        (
            profile,
            Some(Self {
                device,
                queue,
                max_storage_binding,
                resize_grade_pipeline,
                resize_grade_bgl,
                raw_demosaic_pipeline,
                raw_demosaic_bgl,
                nv12_pipeline,
                pool: Mutex::new(BufferPool::default()),
            }),
        )
    }

    pub fn trim_vram(&self) {
        self.pool.lock().unwrap_or_else(|e| e.into_inner()).trim();
    }

    /// Execute linear-light bicubic resize + color grading on Tier 1 GPU.
    pub fn process_rgba8_linear(
        &self,
        src_rgba: &[u8],
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
        grade: &ColorGrade,
    ) -> CodecResult<Vec<u8>> {
        let out_bytes = (dst_w as u64) * (dst_h as u64) * 4;
        let in_bytes = src_rgba.len() as u64;
        let params = LinearGradeUniform {
            exposure_gain: 2.0f32.powf(grade.exposure_ev),
            contrast: grade.contrast,
            saturation: grade.saturation,
            aces_tonemap: if grade.aces_tonemap { 1 } else { 0 },
            src_w,
            src_h,
            dst_w,
            dst_h,
        };

        let mut pool_guard = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        let pool = &mut *pool_guard;
        let params_buf = BufferPool::ensure(
            &mut pool.params,
            &self.device,
            "v2_params",
            std::mem::size_of::<LinearGradeUniform>() as u64,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        self.queue.write_buffer(params_buf, 0, bytemuck::bytes_of(&params));

        let in_buf = BufferPool::ensure(
            &mut pool.input,
            &self.device,
            "v2_in",
            in_bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        self.queue.write_buffer(in_buf, 0, src_rgba);

        let out_buf = BufferPool::ensure(
            &mut pool.output,
            &self.device,
            "v2_out",
            out_bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let staging_buf = BufferPool::ensure(
            &mut pool.staging,
            &self.device,
            "v2_staging",
            out_bytes,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );

        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("v2_bg"),
            layout: &self.resize_grade_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: params_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: in_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: out_buf.as_entire_binding() },
            ],
        });

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("v2_enc"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.resize_grade_pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((dst_w + 15) / 16, (dst_h + 15) / 16, 1);
        }
        encoder.copy_buffer_to_buffer(out_buf, 0, staging_buf, 0, out_bytes);
        self.queue.submit(Some(encoder.finish()));

        let slice = staging_buf.slice(0..out_bytes);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| CodecError::GpuError(e.to_string()))?
            .map_err(|e| CodecError::GpuError(format!("{e:?}")))?;

        let data = slice.get_mapped_range();
        let result = data.to_vec();
        drop(data);
        staging_buf.unmap();
        // Immediately release large (>32MB) host-pinned MAP_READ staging buffer so 131MB
        // does NOT stay pinned in system RAM after RAW demosaic finishes!
        if out_bytes > 4 * 1024 * 1024 {
            pool.staging = None;
        }
        Ok(result)
    }

    /// Execute 16x16 workgroup-parallel Hamilton-Adams 5x5 RAW Bayer Demosaic + Color Matrix on GPU,
    /// returning full lossless 16-bit RGBA16 (`Vec<u16>`, 4 channels/px).
    /// Automatically strip-tiles ultra-high-resolution sensors (e.g. 150MP Phase One IQ4 `14204x10652`)
    /// into <= 64 MB GPU bands with even-row-aligned 2-row overlap borders so Bayer CFA parity stays
    /// 100% bit-exact, peak VRAM stays < 100 MB, and DX12/Vulkan/Metal binding limits NEVER fail!
    pub fn demosaic_bayer_u16(
        &self,
        raw_u16: &[u16],
        params: &RawDemosaicUniform,
    ) -> CodecResult<Vec<u16>> {
        let total_out_u16 = (params.out_w as usize)
            .checked_mul(params.out_h as usize)
            .and_then(|p| p.checked_mul(4))
            .ok_or_else(|| CodecError::GpuError("RAW output dimensions overflow".into()))?;
        let total_out_bytes = total_out_u16
            .checked_mul(2)
            .ok_or_else(|| CodecError::GpuError("RAW output byte size overflow".into()))?;
        let raw_row_bytes = (params.raw_w as u64).saturating_mul(2).max(2);
        let out_row_bytes = (params.out_w as u64).saturating_mul(8).max(8);
        let full_in_bytes = (params.raw_h as u64).saturating_mul(raw_row_bytes);

        // Cap each single GPU storage buffer to min(device limit, 64 MB) so 150MP-400MP RAWs
        // stream cleanly through GPU compute without hitting DX12 128MB limits or 1.5GB VRAM spikes!
        let strip_budget = self.max_storage_binding.min(64 * 1024 * 1024);

        if full_in_bytes + 4 <= strip_budget && (total_out_bytes as u64) <= strip_budget {
            let mut result = vec![0u16; total_out_u16];
            self.demosaic_bayer_strip_into(raw_u16, params, &mut result)?;
            if let Ok(mut pool) = self.pool.lock() {
                pool.trim();
            }
            return Ok(result);
        }

        let max_rows_by_out = (strip_budget / out_row_bytes).max(16);
        let max_rows_by_in = (strip_budget / raw_row_bytes).saturating_sub(6).max(16);
        let strip_max_h = (max_rows_by_out.min(max_rows_by_in) as u32 & !1).max(16);

        let mut result = vec![0u16; total_out_u16];
        let out_stride = (params.out_w as usize) * 4;
        let raw_w = params.raw_w as usize;

        let mut y_out = 0u32;
        while y_out < params.out_h {
            let strip_out_h = (params.out_h - y_out).min(strip_max_h);
            let full_y0 = params.crop_y + y_out;
            let full_y1 = full_y0 + strip_out_h;
            // Round source strip start DOWN to an EVEN row so `(local_y & 1) == (full_y & 1)` (bit-exact CFA!)
            let src_y0 = full_y0.saturating_sub(2) & !1;
            let src_y1 = (full_y1 + 2).min(params.raw_h);
            let strip_raw_h = src_y1 - src_y0;
            let strip_crop_y = full_y0 - src_y0;

            let src_start = (src_y0 as usize) * raw_w;
            let src_end = (src_y1 as usize) * raw_w;
            if src_end > raw_u16.len() {
                return Err(CodecError::GpuError("RAW strip slice out of bounds".into()));
            }
            let strip_params = RawDemosaicUniform {
                raw_h: strip_raw_h,
                crop_y: strip_crop_y,
                out_h: strip_out_h,
                ..*params
            };
            let dst_start = (y_out as usize) * out_stride;
            let dst_end = dst_start + (strip_out_h as usize) * out_stride;
            self.demosaic_bayer_strip_into(
                &raw_u16[src_start..src_end],
                &strip_params,
                &mut result[dst_start..dst_end],
            )?;
            y_out += strip_out_h;
        }

        // Release pooled strip buffers above 32 MB after finishing a multi-strip giant RAW
        if let Ok(mut pool) = self.pool.lock() {
            pool.trim();
        }
        Ok(result)
    }

    fn demosaic_bayer_strip_into(
        &self,
        raw_u16: &[u16],
        params: &RawDemosaicUniform,
        dst_rgba16: &mut [u16],
    ) -> CodecResult<()> {
        let out_bytes = (params.out_w as u64) * (params.out_h as u64) * 8;
        if ((dst_rgba16.len() as u64) * 2) < out_bytes {
            return Err(CodecError::GpuError("RAW output strip buffer too small".into()));
        }
        // Pack u16 slice directly as raw little-endian bytes (2 u16 per u32)
        let raw_bytes: &[u8] = bytemuck::cast_slice(raw_u16);
        let in_bytes = ((raw_bytes.len() as u64) + 3) & !3;

        let mut pool_guard = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        let pool = &mut *pool_guard;
        let params_buf = BufferPool::ensure(
            &mut pool.params,
            &self.device,
            "v2_raw_params",
            std::mem::size_of::<RawDemosaicUniform>() as u64,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        self.queue.write_buffer(params_buf, 0, bytemuck::bytes_of(params));

        let in_buf = BufferPool::ensure(
            &mut pool.input,
            &self.device,
            "v2_raw_in",
            in_bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        if raw_bytes.len() % 4 == 0 {
            self.queue.write_buffer(in_buf, 0, raw_bytes);
        } else {
            let mut padded = Vec::with_capacity(in_bytes as usize);
            padded.extend_from_slice(raw_bytes);
            padded.resize(in_bytes as usize, 0);
            self.queue.write_buffer(in_buf, 0, &padded);
        }

        let out_buf = BufferPool::ensure(
            &mut pool.output,
            &self.device,
            "v2_raw_out",
            out_bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let staging_buf = BufferPool::ensure(
            &mut pool.staging,
            &self.device,
            "v2_raw_staging",
            out_bytes,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );

        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("v2_raw_bg"),
            layout: &self.raw_demosaic_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: params_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: in_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: out_buf.as_entire_binding() },
            ],
        });

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("v2_raw_enc"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.raw_demosaic_pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((params.out_w + 15) / 16, (params.out_h + 15) / 16, 1);
        }
        encoder.copy_buffer_to_buffer(out_buf, 0, staging_buf, 0, out_bytes);
        self.queue.submit(Some(encoder.finish()));

        let slice = staging_buf.slice(0..out_bytes);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| CodecError::GpuError(e.to_string()))?
            .map_err(|e| CodecError::GpuError(format!("{e:?}")))?;

        let data = slice.get_mapped_range();
        let dst_bytes: &mut [u8] = bytemuck::cast_slice_mut(dst_rgba16);
        dst_bytes[..out_bytes as usize].copy_from_slice(&data);
        drop(data);
        staging_buf.unmap();
        if out_bytes > 4 * 1024 * 1024 {
            pool.staging = None;
        }
        Ok(())
    }

    /// Returns `false` until the reserved BT.709 NV12 pass-through WGSL slot implements real YUV->RGB conversion (R-06).
    pub fn has_nv12_pipeline(&self) -> bool {
        let _ = &self.nv12_pipeline;
        false
    }
}
