// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Built-in "About" and "Open-Source Software Notices" modals with verified clickable HTTPS links.
//! 100% Pure Rust (`UiDrawCmd` -> Windows Direct2D/DirectWrite & macOS Metal/CoreText).

use crate::i18n::AppLang;
use crate::theme::{space, ViewerPalette};
use jojiu_render::{ColorF, RectF, TextAlign, UiDrawCmd};

pub const APP_NAME_ZH: &str = "玖九查看器";
pub const APP_NAME_EN: &str = "Jojiu Viewer";
pub const APP_VERSION: &str = concat!("V", env!("CARGO_PKG_VERSION"));
pub const APP_UPDATED_DATE: &str = "2026-12-31";
pub const APP_COPYRIGHT: &str = "Copyright © 2026 JoJiu. All rights reserved.";
pub const THUMB_ID_APP_LOGO: u64 = 3;
pub const THUMB_ID_DONATE_QR1: u64 = 4;
pub const THUMB_ID_DONATE_QR2: u64 = 5;

pub const URL_MIT: &str = "https://opensource.org/license/mit";
pub const URL_APACHE_2: &str = "https://www.apache.org/licenses/LICENSE-2.0";
pub const URL_BSD_2: &str = "https://opensource.org/license/bsd-2-clause";
pub const URL_BSD_3: &str = "https://opensource.org/license/bsd-3-clause";
pub const URL_ZLIB: &str = "https://opensource.org/license/zlib";
pub const URL_MPL_2: &str = "https://www.mozilla.org/en-US/MPL/2.0/";
pub const URL_LGPL_2_1: &str = "https://opensource.org/license/lgpl-2-1";
pub const URL_GPL_3: &str = "https://www.gnu.org/licenses/gpl-3.0.html";
pub const URL_CDDL_1_0: &str = "https://opensource.org/license/CDDL-1.0";

pub struct OssComponent {
    pub name: &'static str,
    pub version: &'static str,
    pub copyright: &'static str,
    pub license: &'static str,
    pub homepage_url: &'static str,
    pub license_url: &'static str,
    pub notice_zh: &'static str,
    pub notice_en: &'static str,
}

