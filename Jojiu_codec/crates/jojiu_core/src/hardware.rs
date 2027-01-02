//! 4D Hardware-Adaptive Profiler (RAM × Storage × CPU × GPU Feature Level / VRAM).
//!
//! Covers everything from Win10/Win11 official minimum specs (2 GB RAM, 5400 RPM HDD,
//! 1 GHz dual-core, DX9/10/11 iGPU or WARP, 800×600) up to workstation discrete GPUs
//! and macOS Apple Silicon / Intel Macs — with ZERO compromise on final static image fidelity.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuKind {
    Discrete,
    AppleUnified,
    Integrated,
    SoftwareOrNone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareTier {
    /// Tier 1 (Full-Speed Direct): Win10/11 Discrete GPU or macOS Apple Silicon (Unified Memory).
    /// Full 16-bit/f32 pipeline, GPU compute enabled for heavy ops & direct display.
    Tier1DirectGpu,
    /// Tier 2 (Balanced Power-Saver): Modern Win10/11 Integrated GPU laptops.
    /// Multi-core CPU handles decode without PCIe/RAM ping-pong; GPU used for display/light ops.
    Tier2Balanced,
    /// Tier 3 (Ultra-Light / Minimum-Spec Survival): Win10/11 2-4 GB RAM, 1-2 core CPU,
    /// DX9/DX10/WARP or ultra-low-end iGPU. Zero-thrash I/O & tight RAM budgets with 100% lossless quality.
    Tier3CpuFallback,
}

#[derive(Debug, Clone)]
pub struct HardwareProfile {
    pub tier: HardwareTier,
    pub gpu_kind: GpuKind,
    pub gpu_name: String,
    pub gpu_backend: String,
    pub cpu_cores: usize,
    pub is_apple_silicon: bool,
    /// Total physical system RAM in MiB (`0` if unknown).
    pub total_ram_mb: u64,
    /// Available physical RAM at startup in MiB (`0` if unknown).
    pub avail_ram_mb: u64,
    /// Dedicated GPU VRAM in MiB (`0` for shared-memory iGPUs / UMA / WARP).
    pub dedicated_vram_mb: u64,
    /// Windows D3D feature level (`0xB100`=11_1, `0xB000`=11_0, `0xA100`=10_1, `0x9300`=9_3; `0` on macOS).
    pub d3d_feature_level: u32,
    /// True when running on Windows WARP software rasterizer or non-DX11 hardware.
    pub is_warp_or_sw: bool,
    /// True on <= 4.5 GB RAM systems (or < 1.4 GB available RAM at startup).
    pub low_ram_mode: bool,
    /// True on <= 2.75 GB RAM systems (Win10/Tiny11 2 GB minimum spec, or < 750 MB available RAM).
    pub ultra_low_ram: bool,
    /// Recommended cache budget in megabytes based on tier & RAM.
    pub default_cache_mb: usize,
    /// Recommended max viewport edge when browsing full-screen in low-RAM mode.
    pub browse_max_edge: Option<u32>,
}

impl HardwareProfile {
    /// Legacy 3-argument classifier retained for benchmarks & tests.
    pub fn classify(gpu_kind: GpuKind, gpu_name: String, gpu_backend: String) -> Self {
        Self::classify_detailed(gpu_kind, gpu_name, gpu_backend, 0, 0, 0, 0, false)
    }

