<div align="center">

# 法律说明、免责声明与第三方开源清单 · Legal, Disclaimer & Open-Source Notices

**玖九查看器 V2.0.0 · Jojiu Viewer V2.0.0**  
`Copyright © 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.`  
**License**: [GNU General Public License v3.0 or later (GPL-3.0-or-later)](LICENSE) · **Updated**: 2026-12-31

[**🇨🇳 中文完整版**](#中文完整版) · [**🇺🇸 English Full Version**](#english-full-version)

</div>

---

# 中文完整版

> 切换到英文版：[**🇺🇸 Jump to English Full Version**](#english-full-version)

## 目录
- [一、许可范围、原创性与无担保声明](#一许可范围原创性与无担保声明)
- [二、纯只读安全边界与责任限制](#二纯只读安全边界与责任限制)
- [三、第三方依赖、动态库、外部工具、字体与商标说明](#三第三方依赖动态库外部工具字体与商标说明)
- [四、本地离线隐私与版权异议响应](#四本地离线隐私与版权异议响应)
- [五、第三方开源与外部组件清单（共 30 项）](#五第三方开源与外部组件清单共-30-项)
- [六、开源协议摘要与原文链接](#六开源协议摘要与原文链接)

---

### 一、许可范围、原创性与无担保声明
- 本仓库全部源代码与原创资产（涵盖 `Jojiu_UI` 与 `Jojiu_codec` 下的 9 个纯 Rust crate、WGSL/HLSL/MSL 着色器、原创应用图标 `ico/jojiuViewer.ico`、`ico/jojiuViewer.icns`、`ico/about_logo_128.png`、打包脚本及文档）依据 **[GNU GPL v3.0-or-later](LICENSE)** 开源发布。
- 根据 GPL-3.0 第 15 条（无担保声明）与第 16 条（责任限制），本软件免费按“现状（AS IS）”提供，不附带任何明示或暗示的适销性、特定用途适用性、零缺陷、硬件兼容性或持续技术支持承诺。
- 除第五节列明的第三方开源依赖、Google Material Icons（Apache-2.0）、运行时动态库及可选外部命令行工具外，其余代码与图标资产均基于公开技术标准独立编写，未包含任何厂商的闭源 SDK 或反编译代码。

### 二、纯只读安全边界与责任限制
- 本软件定位为**纯只读**媒体与文档审片工具，不对用户的原始照片、相机 RAW/DNG、超大型 PSB/BigTIFF、PDF/AI/PPTX/CBZ/CBR/SVG/CDR/EPS/DWG/DXF、3D 模型、Markdown 或视频原文件执行覆盖、原地转码或破坏性修改（仅当用户主动点击「导出帧」时在用户指定路径新建 PNG 文件）。
- 用户界面偏好、菜单选项、窗口几何记忆与星级索引在 Windows 端统一通过用户注册表 `HKCU\Software\JojiuViewer\Prefs` 持久化保存（便携版与安装版均零磁盘缓存文件，卸载时由 `--uninstall-cleanup` 彻底清除）；macOS 便携版保存于 `.app/Contents/Resources/prefs.ini`（随包删除零残留），安装版保存于 `~/.config/JojiuViewer`（卸载器一并清除）。超大图 `256×256` 流式瓦片金字塔的临时缓存文件附带系统内核级自动销毁标记（Windows `FILE_FLAG_DELETE_ON_CLOSE` / macOS `unlink`-on-open），进程退出后自动清理。
- 在任何情况下，作者及贡献者均不对因使用或无法使用本软件引发的任何直接、间接、附带、特殊或后果性损失（包括但不限于数据丢失、商业印刷或影视调色色差、业务中断或利润损失）承担赔偿责任。商业印刷或母版交付前，请务必做好原始备份并通过行业标准硬件校色流程复核。

### 三、第三方依赖、动态库、外部工具、字体与商标说明
- **完整组件披露**：第五节与软件内置「开源软件声明」弹窗完整列出了全部 **30 项** 编译依赖、动态库、图标与可选外部工具。
- **不打包第三方字体**：界面文字全部调用宿主系统原生文本服务（Windows DirectWrite / macOS CoreText）；SVG 与 PPTX 渲染按需读取本机已安装的系统字体，本仓库不包含、不分发任何第三方 `.ttf` / `.otf` 字体文件。
- **动态库与外部命令行隔离**：
  - `LibRaw`（`libraw.dll` / `libraw.dylib`，LGPL-2.1-only / CDDL-1.0）与 `libmpv`（`libmpv-2.dll` / `libmpv.2.dylib`，LGPL-2.1-or-later）均在运行时通过受限安全路径（`LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32`）按 C ABI 动态加载，未静态链接至主程序；用户可依据 LGPL-2.1 第 6 条自由替换为 ABI 兼容版本。若分发包附带预编译动态库，请同步注明其上游源码获取地址。
  - `FFmpeg / FFprobe`（LGPL-2.1-or-later）与 `LibreDWG (dwg2SVG)`（GPL-3.0-or-later）仅在用户本机自行安装时作为独立外部子进程调用，本仓库不捆绑、不链接、不分发上述程序。
- **商标声明**：文档和界面中提及的平台、硬件与品牌名称（Windows、macOS、Direct3D、Metal、Adobe、Photoshop、AutoCAD、Sony、Canon、Nikon、Fujifilm、Phase One、Hasselblad、Leica、DJI 等）均归各自商标权人所有，仅用于客观描述格式兼容，不构成任何官方授权或合作背书。

### 四、本地离线隐私与版权异议响应
- **100% 本地离线**：除用户主动点击弹窗或 Markdown 文档中的超链接由系统浏览器打开外，软件不发起任何后台联网请求、遥测统计或数据上传。
- **自愿捐赠与赞赏说明**：软件内及项目页面提供的赞赏二维码纯属用户对作者开发工作的自愿无偿支持，不构成软件销售合同、商业授权或付费技术支持承诺；是否捐赠不影响软件的全部免费使用。
- **内容合规与侵权异议处理**：用户须自行确保所浏览素材符合所在国家或地区的法律法规与著作权要求。若任何权利人认为本仓库存在涉嫌侵权的内容，请通过项目 GitHub Issue 附权属证明与具体定位联系维护者，核实后将第一时间修改或移除。

### 五、第三方开源与外部组件清单（共 30 项）

已与工作区 `Cargo.toml`、`Cargo.lock` 及内置 `Jojiu_UI/src/about_oss.rs` 同步核验：

| # | 组件名称 | 版本 | 接入方式 | 许可证 | 用途说明 | 官方主页与协议 |
|---:|:---|:---|:---|:---|:---|:---|
| 1 | `windows` / `windows-sys` | 0.58 / 0.59 | 编译依赖 (Win x64) | MIT / Apache-2.0 | Win32、D3D11、DXGI 1.6、Direct2D/DirectWrite、WIC、WCS 与 WinRT PDF 原生绑定 | [GitHub](https://github.com/microsoft/windows-rs) · [MIT](https://opensource.org/license/mit) |
| 2 | `naga` | 24.0 | 构建期依赖 (`build.rs`) | MIT / Apache-2.0 | 编译期将 4 组 WGSL 着色器转译为 HLSL SM5.0 / MSL 2.4，不进入运行态 | [GitHub](https://github.com/gfx-rs/wgpu) · [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| 3 | `objc2` 系列 (`objc2`, `foundation`, `app-kit`, `metal`, `quartz-core`, `core-graphics`, `core-foundation`) | 0.5 / 0.2 / 0.3 | 编译依赖 (macOS Universal) | MIT | macOS Universal (`arm64` Apple Silicon + `x86_64` Intel) 原生 AppKit、Metal/CoreGraphics 与 CoreText 绑定 | [GitHub](https://github.com/madsmtm/objc2) · [MIT](https://opensource.org/license/mit) |
| 4 | `moxcms` | 0.8 | 编译依赖 | BSD-3-Clause / Apache-2.0 | 16-bit 浮点 ICC 色彩引擎与 `65³` 四面体 3D LUT 烘焙 | [GitHub](https://github.com/awxkee/moxcms) · [BSD-3](https://opensource.org/license/bsd-3-clause) |
| 5 | `rawler` | 0.7 | 编译依赖 | LGPL-2.1 | 多品牌相机 RAW / DNG 传感器位流解包与元数据解析 | [GitHub](https://github.com/dnglab/dnglab) · [LGPL-2.1](https://opensource.org/license/lgpl-2-1) |
| 6 | `LibRaw` (`libraw.dll` / `libraw.dylib`) | 0.22.3 (0.22+) | 运行时动态加载 | LGPL-2.1-only / CDDL-1.0 | 特殊相机 RAW 回退解码与内嵌缩略图提取，支持用户自由替换 | [官网](https://www.libraw.org/) · [LGPL-2.1](https://opensource.org/license/lgpl-2-1) |
| 7 | `png` | 0.17 / 0.18 | 编译依赖 | MIT / Apache-2.0 | 逐行流式 8/16-bit 无损 PNG 解码与 ICC/cICP 读取 | [GitHub](https://github.com/image-rs/image-png) · [MIT](https://opensource.org/license/mit) |
| 8 | `zune-jpeg` | 0.4 / 0.5 | 编译依赖 | MIT / Apache-2.0 / Zlib | SIMD 加速高性能 JPEG 解码与内嵌 ICC 提取 | [GitHub](https://github.com/etemesi254/zune-image) · [MIT](https://opensource.org/license/mit) |
| 9 | `image` | 0.25 | 编译依赖 | MIT / Apache-2.0 | TIFF、WebP、BMP、GIF、QOI、TGA、ICO、PPM、HDR、EXR 多格式解码与 PNG 导出 | [GitHub](https://github.com/image-rs/image) · [MIT](https://opensource.org/license/mit) |
| 10 | `jxl-oxide` | 0.12 | 编译依赖 | MIT / Apache-2.0 | 纯 Rust 高位深 JPEG XL (`.jxl`) 解码与 ICC 提取 | [GitHub](https://github.com/tirr-c/jxl-oxide) · [MIT](https://opensource.org/license/mit) |
| 11 | `rav1d` | 1.1 | 编译依赖 | BSD-2-Clause | 纯 Rust 零 C 依赖 8/10/12-bit AV1 解码，支持离线原生 `.avif` / `.avifs` | [GitHub](https://github.com/memorysafety/rav1d) · [BSD-2](https://opensource.org/license/bsd-2-clause) |
| 12 | `zenavif-parse` | 0.7 | 编译依赖（未修改） | MPL-2.0 | 纯 Rust AVIF/AVIFS 容器盒、Grid、Alpha、ICC/nclx 与多帧动画轨道解析 | [GitHub](https://github.com/imazen/zenavif-parse) · [MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/) |
| 13 | `resvg` | 0.45 | 编译依赖（未修改） | MPL-2.0 | SVG/CDR/EPS 矢量树解析与回退光栅化、PPTX 幻灯片渲染 | [GitHub](https://github.com/linebender/resvg) · [MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/) |
| 14 | `acadrust` | 0.6.9 | 编译依赖（未修改） | MPL-2.0 | 纯 Rust 原生 AutoCAD DWG (R12–R2025) 与 DXF 解析 | [GitHub](https://github.com/hakanaktt/acadrust) · [MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/) |
| 15 | `psd` | 0.3 | 编译依赖 | MIT / Apache-2.0 | 标准 `.psd` 合成图回退解码 | [GitHub](https://github.com/chinedufn/psd) · [MIT](https://opensource.org/license/mit) |
| 16 | `kamadak-exif` | 0.6 | 编译依赖 | BSD-2-Clause | 相机 EXIF 拍摄参数、镜头信息与方向标签解析 | [GitHub](https://github.com/kamadak/exif-rs) · [BSD-2](https://opensource.org/license/bsd-2-clause) |
| 17 | `rayon` | 1.10 | 编译依赖 | MIT / Apache-2.0 | 多核并行去马赛克、重采样、LUT 烘焙与 3D 网格处理 | [GitHub](https://github.com/rayon-rs/rayon) · [MIT](https://opensource.org/license/mit) |
| 18 | `memmap2` | 0.9 | 编译依赖 | MIT / Apache-2.0 | 大体积 PSB 与非压缩巨图只读内存映射及局部 ROI 流式解码 | [GitHub](https://github.com/RazrFalcon/memmap2-rs) · [MIT](https://opensource.org/license/mit) |
| 19 | `flate2` | 1.1 | 编译依赖 | MIT / Apache-2.0 | PSB/PSD/TIFF Deflate 压缩流、PPTX/3MF/CDR/CBZ ZIP 容器与 EPS 流解压 | [GitHub](https://github.com/rust-lang/flate2-rs) · [MIT](https://opensource.org/license/mit) |
| 20 | `weezl` | 0.1 | 编译依赖 | MIT / Apache-2.0 | 巨幅 LZW TIFF / BigTIFF 多核流式按需解压缩与快速中断 | [GitHub](https://github.com/image-rs/lzw) · [MIT](https://opensource.org/license/mit) |
| 21 | `bytemuck` | 1.18 | 编译依赖 | Zlib / Apache-2.0 / MIT | GPU 常量缓冲与像素切片零拷贝安全转换 | [GitHub](https://github.com/Lokathor/bytemuck) · [Zlib](https://opensource.org/license/zlib) |
| 22 | `thiserror` | 2.0 | 编译依赖 | MIT / Apache-2.0 | 核心与编解码错误类型派生 | [GitHub](https://github.com/dtolnay/thiserror) · [MIT](https://opensource.org/license/mit) |
| 23 | `rfd` | 0.15 | 编译依赖 | MIT | 操作系统原生文件打开与保存对话框 | [GitHub](https://github.com/PolyMeilex/rfd) · [MIT](https://opensource.org/license/mit) |
| 24 | `wgpu` | 24.0 | 仅独立库 `jojiu_gpu`（主程序未链接） | MIT / Apache-2.0 | 仅用于离线 GPU 计算校验库与 FFI/Bench；`jojiu_ui` 主程序不链接 | [GitHub](https://github.com/gfx-rs/wgpu) · [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| 25 | `pollster` | 0.4 | 仅独立库 `jojiu_gpu`（主程序未链接） | Apache-2.0 / MIT | 离线 `jojiu_gpu` 轻量异步阻塞执行器 | [GitHub](https://github.com/zesterer/pollster) · [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| 26 | `libmpv` (`libmpv-2.dll` / `libmpv.2.dylib`) | 2.x | 可选运行时动态加载 | LGPL-2.1-or-later | 可选进程内硬件视频解码、HDR/SDR 色调映射与单帧导出 | [GitHub](https://github.com/mpv-player/mpv) · [LGPL-2.1](https://opensource.org/license/lgpl-2-1) |
| 27 | `FFmpeg / FFprobe / FFplay` | External CLI | 可选外部子进程 | LGPL-2.1-or-later | 用户本机已安装时用于扩展视频元数据探测、QTVR 柱面拼图、VVC HEIF 或回退抽帧 | [官网](https://ffmpeg.org/) · [LGPL-2.1](https://opensource.org/license/lgpl-2-1) |
| 28 | `LibreDWG` (`dwg2SVG`) | External CLI | 可选外部子进程 | GPL-3.0-or-later | 用户本机或同目录提供时可选将 `.dwg` 转为 SVG，未链接未分发 | [GNU](https://www.gnu.org/software/libredwg/) · [GPL-3.0](https://www.gnu.org/licenses/gpl-3.0.html) |
| 29 | `Google Material Icons` | 24×24 SVG 路径 | 矢量路径内置 | Apache-2.0 | 软件界面矢量图标，经系统原生路径绘制，不含字体文件 | [Google Icons](https://fonts.google.com/icons) · [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| 30 | `ruzstd` | 0.7 | 编译依赖 | MIT | 纯 Rust 多帧 Seekable Zstandard 流式解压，用于离线解析 Blender 3.0–5.0 Zstd `.blend` 原生 3D 网格、打包贴图与缩略图 | [GitHub](https://github.com/KillingSpark/zstd-rs) · [MIT](https://opensource.org/license/mit) |

### 六、开源协议摘要与原文链接
- **GNU GPL v3.0-or-later**（主程序协议）：https://www.gnu.org/licenses/gpl-3.0.html  
  赋予用户自由运行、研究、修改与再分发权利，衍生作品须保持同等开源，并保留版权声明及第 15/16 条无担保与责任限制条款。
- **MIT License**：https://opensource.org/license/mit  
  允许自由使用、修改与再分发，须保留版权与许可声明，按“现状”提供无担保。
- **Apache License 2.0**：https://www.apache.org/licenses/LICENSE-2.0  
  宽松许可且包含贡献者专利授权，须保留版权声明与 NOTICE 归属。
- **BSD 2-Clause / 3-Clause**：https://opensource.org/license/bsd-2-clause · https://opensource.org/license/bsd-3-clause  
  允许源码与二进制再分发，须保留版权与免责条款；3-Clause 另禁止未经许可使用作者名义背书。
- **Zlib License**：https://opensource.org/license/zlib  
  允许自由用于商业或非商业项目，须如实标明来源。
- **MPL-2.0**：https://www.mozilla.org/en-US/MPL/2.0/  
  文件级弱 Copyleft；本项目以未修改原样集成 `resvg`、`acadrust` 与 `zenavif-parse`，完全合规。
- **LGPL-2.1**：https://opensource.org/license/lgpl-2-1  
  `rawler` 编译依赖与主程序 GPL-3.0-or-later 完全兼容；`LibRaw` 与 `libmpv` 为独立动态库，用户可依法自由替换。
- **CDDL-1.0**：https://opensource.org/license/CDDL-1.0（`LibRaw` 双许可可选条款）

---

# English Full Version

> Switch to Chinese: [**🇨🇳 返回中文完整版**](#中文完整版)

## Table of Contents
- [1. License Scope, Clean-Room Originality & Disclaimer of Warranty](#1-license-scope-clean-room-originality--disclaimer-of-warranty)
- [2. Read-Only Safety Boundary & Limitation of Liability](#2-read-only-safety-boundary--limitation-of-liability)
- [3. Third-Party Libraries, External Tools, System Fonts & Trademarks](#3-third-party-libraries-external-tools-system-fonts--trademarks)
- [4. Offline Privacy & IP Takedown](#4-offline-privacy--ip-takedown)
- [5. Third-Party Open-Source & External Components (30 Items)](#5-third-party-open-source--external-components-30-items)
- [6. License Summaries & Official Texts](#6-license-summaries--official-texts)

---

### 1. License Scope, Clean-Room Originality & Disclaimer of Warranty
- All source code and original assets in this repository (9 pure-Rust crates across `Jojiu_UI` and `Jojiu_codec`, WGSL/HLSL/MSL shaders, original icon assets `ico/jojiuViewer.ico`, `ico/jojiuViewer.icns`, `ico/about_logo_128.png`, packaging scripts, and documentation) are released under the **[GNU General Public License v3.0 or later (GPL-3.0-or-later)](LICENSE)**.
- Pursuant to GPL-3.0 Sections 15 and 16, this software is provided free of charge strictly **"AS IS"**, without warranty of any kind, express or implied, including merchantability, fitness for a particular purpose, defect-free operation, hardware compatibility, or ongoing technical support.
- Except for the third-party crates, Google Material Icons (Apache-2.0), runtime shared libraries, and optional CLI tools disclosed in Section 5, all code and icon artwork were independently authored from public specifications without closed-source vendor SDKs or decompiled proprietary code.

### 2. Read-Only Safety Boundary & Limitation of Liability
- Jojiu Viewer operates strictly in **read-only** mode and does not overwrite, transcode in place, or destructively modify user photos, camera RAW/DNG, gigapixel PSB/BigTIFF, PDF/AI/PPTX/CBZ/CBR/SVG/CDR/EPS/DWG/DXF, 3D models, Markdown, or video files (the only file write occurs when the user explicitly clicks "Export Frame" to create a new PNG at a user-chosen path).
- User UI preferences, menu options, window placement, and star ratings are stored with zero disk cache files via the per-user Windows Registry (`HKCU\Software\JojiuViewer\Prefs`, completely wiped by `--uninstall-cleanup`) on Windows, and inside `.app/Contents/Resources/prefs.ini` (portable) or `~/.config/JojiuViewer` (installed, wiped by `Uninstall Jojiu Viewer.app`) on macOS. Scratch files created for the `256×256` lossless tile pyramid use OS kernel auto-delete flags (`FILE_FLAG_DELETE_ON_CLOSE` on Windows / `unlink`-on-open on macOS) and are reclaimed automatically on exit.
- In no event shall the authors or contributors be liable for any direct, indirect, incidental, special, or consequential damages (including data loss, color discrepancy in commercial print or mastering, business interruption, or lost profits) arising from the use or inability to use this software. Always maintain backups and verify critical production work on hardware-calibrated mastering pipelines.

### 3. Third-Party Libraries, External Tools, System Fonts & Trademarks
- **Full Attribution**: Section 5 and the in-app **Open-Source Software Notices** dialog disclose all **30** compiled crates, dynamically loaded libraries, icon assets, and optional CLI tools.
- **No Bundled Font Files**: UI text uses host OS typography services exclusively (Windows DirectWrite / macOS CoreText). SVG and PPTX rendering reads pre-installed host system fonts on demand; zero third-party `.ttf` or `.otf` font files are bundled or redistributed.
- **Dynamic Library & External CLI Isolation**:
  - `LibRaw` (`libraw.dll` / `libraw.dylib`, LGPL-2.1-only / CDDL-1.0) and `libmpv` (`libmpv-2.dll` / `libmpv.2.dylib`, LGPL-2.1-or-later) are loaded dynamically at runtime via hardened DLL search paths (`LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32`) through their C ABI and are never statically linked. Users may freely replace them with ABI-compatible builds per LGPL-2.1 Section 6. Any release archive bundling prebuilt binaries of these libraries should include links to their corresponding upstream source code.
  - `FFmpeg / FFprobe` (LGPL-2.1-or-later) and `LibreDWG (dwg2SVG)` (GPL-3.0-or-later) are invoked strictly as external subprocesses when installed by the user; neither is linked or distributed with this repository.
- **Trademarks**: All third-party product and brand names (Windows, macOS, Direct3D, Metal, Adobe, Photoshop, AutoCAD, Sony, Canon, Nikon, Fujifilm, Phase One, Hasselblad, Leica, DJI, etc.) remain the property of their respective owners and are cited solely to describe format compatibility.

### 4. Offline Privacy & IP Takedown
- **100% Offline**: The application makes zero background network requests, telemetry calls, or uploads. External URLs open only when explicitly clicked by the user.
- **Voluntary Donations**: Any donation QR codes or sponsorship links in the app or repository represent strictly voluntary support and do not establish a commercial contract, paid license, or support SLA. All features remain completely free regardless of donation.
- **User Content Compliance & IP Takedown**: Users are solely responsible for ensuring that viewed media files comply with applicable copyright law. Any rightsholder with an intellectual-property concern may open a GitHub Issue with proof of ownership and file location for prompt review and removal.

### 5. Third-Party Open-Source & External Components (30 Items)

Audited against workspace `Cargo.toml`, `Cargo.lock`, and built-in `Jojiu_UI/src/about_oss.rs`:

| # | Component | Version | Integration | License | Role | Official Links |
|---:|:---|:---|:---|:---|:---|:---|
| 1 | `windows` / `windows-sys` | 0.58 / 0.59 | Compiled (Win x64) | MIT / Apache-2.0 | Native Win32, D3D11, DXGI 1.6, Direct2D/DirectWrite, WIC, WCS & WinRT PDF bindings | [GitHub](https://github.com/microsoft/windows-rs) · [MIT](https://opensource.org/license/mit) |
| 2 | `naga` | 24.0 | Build-time (`build.rs`) | MIT / Apache-2.0 | Build-time WGSL→HLSL SM5.0 / MSL 2.4 transpiler (zero runtime footprint) | [GitHub](https://github.com/gfx-rs/wgpu) · [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| 3 | `objc2` suite (`objc2`, `foundation`, `app-kit`, `metal`, `quartz-core`, `core-graphics`, `core-foundation`) | 0.5 / 0.2 / 0.3 | Compiled (macOS Universal) | MIT | Native macOS Universal (`arm64` Apple Silicon + `x86_64` Intel) AppKit, Metal/CoreGraphics & CoreText bindings | [GitHub](https://github.com/madsmtm/objc2) · [MIT](https://opensource.org/license/mit) |
| 4 | `moxcms` | 0.8 | Compiled | BSD-3-Clause / Apache-2.0 | 16-bit float ICC color management engine & `65³` tetrahedral 3D LUT baker | [GitHub](https://github.com/awxkee/moxcms) · [BSD-3](https://opensource.org/license/bsd-3-clause) |
| 5 | `rawler` | 0.7 | Compiled | LGPL-2.1 | Multi-brand camera RAW/DNG sensor unpacking & metadata parsing | [GitHub](https://github.com/dnglab/dnglab) · [LGPL-2.1](https://opensource.org/license/lgpl-2-1) |
| 6 | `LibRaw` (`libraw.dll` / `libraw.dylib`) | 0.22.3 (0.22+) | Dynamic C ABI | LGPL-2.1-only / CDDL-1.0 | Fallback RAW decoding & embedded preview extraction (user-replaceable) | [Website](https://www.libraw.org/) · [LGPL-2.1](https://opensource.org/license/lgpl-2-1) |
| 7 | `png` | 0.17 / 0.18 | Compiled | MIT / Apache-2.0 | Streaming row-by-row 8/16-bit lossless PNG decoder & ICC/cICP reader | [GitHub](https://github.com/image-rs/image-png) · [MIT](https://opensource.org/license/mit) |
| 8 | `zune-jpeg` | 0.4 / 0.5 | Compiled | MIT / Apache-2.0 / Zlib | SIMD-accelerated JPEG decoder & embedded ICC extraction | [GitHub](https://github.com/etemesi254/zune-image) · [MIT](https://opensource.org/license/mit) |
| 9 | `image` | 0.25 | Compiled | MIT / Apache-2.0 | Bit-depth-preserving decoder for TIFF, WebP, BMP, GIF, QOI, TGA, ICO, PPM, HDR, EXR & PNG export | [GitHub](https://github.com/image-rs/image) · [MIT](https://opensource.org/license/mit) |
| 10 | `jxl-oxide` | 0.12 | Compiled | MIT / Apache-2.0 | Pure-Rust high-bit-depth JPEG XL (`.jxl`) decoder & ICC extraction | [GitHub](https://github.com/tirr-c/jxl-oxide) · [MIT](https://opensource.org/license/mit) |
| 11 | `rav1d` | 1.1 | Compiled | BSD-2-Clause | Pure-Rust zero-C 8/10/12-bit AV1 decoder for offline native `.avif` / `.avifs` | [GitHub](https://github.com/memorysafety/rav1d) · [BSD-2](https://opensource.org/license/bsd-2-clause) |
| 12 | `zenavif-parse` | 0.7 | Compiled (unmodified) | MPL-2.0 | Pure-Rust AVIF/AVIFS ISO BMFF container, grid, alpha, ICC/nclx & animation track parser | [GitHub](https://github.com/imazen/zenavif-parse) · [MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/) |
| 13 | `resvg` | 0.45 | Compiled (unmodified) | MPL-2.0 | SVG/CDR/EPS vector tree parsing & fallback rasterization, PPTX slide rendering | [GitHub](https://github.com/linebender/resvg) · [MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/) |
| 14 | `acadrust` | 0.6.9 | Compiled (unmodified) | MPL-2.0 | Pure-Rust AutoCAD DWG (R12–R2025) & DXF CAD parser | [GitHub](https://github.com/hakanaktt/acadrust) · [MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/) |
| 15 | `psd` | 0.3 | Compiled | MIT / Apache-2.0 | Standard `.psd` composite fallback decoder | [GitHub](https://github.com/chinedufn/psd) · [MIT](https://opensource.org/license/mit) |
| 16 | `kamadak-exif` | 0.6 | Compiled | BSD-2-Clause | Camera EXIF metadata, lens tags & orientation parser | [GitHub](https://github.com/kamadak/exif-rs) · [BSD-2](https://opensource.org/license/bsd-2-clause) |
| 17 | `rayon` | 1.10 | Compiled | MIT / Apache-2.0 | Multi-core parallelism for demosaicing, resampling, LUT baking & 3D meshes | [GitHub](https://github.com/rayon-rs/rayon) · [MIT](https://opensource.org/license/mit) |
| 18 | `memmap2` | 0.9 | Compiled | MIT / Apache-2.0 | Zero-copy read-only `mmap` for gigapixel PSB & uncompressed ROI streaming | [GitHub](https://github.com/RazrFalcon/memmap2-rs) · [MIT](https://opensource.org/license/mit) |
| 19 | `flate2` | 1.1 | Compiled | MIT / Apache-2.0 | Zlib/Deflate decompression for PSB/PSD/TIFF, PPTX/3MF/CDR/CBZ ZIP containers & EPS streams | [GitHub](https://github.com/rust-lang/flate2-rs) · [MIT](https://opensource.org/license/mit) |
| 20 | `weezl` | 0.1 | Compiled | MIT / Apache-2.0 | Multi-core streaming LZW decompression with fast cancellation for gigapixel TIFF / BigTIFF | [GitHub](https://github.com/image-rs/lzw) · [MIT](https://opensource.org/license/mit) |
| 21 | `bytemuck` | 1.18 | Compiled | Zlib / Apache-2.0 / MIT | Safe zero-copy `Pod` byte casting for GPU uniforms & pixel slices | [GitHub](https://github.com/Lokathor/bytemuck) · [Zlib](https://opensource.org/license/zlib) |
| 22 | `thiserror` | 2.0 | Compiled | MIT / Apache-2.0 | Structured error derivation across core & codec crates | [GitHub](https://github.com/dtolnay/thiserror) · [MIT](https://opensource.org/license/mit) |
| 23 | `rfd` | 0.15 | Compiled | MIT | Native OS file open/save dialogs | [GitHub](https://github.com/PolyMeilex/rfd) · [MIT](https://opensource.org/license/mit) |
| 24 | `wgpu` | 24.0 | Standalone `jojiu_gpu` only (excluded from `jojiu_ui`) | MIT / Apache-2.0 | Offline GPU compute validation crate for FFI/Bench; not linked into main app | [GitHub](https://github.com/gfx-rs/wgpu) · [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| 25 | `pollster` | 0.4 | Standalone `jojiu_gpu` only (excluded from `jojiu_ui`) | Apache-2.0 / MIT | Minimal async executor for offline `jojiu_gpu` | [GitHub](https://github.com/zesterer/pollster) · [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| 26 | `libmpv` (`libmpv-2.dll` / `libmpv.2.dylib`) | 2.x | Optional dynamic C ABI | LGPL-2.1-or-later | Optional hardware video decoding, HDR/SDR tone mapping & frame export | [GitHub](https://github.com/mpv-player/mpv) · [LGPL-2.1](https://opensource.org/license/lgpl-2-1) |
| 27 | `FFmpeg / FFprobe / FFplay` | External CLI | Optional external subprocess | LGPL-2.1-or-later | Invoked only if already installed on host for extended video metadata, QTVR stitch, VVC HEIF or fallback | [Website](https://ffmpeg.org/) · [LGPL-2.1](https://opensource.org/license/lgpl-2-1) |
| 28 | `LibreDWG` (`dwg2SVG`) | External CLI | Optional external subprocess | GPL-3.0-or-later | Optional `.dwg`→SVG external CLI converter; not linked or distributed | [GNU](https://www.gnu.org/software/libredwg/) · [GPL-3.0](https://www.gnu.org/licenses/gpl-3.0.html) |
| 29 | `Google Material Icons` | 24×24 SVG paths | Built-in vector paths | Apache-2.0 | Royalty-free UI vector icons rendered via native OS paths (zero font files) | [Google Icons](https://fonts.google.com/icons) · [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| 30 | `ruzstd` | 0.7 | Compiled | MIT | Pure-Rust multi-frame Seekable Zstandard decompressor for Blender 3.0–5.0 Zstd `.blend` native 3D meshes, packed textures & thumbnails | [GitHub](https://github.com/KillingSpark/zstd-rs) · [MIT](https://opensource.org/license/mit) |

### 6. License Summaries & Official Texts
- **GNU GPL v3.0-or-later** (Main project license): https://www.gnu.org/licenses/gpl-3.0.html  
  Grants freedom to run, study, modify, and redistribute while preserving copyleft openness, attribution, and Section 15/16 warranty & liability disclaimers.
- **MIT License**: https://opensource.org/license/mit  
  Permits unrestricted use, modification, and redistribution with copyright & notice retention; provided "AS IS".
- **Apache License 2.0**: https://www.apache.org/licenses/LICENSE-2.0  
  Permissive license with explicit contributor patent grant; requires preserving copyright and NOTICE attributions.
- **BSD 2-Clause / 3-Clause**: https://opensource.org/license/bsd-2-clause · https://opensource.org/license/bsd-3-clause  
  Permits source/binary redistribution with attribution & disclaimer; 3-Clause prohibits unapproved endorsement.
- **Zlib License**: https://opensource.org/license/zlib  
  Permits commercial and non-commercial use provided origin is not misrepresented.
- **MPL-2.0**: https://www.mozilla.org/en-US/MPL/2.0/  
  File-level weak copyleft; `resvg`, `acadrust`, and `zenavif-parse` are incorporated completely unmodified in full compliance.
- **LGPL-2.1**: https://opensource.org/license/lgpl-2-1  
  `rawler` is fully compatible with GPL-3.0-or-later; `LibRaw` and `libmpv` are dynamically loaded and user-replaceable.
- **CDDL-1.0**: https://opensource.org/license/CDDL-1.0 (dual-license option for `LibRaw`)