/// Complete built-in list of open-source components incorporated in or dynamically
/// interfaced by Jojiu Viewer, each with verified official homepage & license links.
pub const OSS_COMPONENTS: &[OssComponent] = &[
    OssComponent {
        name: "windows / windows-sys",
        version: "0.58 / 0.59",
        copyright: "Copyright © Microsoft Corporation",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/microsoft/windows-rs",
        license_url: URL_MIT,
        notice_zh: "用于 Windows 10/11 原生 Win32、Direct3D 11、DXGI 1.6 10-bit/HDR、Direct2D、DirectWrite 系统字体与 WIC 硬件流式解码，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Pure-Rust Windows 10/11 bindings for Win32, Direct3D 11, DXGI 1.6 10-bit/HDR, Direct2D, DirectWrite, and WIC streaming codecs. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "naga",
        version: "24.0",
        copyright: "Copyright © gfx-rs & wgpu Contributors",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/gfx-rs/wgpu",
        license_url: URL_APACHE_2,
        notice_zh: "用于在编译期将统一 WGSL 色彩与全景着色器转译为原生 Windows HLSL (D3D11) 与 macOS MSL (Metal)，零运行时开销，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Build-time WGSL-to-HLSL/MSL shader transpiler enabling zero-overhead native D3D11 and Metal shaders. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "objc2 (macOS Universal)",
        version: "0.5 / 0.2 / 0.3",
        copyright: "Copyright © Mads Marquart & objc2 Contributors",
        license: "MIT",
        homepage_url: "https://github.com/madsmtm/objc2",
        license_url: URL_MIT,
        notice_zh: "用于 macOS Universal (Apple Silicon arm64 + Intel x86_64，macOS 12.0+) 原生 AppKit、Metal / CoreGraphics 16-bit EDR Display P3 与 CoreText 系统字体绑定，遵循 MIT 许可。",
        notice_en: "Pure-Rust macOS Universal (arm64 Apple Silicon + x86_64 Intel, macOS 12.0+) bindings for AppKit, Metal / CoreGraphics 16-bit EDR Display P3, and CoreText. Licensed under MIT.",
    },
    OssComponent {
        name: "moxcms",
        version: "0.8",
        copyright: "Copyright © Radzivon Bartoshyk",
        license: "BSD-3-Clause / Apache-2.0",
        homepage_url: "https://github.com/awxkee/moxcms",
        license_url: URL_BSD_3,
        notice_zh: "用于 16-bit 浮点高精度 ICC 色彩空间转换与 65³ 浮点 3D LUT 烘焙，遵循 BSD-3-Clause 或 Apache-2.0 许可。",
        notice_en: "High-precision 16-bit floating-point ICC color management engine and 65³ 3D LUT baker. Licensed under BSD-3-Clause or Apache-2.0.",
    },
    OssComponent {
        name: "rawler",
        version: "0.7",
        copyright: "Copyright © Daniel Vogelbacher (dnglab Contributors)",
        license: "LGPL-2.1",
        homepage_url: "https://github.com/dnglab/dnglab",
        license_url: URL_LGPL_2_1,
        notice_zh: "用于主流数码相机 RAW / DNG 传感器原始位流解包与元数据解析，遵循 LGPL-2.1 许可。",
        notice_en: "Camera RAW / DNG sensor unpacking and metadata parsing library. Licensed under LGPL-2.1.",
    },
    OssComponent {
        name: "LibRaw (libraw.dll / libraw.dylib)",
        version: "0.22.3 (0.22+)",
        copyright: "Copyright © LibRaw LLC & Contributors",
        license: "LGPL-2.1-only / CDDL-1.0",
        homepage_url: "https://www.libraw.org/",
        license_url: URL_LGPL_2_1,
        notice_zh: "以受限搜索路径动态加载运行，用于 Foveon X3F、MDC、老式数码后背及特殊相机 RAW 回退解码。用户可依据 LGPL-2.1 / CDDL-1.0 条款自行替换为兼容动态库版本。",
        notice_en: "Dynamically loaded at runtime via standard C API for Foveon X3F, MDC, and legacy RAW fallback decoding. Users may replace the shared library with a compatible LGPL-2.1 / CDDL-1.0 build.",
    },
    OssComponent {
        name: "png",
        version: "0.17 / 0.18",
        copyright: "Copyright © image-rs Contributors",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/image-rs/image-png",
        license_url: URL_MIT,
        notice_zh: "用于逐行流式 8-bit / 16-bit 无损 PNG 解码与 iCCP/cICP 色彩元数据提取，支持超大图零整帧展开切片，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Row-by-row streaming 8-bit/16-bit lossless PNG decoder with iCCP/cICP extraction for zero-full-frame tile pyramids. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "zune-jpeg",
        version: "0.4 / 0.5",
        copyright: "Copyright © Caleb Etemesi (etemesi254)",
        license: "MIT / Apache-2.0 / Zlib",
        homepage_url: "https://github.com/etemesi254/zune-image",
        license_url: URL_MIT,
        notice_zh: "用于 SIMD 加速的高性能无损分辨率 JPEG 解码与内嵌 ICC 读取，遵循 MIT / Apache-2.0 / Zlib 许可。",
        notice_en: "SIMD-accelerated JPEG decoder with embedded ICC profile extraction. Licensed under MIT, Apache-2.0, or Zlib.",
    },
    OssComponent {
        name: "image",
        version: "0.25",
        copyright: "Copyright © image-rs Contributors",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/image-rs/image",
        license_url: URL_MIT,
        notice_zh: "用于 TIFF、WebP、BMP、GIF、QOI、TGA、ICO、HDR、OpenEXR 等多格式位深保留解码，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Bit-depth-preserving decoder for TIFF, WebP, BMP, GIF, QOI, TGA, ICO, HDR, and OpenEXR. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "jxl-oxide",
        version: "0.12",
        copyright: "Copyright © Wonwoo Choi (tirr-c)",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/tirr-c/jxl-oxide",
        license_url: URL_MIT,
        notice_zh: "用于纯 Rust 原生 JPEG XL (.jxl) 高位深图像解码与 ICC 配置提取，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Pure-Rust JPEG XL (.jxl) high-bit-depth decoder with ICC profile support. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "rav1d",
        version: "1.1",
        copyright: "Copyright © ISRG / Prossimo & VideoLAN dav1d Contributors",
        license: "BSD-2-Clause",
        homepage_url: "https://github.com/memorysafety/rav1d",
        license_url: URL_BSD_2,
        notice_zh: "用于纯 Rust 零 C 依赖离线原生 AVIF / AVIFS (8/10/12-bit AV1) 解码，在无微软商店扩展与无 FFmpeg 的精简系统及双端均可开箱即用，遵循 BSD-2-Clause 许可。",
        notice_en: "Pure-Rust zero-C AV1 decoder powering offline native 8/10/12-bit AVIF and animated AVIFS decoding across Windows and macOS without external extensions. Licensed under BSD-2-Clause.",
    },
    OssComponent {
        name: "zenavif-parse",
        version: "0.7",
        copyright: "Copyright © Imazen & zenavif-parse Contributors",
        license: "MPL-2.0",
        homepage_url: "https://github.com/imazen/zenavif-parse",
        license_url: URL_MPL_2,
        notice_zh: "用于纯 Rust 解析 AVIF / AVIFS 容器盒、Grid 分块、Alpha 透明通道、ICC/nclx 色彩元数据及多帧动画轨道（未修改源码），遵循 MPL-2.0 许可。",
        notice_en: "Pure-Rust ISO BMFF AVIF/AVIFS container, grid, alpha, ICC/nclx, and animation track parser used unmodified under the Mozilla Public License 2.0 (MPL-2.0).",
    },
    OssComponent {
        name: "resvg",
        version: "0.45",
        copyright: "Copyright © Yevhenii Reizner (RazrFalcon) & Linebender Contributors",
        license: "MPL-2.0",
        homepage_url: "https://github.com/linebender/resvg",
        license_url: URL_MPL_2,
        notice_zh: "用于高质量 SVG 矢量图形解析与按需光栅化渲染（未修改源码），遵循 MPL-2.0 许可。",
        notice_en: "SVG vector parser and rasterizer used unmodified under the Mozilla Public License 2.0 (MPL-2.0).",
    },
    OssComponent {
        name: "acadrust",
        version: "0.6.9",
        copyright: "Copyright © Hakan AK & acadrust Contributors",
        license: "MPL-2.0",
        homepage_url: "https://github.com/hakanaktt/acadrust",
        license_url: URL_MPL_2,
        notice_zh: "用于纯 Rust 原生 AutoCAD 二进制 DWG (R12–R2025) 与 DXF 矢量图纸解析（未修改源码），遵循 MPL-2.0 许可。",
        notice_en: "Pure-Rust native AutoCAD binary DWG (R12–R2025) & DXF CAD parser used unmodified under the Mozilla Public License 2.0 (MPL-2.0).",
    },
    OssComponent {
        name: "psd",
        version: "0.3",
        copyright: "Copyright © Frankie Nwafili (chinedufn)",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/chinedufn/psd",
        license_url: URL_MIT,
        notice_zh: "用于标准 Adobe Photoshop (.psd) 复合图层兼容性辅助解码，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Fallback Adobe Photoshop (.psd) composite decoder. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "kamadak-exif",
        version: "0.6",
        copyright: "Copyright © KAMADA Ken'ichi",
        license: "BSD-2-Clause",
        homepage_url: "https://github.com/kamadak/exif-rs",
        license_url: URL_BSD_2,
        notice_zh: "用于相机拍摄参数、曝光信息与 EXIF 方向标签解析，遵循 BSD-2-Clause 许可。",
        notice_en: "EXIF metadata, camera exposure tags, and orientation parser. Licensed under BSD-2-Clause.",
    },
    OssComponent {
        name: "rayon",
        version: "1.10",
        copyright: "Copyright © Niko Matsakis, Josh Stone & Rayon Contributors",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/rayon-rs/rayon",
        license_url: URL_MIT,
        notice_zh: "用于多核并行图像解马赛克、3D LUT 烘焙、Lanczos-3 重采样及直方图波形计算，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Data-parallelism engine powering multi-core demosaicing, 3D LUT baking, resampling, and scopes. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "memmap2",
        version: "0.9",
        copyright: "Copyright © Dan Burkert, Evgeniy Reizner & Contributors",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/RazrFalcon/memmap2-rs",
        license_url: URL_MIT,
        notice_zh: "用于超大体积 TIFF / PSB 文件零拷贝只读内存映射与流式 ROI 区域解码，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Read-only memory-mapped file I/O for gigapixel TIFF and PSB streaming ROI decode. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "flate2",
        version: "1.1",
        copyright: "Copyright © Alex Crichton & flate2 Contributors",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/rust-lang/flate2-rs",
        license_url: URL_MIT,
        notice_zh: "用于 ZIP/Deflate 压缩的 PSB/PSD/TIFF 数据流、PPTX 与 3MF ZIP 容器解压，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Zlib/Deflate decompression for PSB/PSD/TIFF streams, PPTX, and 3MF ZIP containers. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "weezl",
        version: "0.1",
        copyright: "Copyright © Andreas Molzer & image-rs Contributors",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/image-rs/lzw",
        license_url: URL_MIT,
        notice_zh: "用于巨幅 LZW 压缩 TIFF / BigTIFF 多核流式按需 ROI 解压缩与快速取消，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "High-speed multi-core streaming LZW decompression with cooperative cancellation for gigapixel TIFF / BigTIFF ROI decoding. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "ruzstd",
        version: "0.7",
        copyright: "Copyright © KillingSpark & ruzstd Contributors",
        license: "MIT",
        homepage_url: "https://github.com/KillingSpark/zstd-rs",
        license_url: URL_MIT,
        notice_zh: "纯 Rust 多帧 Seekable Zstandard 解压库，用于离线解压 Blender 3.0–5.0 Zstd 压缩 `.blend` 工程并原生解析 3D 网格、打包贴图与缩略图，遵循 MIT 许可。",
        notice_en: "Pure-Rust multi-frame Seekable Zstandard decompressor used to decode Blender 3.0–5.0 Zstd `.blend` files with native 3D meshes, packed textures, and thumbnails. Licensed under MIT.",
    },
    OssComponent {
        name: "bytemuck",
        version: "1.18",
        copyright: "Copyright © Lokathor & bytemuck Contributors",
        license: "Zlib / Apache-2.0 / MIT",
        homepage_url: "https://github.com/Lokathor/bytemuck",
        license_url: URL_ZLIB,
        notice_zh: "用于 GPU Uniform 结构体与像素切片的安全零拷贝字节转换，遵循 Zlib / Apache-2.0 / MIT 许可。",
        notice_en: "Safe zero-copy Pod byte casting for GPU uniforms and pixel slices. Licensed under Zlib, Apache-2.0, or MIT.",
    },
    OssComponent {
        name: "thiserror",
        version: "2.0",
        copyright: "Copyright © David Tolnay (dtolnay)",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/dtolnay/thiserror",
        license_url: URL_MIT,
        notice_zh: "用于编解码器与核心引擎的结构化错误类型定义，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Structured error derivation for codec and core engine error types. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "rfd",
        version: "0.15",
        copyright: "Copyright © PolyMeilex & rfd Contributors",
        license: "MIT",
        homepage_url: "https://github.com/PolyMeilex/rfd",
        license_url: URL_MIT,
        notice_zh: "用于调用操作系统原生文件打开与保存对话框，遵循 MIT 许可。",
        notice_en: "Native OS open/save file dialog integration. Licensed under MIT.",
    },
    OssComponent {
        name: "wgpu (可选计算内核 / Optional)",
        version: "24.0",
        copyright: "Copyright © gfx-rs & wgpu Contributors",
        license: "MIT / Apache-2.0",
        homepage_url: "https://github.com/gfx-rs/wgpu",
        license_url: URL_APACHE_2,
        notice_zh: "保留于离线编解码库单元测试中的跨平台 GPU 计算接口，主查看器采用原生 D3D11 / Metal 零开销管线，遵循 MIT 或 Apache-2.0 许可。",
        notice_en: "Retained in offline codec compute library tests; the main viewer uses native D3D11 / Metal directly. Licensed under MIT or Apache-2.0.",
    },
    OssComponent {
        name: "pollster (离线测试执行器 / Optional)",
        version: "0.4",
        copyright: "Copyright © Joshua Barretto (zesterer) & Contributors",
        license: "Apache-2.0 / MIT",
        homepage_url: "https://github.com/zesterer/pollster",
        license_url: URL_APACHE_2,
        notice_zh: "用于离线 `jojiu_gpu` 单元测试中的轻量级阻塞异步执行器，遵循 Apache-2.0 或 MIT 许可。",
        notice_en: "Minimal blocking async executor used in offline `jojiu_gpu` compute library tests. Licensed under Apache-2.0 or MIT.",
    },
    OssComponent {
        name: "libmpv (可选动态组件 / Optional)",
        version: "2.x",
        copyright: "Copyright © mpv Project Contributors",
        license: "LGPL-2.1-or-later",
        homepage_url: "https://github.com/mpv-player/mpv",
        license_url: URL_LGPL_2_1,
        notice_zh: "当用户系统中存在兼容 libmpv 动态库时按需动态加载，用于硬件加速视频播放。用户可自由替换为兼容的 LGPL-2.1+ 构建版本。",
        notice_en: "Optionally loaded at runtime via dynamic library loading for hardware-accelerated video playback. Users may replace it with any compatible LGPL-2.1+ build.",
    },
    OssComponent {
        name: "FFmpeg / FFprobe / FFplay (可选外部进程 / Optional)",
        version: "External CLI",
        copyright: "Copyright © FFmpeg Developers",
        license: "LGPL-2.1-or-later",
        homepage_url: "https://ffmpeg.org/",
        license_url: URL_LGPL_2_1,
        notice_zh: "仅在用户本地已安装时作为独立外部命令行进程调用，用于读取视频容器元数据或回退抽帧，未静态链接至本软件。",
        notice_en: "Invoked strictly as an external command-line subprocess when installed on the user's system for video metadata inspection or fallback frame extraction.",
    },
    OssComponent {
        name: "LibreDWG (dwg2SVG 可选外部进程 / Optional)",
        version: "External CLI",
        copyright: "Copyright © Free Software Foundation, Inc.",
        license: "GPL-3.0-or-later",
        homepage_url: "https://www.gnu.org/software/libredwg/",
        license_url: URL_GPL_3,
        notice_zh: "仅在用户本地已安装时作为独立外部命令行进程调用，用于将 AutoCAD `.dwg` 图纸转换为无损 SVG 矢量回退，未静态链接或随软件分发。",
        notice_en: "Optionally invoked as an independent external CLI subprocess if installed on the user's system for `.dwg`-to-SVG fallback; neither linked nor bundled.",
    },
    OssComponent {
        name: "Google Material Icons",
        version: "24×24 SVG",
        copyright: "Copyright © Google LLC",
        license: "Apache-2.0",
        homepage_url: "https://fonts.google.com/icons",
        license_url: URL_APACHE_2,
        notice_zh: "全软件界面工具栏、播控与弹窗图标均源自 Google Material Icons 免版权可商用矢量路径，通过原生 Direct2D / CoreGraphics 路径绘制，零字体文件驻留，遵循 Apache-2.0 许可。",
        notice_en: "All in-app toolbar, playback, and modal UI icons use official Google Material Icons 24×24 vector paths rendered via native Direct2D / CoreGraphics geometry (zero font files). Licensed under Apache-2.0.",
    },
];