    /// Full 4D classifier incorporating real physical RAM, dedicated VRAM, and D3D Feature Level.
    #[allow(clippy::too_many_arguments)]
    pub fn classify_detailed(
        gpu_kind: GpuKind,
        gpu_name: String,
        gpu_backend: String,
        total_ram_mb: u64,
        avail_ram_mb: u64,
        dedicated_vram_mb: u64,
        d3d_feature_level: u32,
        is_warp_or_sw: bool,
    ) -> Self {
        let cpu_cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let is_apple_silicon = cfg!(all(target_os = "macos", target_arch = "aarch64"));

        let ultra_low_ram = (total_ram_mb > 0 && total_ram_mb <= 2816)
            || (avail_ram_mb > 0 && avail_ram_mb <= 750);
        let low_ram_mode = ultra_low_ram
            || (total_ram_mb > 0 && total_ram_mb <= 4608)
            || (avail_ram_mb > 0 && avail_ram_mb <= 1400);

        let effective_gpu_kind = if is_warp_or_sw
            || (d3d_feature_level > 0 && d3d_feature_level < 0xB000)
        {
            GpuKind::SoftwareOrNone
        } else if dedicated_vram_mb >= 1024 && !is_apple_silicon {
            GpuKind::Discrete
        } else {
            gpu_kind
        };

        let tier = if is_apple_silicon && effective_gpu_kind != GpuKind::SoftwareOrNone {
            HardwareTier::Tier1DirectGpu
        } else if ultra_low_ram || is_warp_or_sw || (d3d_feature_level > 0 && d3d_feature_level < 0xB000) {
            HardwareTier::Tier3CpuFallback
        } else {
            match effective_gpu_kind {
                GpuKind::Discrete | GpuKind::AppleUnified => {
                    if low_ram_mode {
                        HardwareTier::Tier2Balanced
                    } else {
                        HardwareTier::Tier1DirectGpu
                    }
                }
                GpuKind::Integrated => {
                    if cpu_cores <= 2 || low_ram_mode {
                        HardwareTier::Tier3CpuFallback
                    } else {
                        HardwareTier::Tier2Balanced
                    }
                }
                GpuKind::SoftwareOrNone => HardwareTier::Tier3CpuFallback,
            }
        };

        let (default_cache_mb, browse_max_edge) = if ultra_low_ram {
            (4, Some(1280))
        } else if low_ram_mode {
            (8, Some(1920))
        } else {
            match tier {
                HardwareTier::Tier1DirectGpu => (24, Some(3840)),
                HardwareTier::Tier2Balanced => (16, Some(2560)),
                HardwareTier::Tier3CpuFallback => (8, Some(1920)),
            }
        };

        Self {
            tier,
            gpu_kind: effective_gpu_kind,
            gpu_name,
            gpu_backend,
            cpu_cores,
            is_apple_silicon,
            total_ram_mb,
            avail_ram_mb,
            dedicated_vram_mb,
            d3d_feature_level,
            is_warp_or_sw,
            low_ram_mode,
            ultra_low_ram,
            default_cache_mb,
            browse_max_edge,
        }
    }

    /// True if GPU Compute Shaders (`cs_5_0` / Metal Compute) are natively supported and fast.
    pub fn allow_gpu_compute(&self) -> bool {
        let has_cs5 = self.d3d_feature_level == 0 || self.d3d_feature_level >= 0xB000;
        has_cs5
            && !self.is_warp_or_sw
            && matches!(
                self.tier,
                HardwareTier::Tier1DirectGpu | HardwareTier::Tier2Balanced
            )
    }

    /// True if this machine is constrained (<= 4.5 GB RAM, <= 2 CPU cores, WARP/DX9/10, or weak shared iGPU).
    #[inline]
    pub fn is_constrained(&self) -> bool {
        self.low_ram_mode
            || self.ultra_low_ram
            || self.is_warp_or_sw
            || self.tier == HardwareTier::Tier3CpuFallback
            || self.cpu_cores <= 2
    }

    /// Recommended Rayon / background thread budget so 1–2 core CPUs never thrash on context switches.
    #[inline]
    pub fn recommended_rayon_threads(&self) -> usize {
        if self.ultra_low_ram || self.cpu_cores <= 2 {
            1
        } else if self.low_ram_mode || self.cpu_cores <= 4 {
            2
        } else {
            (self.cpu_cores / 2).clamp(2, 4)
        }
    }

    /// Recommended number of foreground decoder slots.
    #[inline]
    pub fn fg_decoder_workers(&self) -> usize {
        if self.ultra_low_ram || self.cpu_cores <= 2 {
            1
        } else if self.low_ram_mode || self.cpu_cores <= 4 {
            2
        } else {
            3
        }
    }

    /// Recommended filmstrip thumbnail workers based on RAM, CPU cores, and HDD seek penalty.
    #[inline]
    pub fn thumb_worker_count(&self, is_hdd: bool) -> usize {
        if is_hdd || self.ultra_low_ram || self.cpu_cores <= 2 {
            1
        } else if self.low_ram_mode || self.cpu_cores <= 4 {
            2
        } else {
            4
        }
    }

    /// Filmstrip lookahead `(before, after)` beyond the visible viewport cards.
    /// On HDD or 2 GB RAM, decode ONLY currently visible cards (0 lookahead) to eliminate seek thrashing!
    #[inline]
    pub fn thumb_lookahead(&self, is_hdd: bool) -> (usize, usize) {
        if is_hdd || self.ultra_low_ram {
            (0, 0)
        } else if self.low_ram_mode {
            (3, 4)
        } else if self.tier == HardwareTier::Tier2Balanced {
            (6, 8)
        } else {
            (14, 18)
        }
    }