pub struct LicenseSummaryBlock {
    pub title: &'static str,
    pub url: &'static str,
    pub body: &'static str,
}

pub const LICENSE_TEXT_BLOCKS: &[LicenseSummaryBlock] = &[
    LicenseSummaryBlock {
        title: "GNU General Public License v3.0 or later (GPL-3.0-or-later) — 本软件主协议",
        url: URL_GPL_3,
        body: "Jojiu Viewer is free software licensed under the GNU General Public License v3.0 or later (GPL-3.0-or-later). Provided strictly AS IS without warranty of any kind (Sections 15 & 16); full license text is included in the repository LICENSE file and at gnu.org.",
    },
    LicenseSummaryBlock {
        title: "MIT License",
        url: URL_MIT,
        body: "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions: The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software. THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND.",
    },
    LicenseSummaryBlock {
        title: "Apache License, Version 2.0",
        url: URL_APACHE_2,
        body: "Licensed under the Apache License, Version 2.0 (the \"License\"); you may not use these files except in compliance with the License. Unless required by applicable law or agreed to in writing, software distributed under the License is distributed on an \"AS IS\" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND.",
    },
    LicenseSummaryBlock {
        title: "BSD 2-Clause License",
        url: URL_BSD_2,
        body: "Redistribution and use in source and binary forms, with or without modification, are permitted provided that the above copyright notice, this list of conditions, and the disclaimer are retained. THIS SOFTWARE IS PROVIDED \"AS IS\" WITHOUT ANY EXPRESS OR IMPLIED WARRANTIES.",
    },
    LicenseSummaryBlock {
        title: "BSD 3-Clause License",
        url: URL_BSD_3,
        body: "Redistribution and use in source and binary forms, with or without modification, are permitted provided that copyright notices and disclaimers are retained and neither the name of the copyright holder nor its contributors may be used to endorse derived products without permission.",
    },
    LicenseSummaryBlock {
        title: "Zlib License",
        url: URL_ZLIB,
        body: "This software is provided 'as-is', without any express or implied warranty. Permission is granted to anyone to use this software for any purpose, including commercial applications, and to alter it and redistribute it freely, subject to retaining accurate origin and copyright notices.",
    },
    LicenseSummaryBlock {
        title: "Mozilla Public License 2.0 (MPL-2.0)",
        url: URL_MPL_2,
        body: "Components licensed under MPL-2.0 (including resvg) are distributed in unmodified form. Source Code Form of MPL-2.0 covered files remains subject to the terms of the Mozilla Public License, v. 2.0, without warranty of any kind.",
    },
    LicenseSummaryBlock {
        title: "GNU Lesser General Public License v2.1 (LGPL-2.1)",
        url: URL_LGPL_2_1,
        body: "Components licensed under LGPL-2.1 (including rawler, dynamically loaded LibRaw, optional libmpv, and optional external FFmpeg) are governed by LGPL-2.1 terms. Users are expressly permitted to replace dynamically loaded shared libraries (libraw.dll / libmpv-2.dll) with ABI-compatible builds per LGPL-2.1 Section 6.",
    },
    LicenseSummaryBlock {
        title: "Common Development and Distribution License 1.0 (CDDL-1.0)",
        url: URL_CDDL_1_0,
        body: "LibRaw is dual-licensed under LGPL-2.1-only OR CDDL-1.0. Users choosing CDDL-1.0 may exercise rights and obligations under the Common Development and Distribution License, Version 1.0, without warranty of any kind.",
    },
];

#[allow(dead_code)]
pub fn build_oss_plain_text(zh: bool) -> String {
    let mut out = String::new();
    if zh {
        out.push_str(&format!("{APP_NAME_ZH} {APP_VERSION} — 开源软件声明\n{APP_COPYRIGHT}\n\n"));
        out.push_str("一、所用开源组件列表\n");
    } else {
        out.push_str(&format!("{APP_NAME_EN} {APP_VERSION} — Open-Source Software Notices\n{APP_COPYRIGHT}\n\n"));
        out.push_str("1. Open-Source Components\n");
    }
    for (idx, c) in OSS_COMPONENTS.iter().enumerate() {
        let notice = if zh { c.notice_zh } else { c.notice_en };
        out.push_str(&format!(
            "{}. {} ({})\n   版权归属 / Copyright: {}\n   许可证 / License: {} ({})\n   项目主页 / Homepage: {}\n   声明 / Notice: {}\n\n",
            idx + 1, c.name, c.version, c.copyright, c.license, c.license_url, c.homepage_url, notice
        ));
    }
    for blk in LICENSE_TEXT_BLOCKS {
        out.push_str(&format!("[{}] ({})\n{}\n\n", blk.title, blk.url, blk.body));
    }
    out
}

#[derive(Debug, Clone)]
pub enum ModalAction {
    Close,
    OpenOssNotices,
    OpenUrl(&'static str),
    CopyOssText,
}

/// Pure-Rust native About modal renderer returning `(desc_max_scroll, optional_desc_scrollbar_track)`.
pub fn emit_about_modal(
    win_w: f32,
    win_h: f32,
    desc_scroll_y: f32,
    detached: bool,
    pal: ViewerPalette,
    lang: AppLang,
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<(RectF, ModalAction)>,
) -> (f32, Option<RectF>) {
    if !detached {
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(0.0, 0.0, win_w, win_h),
            color: pal.bg_modal_backdrop,
            radius: 0.0,
        });
    }

    let hdr_h = 44.0;
    let footer_h = 52.0;
    let (mx, my, mw, mh, rad) = if detached {
        (0.0, 0.0, win_w, win_h, 0.0)
    } else {
        let mw = 620.0f32.min(win_w - 40.0);
        let mh = 670.0f32.min(win_h - 32.0);
        ((win_w - mw) * 0.5, (win_h - mh) * 0.5, mw, mh, 12.0)
    };
    let modal = RectF::new(mx, my, mw, mh);

    cmds.push(UiDrawCmd::FillRect { rect: modal, color: pal.bg_panel, radius: rad });
    cmds.push(UiDrawCmd::StrokeRect { rect: modal, color: pal.border_strong, radius: rad, stroke_width: 1.0 });

    let zh = lang.is_zh();
    let close_x = RectF::new(mx + mw - space::OUTER - 26.0, my + (hdr_h - 26.0) * 0.5, 26.0, 26.0);
    let win_title = if zh { "关于" } else { "About" };
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(mx + space::OUTER, my + (hdr_h - 26.0) * 0.5, (close_x.x - mx - space::OUTER - space::SECTION).max(160.0), 26.0),
        text: win_title.into(),
        font_size: 16.0,
        color: pal.text_primary,
        bold: true,
        align: TextAlign::Left,
    });

    cmds.push(UiDrawCmd::FillRect { rect: close_x, color: pal.bg_capsule, radius: 13.0 });
    crate::material_icons::emit_icon(cmds, close_x, 15.0, pal.text_primary, crate::material_icons::CLOSE);
    hits.push((close_x, ModalAction::Close));

    cmds.push(UiDrawCmd::Line {
        x0: mx + space::OUTER,
        y0: my + hdr_h,
        x1: mx + mw - space::OUTER,
        y1: my + hdr_h,
        color: pal.border_subtle,
        stroke_width: 1.0,
    });

    let body_x = mx + space::OUTER;
    let body_w = mw - space::OUTER * 2.0;
    let body_y = my + hdr_h + 14.0;
    let footer_y = my + mh - footer_h;

    // Cross-platform App Icon Logo (full-bleed 60x60, NO outer frame)
    let logo_sz = 60.0_f32;
    let logo_box = RectF::new(body_x, body_y, logo_sz, logo_sz);
    cmds.push(UiDrawCmd::ThumbBitmap {
        rect: logo_box,
        thumb_id: THUMB_ID_APP_LOGO,
        radius: 13.0,
    });

    let info_x = logo_box.right() + space::SECTION + 2.0;
    let info_w = (body_x + body_w - info_x).max(180.0);
    let header_line = if zh {
        format!("{} {}  ·  更新日期：{}", lang.app_title(), APP_VERSION, APP_UPDATED_DATE)
    } else {
        format!("{} {}  ·  Updated: {}", lang.app_title(), APP_VERSION, APP_UPDATED_DATE)
    };
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(info_x, body_y + 8.0, info_w, 24.0),
        text: header_line,
        font_size: 14.8,
        color: pal.text_primary,
        bold: true,
        align: TextAlign::Left,
    });
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(info_x, body_y + 34.0, info_w, 20.0),
        text: if zh {
            "免费开源的全能看图与文件预览工具（Windows / macOS）"
        } else {
            "Free & Open-Source All-in-One Media & Document Viewer (Win / macOS)"
        }
        .into(),
        font_size: 11.8,
        color: pal.text_muted,
        bold: false,
        align: TextAlign::Left,
    });

    // Clean, comfortable plain-language scrollable introduction card (expands dynamically with taller modal!)
    let desc_y = logo_box.bottom() + 12.0;
    let bottom_meta_h = 44.0;
    let don_h = if mh >= 620.0 { 156.0 } else { 142.0 };
    let desc_card_h = (footer_y - bottom_meta_h - don_h - 26.0 - desc_y).clamp(146.0, 280.0);
    let desc_card = RectF::new(body_x, desc_y, body_w, desc_card_h);
    cmds.push(UiDrawCmd::FillRect { rect: desc_card, color: pal.bg_card, radius: 8.0 });
    cmds.push(UiDrawCmd::StrokeRect { rect: desc_card, color: pal.border_subtle, radius: 8.0, stroke_width: 1.0 });

    let desc_vp = RectF::new(desc_card.x + 14.0, desc_card.y + 8.0, (desc_card.w - 36.0).max(120.0), desc_card_h - 42.0);
    let desc_fs = 12.0_f32;
    let desc_lh = 18.0_f32;
    let wrapped_lines = wrap_about_lines(lang.t("about_desc"), desc_vp.w, desc_fs);
    let content_h = wrapped_lines.len() as f32 * desc_lh + 4.0;
    let desc_max_scroll = (content_h - desc_vp.h).max(0.0);
    let clamped_scroll = desc_scroll_y.clamp(0.0, desc_max_scroll);

    cmds.push(UiDrawCmd::PushClip(desc_vp));
    for (i, line) in wrapped_lines.iter().enumerate() {
        let ly = desc_vp.y + i as f32 * desc_lh - clamped_scroll;
        if ly + desc_lh >= desc_vp.y && ly <= desc_vp.bottom() && !line.is_empty() {
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(desc_vp.x, ly, desc_vp.w, desc_lh),
                text: line.clone(),
                font_size: desc_fs,
                color: pal.text_secondary,
                bold: false,
                align: TextAlign::Left,
            });
        }
    }
    cmds.push(UiDrawCmd::PopClip);

    let desc_sb_track = if desc_max_scroll > 1.0 {
        let track = RectF::new(desc_card.right() - 12.0, desc_vp.y + 2.0, 5.0, (desc_vp.h - 4.0).max(16.0));
        crate::modes::emit_scrollbar(cmds, track, clamped_scroll, desc_max_scroll, content_h, false);
        Some(track)
    } else {
        None
    };

    cmds.push(UiDrawCmd::Line {
        x0: desc_card.x + 14.0,
        y0: desc_card.bottom() - 32.0,
        x1: desc_card.right() - 14.0,
        y1: desc_card.bottom() - 32.0,
        color: pal.border_subtle,
        stroke_width: 0.8,
    });
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(desc_card.x + 14.0, desc_card.bottom() - 28.0, desc_card.w - 28.0, 22.0),
        text: if zh {
            "声明：该软件完全免费，禁止以任何形式出售、贩卖、反编译等。"
        } else {
            "Notice: This software is completely free; any form of sale, resale, or reverse engineering is prohibited."
        }
        .into(),
        font_size: 11.4,
        color: pal.badge_blue,
        bold: true,
        align: TextAlign::Left,
    });

    // Donation Support Card (捐赠支持 + 2 centered QR codes + green WeChat / blue Alipay labels)
    let don_y = desc_card.bottom() + 10.0;
    let don_h = (footer_y - bottom_meta_h - 8.0 - don_y).clamp(112.0, 168.0);
    let don_card = RectF::new(body_x, don_y, body_w, don_h);
    cmds.push(UiDrawCmd::FillRect { rect: don_card, color: pal.bg_card, radius: 8.0 });
    cmds.push(UiDrawCmd::StrokeRect { rect: don_card, color: pal.border_subtle, radius: 8.0, stroke_width: 1.0 });

    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(don_card.x + 12.0, don_card.y + 6.0, don_card.w - 24.0, 20.0),
        text: if zh {
            "捐赠支持  ·  如果这款应用对你有帮助，欢迎扫码支持我，谢谢!"
        } else {
            "Support & Donate  ·  If this app helps you, feel free to scan a QR code to support me, thank you!"
        }
        .into(),
        font_size: 11.8,
        color: pal.text_primary,
        bold: true,
        align: TextAlign::Center,
    });

    let qr_sz = (don_h - 58.0).clamp(72.0, 102.0);
    let qr_gap = 34.0_f32;
    let total_qr_w = qr_sz * 2.0 + qr_gap;
    let qr_x1 = don_card.x + (don_card.w - total_qr_w) * 0.5;
    let qr_x2 = qr_x1 + qr_sz + qr_gap;
    let qr_y = don_card.y + 29.0;

    let label_1 = if zh { "微信" } else { "WeChat" };
    let label_2 = if zh { "支付宝" } else { "Alipay" };
    let wechat_green = ColorF::from_u8(7, 193, 96, 255);
    let alipay_blue = ColorF::from_u8(0, 122, 255, 255);
    for (qx, tid, lbl, lbl_col) in [
        (qr_x1, THUMB_ID_DONATE_QR1, label_1, wechat_green),
        (qr_x2, THUMB_ID_DONATE_QR2, label_2, alipay_blue),
    ] {
        let backing = RectF::new(qx - 3.0, qr_y - 3.0, qr_sz + 6.0, qr_sz + 6.0);
        cmds.push(UiDrawCmd::FillRect {
            rect: backing,
            color: ColorF::rgba(1.0, 1.0, 1.0, 0.96),
            radius: 7.0,
        });
        cmds.push(UiDrawCmd::ThumbBitmap {
            rect: RectF::new(qx, qr_y, qr_sz, qr_sz),
            thumb_id: tid,
            radius: 5.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(qx - 10.0, qr_y + qr_sz + 5.0, qr_sz + 20.0, 18.0),
            text: lbl.into(),
            font_size: 11.8,
            color: lbl_col,
            bold: true,
            align: TextAlign::Center,
        });
    }

    // Bottom centered contact email & copyright
    let meta_y = footer_y - bottom_meta_h - 2.0;
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(body_x, meta_y, body_w, 19.0),
        text: if zh {
            "联系邮箱：954097023@qq.com (必要请加附件)"
        } else {
            "Email: 954097023@qq.com (please attach files if needed)"
        }
        .into(),
        font_size: 11.4,
        color: pal.text_primary,
        bold: false,
        align: TextAlign::Center,
    });
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(body_x, meta_y + 20.0, body_w, 18.0),
        text: format!("{APP_COPYRIGHT}  ·  GPL-3.0-or-later"),
        font_size: 10.8,
        color: pal.text_muted,
        bold: false,
        align: TextAlign::Center,
    });

    cmds.push(UiDrawCmd::Line {
        x0: mx + space::OUTER,
        y0: footer_y,
        x1: mx + mw - space::OUTER,
        y1: footer_y,
        color: pal.border_subtle,
        stroke_width: 1.0,
    });

    let btn_y = footer_y + (footer_h - 28.0) * 0.5;
    let oss_btn = RectF::new(mx + space::OUTER, btn_y, 168.0, 28.0);
    cmds.push(UiDrawCmd::FillRect { rect: oss_btn, color: pal.bg_card, radius: 6.0 });
    cmds.push(UiDrawCmd::StrokeRect { rect: oss_btn, color: pal.border_strong, radius: 6.0, stroke_width: 1.0 });
    cmds.push(UiDrawCmd::Text {
        rect: oss_btn,
        text: lang.oss_notices().into(),
        font_size: 12.0,
        color: pal.text_primary,
        bold: false,
        align: TextAlign::Center,
    });
    hits.push((oss_btn, ModalAction::OpenOssNotices));

    let ok_btn = RectF::new(mx + mw - space::OUTER - 82.0, btn_y, 82.0, 28.0);
    cmds.push(UiDrawCmd::FillRect { rect: ok_btn, color: pal.accent, radius: 6.0 });
    cmds.push(UiDrawCmd::Text {
        rect: ok_btn,
        text: lang.t("btn_close").into(),
        font_size: 12.0,
        color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
        bold: true,
        align: TextAlign::Center,
    });
    hits.push((ok_btn, ModalAction::Close));
    (desc_max_scroll, desc_sb_track)
}