    /// Whether background `N+1` / `N-1` VRAM slide prefetching is safe without triggering pagefile thrashing.
    #[inline]
    pub fn allow_n1_prefetch(&self, is_hdd: bool) -> bool {
        !self.ultra_low_ram && !self.low_ram_mode && !is_hdd && !self.is_warp_or_sw
    }

    /// Bounded bidirectional GPU VRAM slide cache capacity (strictly capped on iGPU/low-RAM/HDD!).
    #[inline]
    pub fn slide_cache_slots(&self, is_hdd: bool) -> usize {
        if self.ultra_low_ram || is_hdd || self.is_warp_or_sw {
            0
        } else if self.low_ram_mode {
            1
        } else if self.dedicated_vram_mb < 3500 || self.total_ram_mb < 10_000 {
            3
        } else {
            5
        }
    }

    /// Whether 24-frame 3D turntable filmstrip thumbnails are affordable (otherwise 1 crisp static frame).
    #[inline]
    pub fn allow_3d_spin_thumbs(&self, is_hdd: bool) -> bool {
        !self.ultra_low_ram && !self.low_ram_mode && !is_hdd && self.cpu_cores >= 4 && !self.is_warp_or_sw
    }

    /// NEVER force-evict OS working set (`SetProcessWorkingSetSize(-1, -1)`) on <= 4 GB RAM or HDD,
    /// as it immediately induces catastrophic hard page faults on the next mouse move or zoom!
    #[inline]
    pub fn allow_auto_working_set_trim(&self, is_hdd: bool) -> bool {
        !self.ultra_low_ram && !self.low_ram_mode && !is_hdd
    }

    /// Max CPU thumbnail RGBA cache entries retained for instant canvas swap.
    #[inline]
    pub fn max_thumb_rgba_cache(&self) -> usize {
        if self.ultra_low_ram {
            6
        } else if self.low_ram_mode {
            12
        } else {
            24
        }
    }

    pub fn tier_label(&self) -> &'static str {
        if self.ultra_low_ram {
            "极限生存档 (≤2GB 内存 / 零换页无损)"
        } else {
            match self.tier {
                HardwareTier::Tier1DirectGpu => "一档：满血直显 (Win10/11 独显 / M芯片)",
                HardwareTier::Tier2Balanced => "二档：均衡省电 (Win10/11 核显 / 多核CPU解码)",
                HardwareTier::Tier3CpuFallback => "三档：极速轻载 (低配核显 / DX9-10 / 软渲染)",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_win10_min_spec_2gb_dx9_hdd_safely() {
        let p = HardwareProfile::classify_detailed(
            GpuKind::Integrated,
            "Intel HD Graphics".into(),
            "D3D11 FL9.3".into(),
            2048,
            512,
            0,
            0x9300,
            false,
        );
        assert!(p.ultra_low_ram);
        assert!(p.low_ram_mode);
        assert_eq!(p.tier, HardwareTier::Tier3CpuFallback);
        assert!(!p.allow_gpu_compute());
        assert_eq!(p.thumb_worker_count(true), 1);
        assert_eq!(p.thumb_lookahead(true), (0, 0));
        assert!(!p.allow_n1_prefetch(true));
        assert!(!p.allow_3d_spin_thumbs(true));
        assert!(!p.allow_auto_working_set_trim(true));
        assert_eq!(p.max_thumb_rgba_cache(), 6);
    }

    #[test]
    fn classifies_high_end_discrete_gpu_full_speed() {
        let p = HardwareProfile::classify_detailed(
            GpuKind::Discrete,
            "NVIDIA GeForce RTX 4070".into(),
            "D3D11 FL11.1".into(),
            32768,
            24000,
            12288,
            0xB100,
            false,
        );
        assert!(!p.ultra_low_ram);
        assert!(!p.low_ram_mode);
        assert_eq!(p.tier, HardwareTier::Tier1DirectGpu);
        assert!(p.allow_gpu_compute());
        assert!(p.allow_n1_prefetch(false));
        assert!(p.allow_auto_working_set_trim(false));
        assert_eq!(p.max_thumb_rgba_cache(), 24);
    }
}