fn wrap_about_lines(text: &str, max_px: f32, font_size: f32) -> Vec<String> {
    let unit_px = (font_size * 0.57).max(4.0);
    let max_units = (max_px / unit_px).max(10.0);
    let char_u = |ch: char| -> f32 {
        if ch as u32 >= 0x2E80 {
            1.92
        } else if matches!(ch, 'i' | 'l' | 'I' | '1' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' | ' ') {
            0.62
        } else if matches!(ch, 'W' | 'M' | 'w' | 'm' | '@' | '%') {
            1.25
        } else if ch.is_ascii_uppercase() {
            1.08
        } else {
            0.95
        }
    };
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut cur_u = 0.0_f32;
    let mut last_break: Option<usize> = None;
    for ch in text.chars() {
        if ch == '\n' {
            lines.push(std::mem::take(&mut cur));
            cur_u = 0.0;
            last_break = None;
            continue;
        }
        let u = char_u(ch);
        if cur_u + u > max_units && !cur.is_empty() {
            if let Some(bp) = last_break {
                if bp > 0 && bp < cur.len() {
                    let tail = cur[bp..].trim_start().to_string();
                    cur.truncate(bp);
                    lines.push(cur.trim_end().to_string());
                    cur = tail;
                    cur_u = cur.chars().map(char_u).sum();
                    last_break = None;
                    cur.push(ch);
                    cur_u += u;
                    continue;
                }
            }
            lines.push(std::mem::take(&mut cur));
            cur_u = 0.0;
            last_break = None;
            if ch == ' ' {
                continue;
            }
        }
        if ch == ' ' || ch == '/' || ch == '-' || ch as u32 >= 0x2E80 {
            last_break = Some(cur.len() + ch.len_utf8());
        }
        cur.push(ch);
        cur_u += u;
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Pure-Rust scrollable Open-Source Software Notices modal with clean structured cards,
/// uniform aligned license/homepage action pills, and verified clickable HTTPS links.
/// Returns maximum scroll offset for clamping.
pub fn emit_oss_modal(
    win_w: f32,
    win_h: f32,
    scroll_y: f32,
    detached: bool,
    pal: ViewerPalette,
    lang: AppLang,
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<(RectF, ModalAction)>,
) -> f32 {
    let zh = lang.is_zh();
    if !detached {
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(0.0, 0.0, win_w, win_h),
            color: pal.bg_modal_backdrop,
            radius: 0.0,
        });
    }

    let hdr_h = 48.0;
    let footer_h = 54.0;
    let (mx, my, mw, mh, rad) = if detached {
        (0.0, 0.0, win_w, win_h, 0.0)
    } else {
        let mw = 840.0f32.min(win_w - 48.0);
        let mh = (win_h - 64.0).clamp(400.0, 680.0);
        ((win_w - mw) * 0.5, (win_h - mh) * 0.5, mw, mh, 12.0)
    };
    let modal = RectF::new(mx, my, mw, mh);

    cmds.push(UiDrawCmd::FillRect { rect: modal, color: pal.bg_panel, radius: rad });
    cmds.push(UiDrawCmd::StrokeRect { rect: modal, color: pal.border_strong, radius: rad, stroke_width: 1.0 });

    // Clean top header bar with subtle tinted background
    cmds.push(UiDrawCmd::FillRect {
        rect: RectF::new(mx + 1.0, my + 1.0, mw - 2.0, hdr_h - 1.0),
        color: pal.bg_card,
        radius: 0.0,
    });
    let close_x = RectF::new(mx + mw - space::OUTER - 26.0, my + (hdr_h - 26.0) * 0.5, 26.0, 26.0);
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(mx + space::OUTER, my + (hdr_h - 26.0) * 0.5, 220.0, 26.0),
        text: lang.t("oss_title_fmt").into(),
        font_size: 15.0,
        color: pal.text_primary,
        bold: true,
        align: TextAlign::Left,
    });
    let cnt_badge = RectF::new(mx + space::OUTER + 148.0, my + (hdr_h - 20.0) * 0.5, 76.0, 20.0);
    cmds.push(UiDrawCmd::FillRect { rect: cnt_badge, color: pal.bg_capsule, radius: 10.0 });
    cmds.push(UiDrawCmd::StrokeRect { rect: cnt_badge, color: pal.border_subtle, radius: 10.0, stroke_width: 0.8 });
    cmds.push(UiDrawCmd::Text {
        rect: cnt_badge,
        text: if zh { format!("{} 项组件", OSS_COMPONENTS.len()) } else { format!("{} Crates", OSS_COMPONENTS.len()) },
        font_size: 10.5,
        color: pal.badge_blue,
        bold: true,
        align: TextAlign::Center,
    });

    cmds.push(UiDrawCmd::FillRect { rect: close_x, color: pal.bg_capsule, radius: 13.0 });
    crate::material_icons::emit_icon(cmds, close_x, 15.0, pal.text_primary, crate::material_icons::CLOSE);
    hits.push((close_x, ModalAction::Close));

    cmds.push(UiDrawCmd::Line {
        x0: mx,
        y0: my + hdr_h,
        x1: mx + mw,
        y1: my + hdr_h,
        color: pal.border_strong,
        stroke_width: 1.0,
    });

    let viewport = RectF::new(
        mx + space::OUTER,
        my + hdr_h + space::SECTION,
        mw - space::OUTER * 2.0,
        mh - hdr_h - footer_h - space::SECTION * 2.0,
    );
    cmds.push(UiDrawCmd::PushClip(viewport));

    let card_w = viewport.w - 14.0;
    let mut cy = viewport.y - scroll_y;

    // Section 1 header: Third-Party Open-Source Components
    if cy + 24.0 >= viewport.y && cy <= viewport.bottom() {
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(viewport.x, cy + 4.0, 3.0, 14.0),
            color: pal.accent,
            radius: 1.5,
        });
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(viewport.x + 10.0, cy, card_w - 10.0, 22.0),
            text: if zh { "第三方开源组件与外部协同清单" } else { "Third-Party Open-Source Components & External Tools" }.into(),
            font_size: 13.0,
            color: pal.text_primary,
            bold: true,
            align: TextAlign::Left,
        });
    }
    cy += 30.0;

    // Clean, strictly-aligned component cards with uniform right-hand action pills
    let card_pad_x = 14.0_f32;
    let hp_pill_w = 64.0_f32;
    let lic_pill_w = 162.0_f32;
    let pill_h = 22.0_f32;

    for (idx, c) in OSS_COMPONENTS.iter().enumerate() {
        let card_h = 104.0;
        let card = RectF::new(viewport.x, cy, card_w, card_h);
        if card.bottom() >= viewport.y && card.y <= viewport.bottom() {
            cmds.push(UiDrawCmd::FillRect { rect: card, color: pal.bg_card, radius: 8.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: card, color: pal.border_subtle, radius: 8.0, stroke_width: 1.0 });

            // Top header row (y + 10..y + 32): Index Pill + Component Name & Version | Uniform License Pill + Homepage Pill
            let row1_y = card.y + 10.0;
            let num_r = RectF::new(card.x + card_pad_x, row1_y + 2.0, 24.0, 18.0);
            cmds.push(UiDrawCmd::FillRect { rect: num_r, color: pal.bg_capsule, radius: 4.0 });
            cmds.push(UiDrawCmd::Text {
                rect: num_r,
                text: format!("{:02}", idx + 1),
                font_size: 10.0,
                color: pal.text_muted,
                bold: true,
                align: TextAlign::Center,
            });

            // Right-aligned uniform pills (Homepage on far right, License pill immediately left of it)
            let hp_rect = RectF::new(card.right() - card_pad_x - hp_pill_w, row1_y, hp_pill_w, pill_h);
            let lic_rect = RectF::new(hp_rect.x - 6.0 - lic_pill_w, row1_y, lic_pill_w, pill_h);

            let title_x = num_r.right() + 8.0;
            let title_w = (lic_rect.x - title_x - 10.0).max(120.0);
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(title_x, row1_y, title_w, pill_h),
                text: format!("{}  ·  v{}", c.name, c.version),
                font_size: 12.8,
                color: pal.text_primary,
                bold: true,
                align: TextAlign::Left,
            });

            // License pill
            cmds.push(UiDrawCmd::FillRect {
                rect: lic_rect,
                color: ColorF::from_u8(26, 54, 42, 180),
                radius: 5.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: lic_rect,
                color: ColorF::from_u8(62, 152, 108, 120),
                radius: 5.0,
                stroke_width: 0.8,
            });
            cmds.push(UiDrawCmd::Text {
                rect: lic_rect.inset(4.0, 0.0),
                text: format!("{} ↗", c.license),
                font_size: 10.5,
                color: pal.badge_green,
                bold: false,
                align: TextAlign::Center,
            });
            hits.push((lic_rect, ModalAction::OpenUrl(c.license_url)));

            // Homepage pill
            cmds.push(UiDrawCmd::FillRect {
                rect: hp_rect,
                color: ColorF::from_u8(28, 46, 74, 185),
                radius: 5.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: hp_rect,
                color: ColorF::from_u8(78, 138, 220, 120),
                radius: 5.0,
                stroke_width: 0.8,
            });
            cmds.push(UiDrawCmd::Text {
                rect: hp_rect,
                text: if zh { "官网 ↗" } else { "Site ↗" }.into(),
                font_size: 10.5,
                color: pal.link,
                bold: false,
                align: TextAlign::Center,
            });
            hits.push((hp_rect, ModalAction::OpenUrl(c.homepage_url)));

            // Subtle internal divider
            let div_y = row1_y + pill_h + 8.0;
            cmds.push(UiDrawCmd::Line {
                x0: card.x + card_pad_x,
                y0: div_y,
                x1: card.right() - card_pad_x,
                y1: div_y,
                color: ColorF::from_u8(255, 255, 255, 16),
                stroke_width: 0.8,
            });

            // Row 2: Copyright line
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(card.x + card_pad_x, div_y + 5.0, card.w - card_pad_x * 2.0, 16.0),
                text: c.copyright.into(),
                font_size: 10.6,
                color: pal.text_muted,
                bold: false,
                align: TextAlign::Left,
            });

            // Row 3: Description body
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(card.x + card_pad_x, div_y + 23.0, card.w - card_pad_x * 2.0, 36.0),
                text: if zh { c.notice_zh } else { c.notice_en }.into(),
                font_size: 11.2,
                color: pal.text_secondary,
                bold: false,
                align: TextAlign::Left,
            });
        }
        cy += card_h + 10.0;
    }

    // Section 2: License full-text summary blocks with uniform action pills
    cy += 8.0;
    if cy + 24.0 >= viewport.y && cy <= viewport.bottom() {
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(viewport.x, cy + 4.0, 3.0, 14.0),
            color: pal.badge_green,
            radius: 1.5,
        });
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(viewport.x + 10.0, cy, card_w - 10.0, 22.0),
            text: lang.t("oss_lic_hdr").into(),
            font_size: 13.0,
            color: pal.text_primary,
            bold: true,
            align: TextAlign::Left,
        });
    }
    cy += 30.0;

    for blk in LICENSE_TEXT_BLOCKS {
        let card_h = 92.0;
        let card = RectF::new(viewport.x, cy, card_w, card_h);
        if card.bottom() >= viewport.y && card.y <= viewport.bottom() {
            cmds.push(UiDrawCmd::FillRect { rect: card, color: pal.bg_card, radius: 8.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: card, color: pal.border_subtle, radius: 8.0, stroke_width: 1.0 });
            let row1_y = card.y + 10.0;
            let url_w = 114.0_f32;
            let url_rect = RectF::new(card.right() - card_pad_x - url_w, row1_y, url_w, pill_h);
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(card.x + card_pad_x, row1_y, (url_rect.x - card.x - card_pad_x - 10.0).max(160.0), pill_h),
                text: blk.title.into(),
                font_size: 12.5,
                color: pal.text_primary,
                bold: true,
                align: TextAlign::Left,
            });
            cmds.push(UiDrawCmd::FillRect {
                rect: url_rect,
                color: ColorF::from_u8(28, 46, 74, 185),
                radius: 5.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: url_rect,
                color: ColorF::from_u8(78, 138, 220, 120),
                radius: 5.0,
                stroke_width: 0.8,
            });
            cmds.push(UiDrawCmd::Text {
                rect: url_rect,
                text: lang.t("oss_full_lic").into(),
                font_size: 10.5,
                color: pal.link,
                bold: false,
                align: TextAlign::Center,
            });
            hits.push((url_rect, ModalAction::OpenUrl(blk.url)));
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(card.x + card_pad_x, row1_y + pill_h + 6.0, card.w - card_pad_x * 2.0, 48.0),
                text: blk.body.into(),
                font_size: 11.0,
                color: pal.text_secondary,
                bold: false,
                align: TextAlign::Left,
            });
        }
        cy += card_h + 10.0;
    }

    cmds.push(UiDrawCmd::PopClip);

    let total_content_h = (cy + scroll_y) - viewport.y;
    let max_scroll = (total_content_h - viewport.h).max(0.0);

    // Visible interactive scrollbar track + thumb on the right edge of the Open-Source Notices modal
    if max_scroll > 1.0 {
        let track = RectF::new(viewport.right() - 6.0, viewport.y, 6.0, viewport.h.max(20.0));
        cmds.push(UiDrawCmd::FillRect {
            rect: track,
            color: ColorF::from_u8(255, 255, 255, 22),
            radius: 3.0,
        });
        let ratio = (viewport.h / total_content_h.max(1.0)).clamp(0.08, 1.0);
        let thumb_h = (track.h * ratio).clamp(28.0, track.h);
        let thumb_y = track.y + (scroll_y / max_scroll).clamp(0.0, 1.0) * (track.h - thumb_h);
        let thumb = RectF::new(track.x, thumb_y, track.w, thumb_h);
        cmds.push(UiDrawCmd::FillRect {
            rect: thumb,
            color: ColorF::from_u8(168, 178, 196, 170),
            radius: 3.0,
        });
    }

    // Footer bar (exact `space::OUTER` = 16px edges, `space::ITEM` = 8px peer button gap)
    let footer_y = my + mh - footer_h;
    cmds.push(UiDrawCmd::Line {
        x0: mx + space::OUTER,
        y0: footer_y,
        x1: mx + mw - space::OUTER,
        y1: footer_y,
        color: pal.border_subtle,
        stroke_width: 1.0,
    });
    let btn_y = footer_y + (footer_h - 28.0) * 0.5;
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(mx + space::OUTER, btn_y, 340.0, 28.0),
        text: lang.t("oss_hint").into(),
        font_size: 11.5,
        color: pal.text_muted,
        bold: false,
        align: TextAlign::Left,
    });
    let close_btn = RectF::new(mx + mw - space::OUTER - 82.0, btn_y, 82.0, 28.0);
    let copy_btn = RectF::new(close_btn.x - space::ITEM - 102.0, btn_y, 102.0, 28.0);
    cmds.push(UiDrawCmd::FillRect { rect: copy_btn, color: pal.bg_capsule, radius: 6.0 });
    cmds.push(UiDrawCmd::StrokeRect { rect: copy_btn, color: pal.border_strong, radius: 6.0, stroke_width: 1.0 });
    cmds.push(UiDrawCmd::Text {
        rect: copy_btn,
        text: lang.t("oss_copy_btn").into(),
        font_size: 12.0,
        color: pal.text_primary,
        bold: false,
        align: TextAlign::Center,
    });
    hits.push((copy_btn, ModalAction::CopyOssText));

    cmds.push(UiDrawCmd::FillRect { rect: close_btn, color: pal.accent, radius: 6.0 });
    cmds.push(UiDrawCmd::Text {
        rect: close_btn,
        text: lang.t("btn_close").into(),
        font_size: 12.0,
        color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
        bold: true,
        align: TextAlign::Center,
    });
    hits.push((close_btn, ModalAction::Close));

    max_scroll
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_oss_notices_include_verified_https_links_for_every_entry() {
        assert_eq!(OSS_COMPONENTS.len(), 30);
        assert_eq!(LICENSE_TEXT_BLOCKS.len(), 9);
        for c in OSS_COMPONENTS {
            assert!(!c.name.is_empty());
            assert!(!c.copyright.is_empty());
            assert!(!c.license.is_empty());
            assert!(c.homepage_url.starts_with("https://"), "Component {} missing HTTPS", c.name);
            assert!(c.license_url.starts_with("https://"), "Component {} missing license HTTPS", c.name);
        }
        for blk in LICENSE_TEXT_BLOCKS {
            assert!(blk.url.starts_with("https://"), "License {} missing HTTPS", blk.title);
            assert!(!blk.body.is_empty());
        }
        let full_zh = build_oss_plain_text(true);
        assert!(full_zh.contains("https://github.com/microsoft/windows-rs"));
        assert!(full_zh.contains("https://www.libraw.org/"));
        assert!(full_zh.contains("https://opensource.org/license/lgpl-2-1"));
        assert!(full_zh.contains("https://opensource.org/license/CDDL-1.0"));
    }
}
