# 更新日志 / Changelog

本项目版本遵循 [Semantic Versioning](https://semver.org/) 规范。  
All notable changes to **Jojiu Viewer** are documented in this file.

> 快速跳转 / Jump to: [中文更新日志](#v200--2026-12-31) · [English Release Notes](#v200--2026-12-31-english)

---

## [V2.0.0] — 2026-12-31

### 架构与性能（Architecture & Performance）
- **原生五层纯 Rust 架构重构**：移除重型第三方 GUI 框架与运行时 `wgpu` 依赖，主程序直驱 Windows（Win32 + D3D11 + DXGI 1.6 + Direct2D 1.1 + DirectWrite）与 macOS Universal（`arm64` Apple Silicon + `x86_64` Intel，AppKit + Metal/CoreGraphics + CoreText，支持 macOS 12.0+），零 `.ttf` 字体驻留。
- **体积与依赖精简**：剥离主程序 `wgpu` 链接，合并去重 `jxl-oxide 0.12` 与 `moxcms 0.8`，替换重复嵌入的应用图标资源；macOS 打包脚本移除重复 `.dylib` 拷贝。
- **超低内存与巨图流式引擎**：支持 `256×256` 无损流式瓦片金字塔（系统内核级自动销毁临时文件 `FILE_FLAG_DELETE_ON_CLOSE` / `unlink`），以及面向超大型 `.psb`（`memmap2`）与巨幅 LZW/Deflate BigTIFF（无 `mmap` 锁自由并发定位直读 `seek_read`/`read_at` + `weezl`）的**世界坐标锁定多级 `256×256` GPU 瓦片网格引擎**——彻底消除 400–800 MB 内存暴涨，支持同行带 LZW 单次解压多瓦片切片、2D 盒式抗锯齿、单槽最新视口优先调度、拖拽方向预测与闲时四向双环静默预热（Windows `384` / macOS `224` 瓦片自适应显存 LRU）、32 MB 低内存条带缓存及超宽长卷后台中分辨底图升级，跟手丝滑零闪烁马赛克。
- **macOS Universal 深度优化**：零拷贝 `CGImage` 共享缓冲、`malloc_zone_pressure_relief` 内存回收、双槽位视口缓存、阴影/高光剪切与伪色监看、`rayon` 四模式全景投影、`ImageIO` 缩放缩略图 + QuickLook 视频缩略图、`LaunchServices` 文件关联与 Finder `openFile:`/`openURLs:` 回调。
- **确定性双端独立构建**：新增 `rust-toolchain.toml` 与拆分的独立云编译工作流 `.github/workflows/release-windows.yml` / `release-macos.yml`（Windows 与 macOS 互不阻塞、各自直发产物），锁定 `rustc 1.100.1`、`Cargo.lock` 与 `rust-lld` 链接器；精简 Windows 图标为全 DPI 标准 6 层 PNG 与简洁文件说明。

### 影像、RAW 与色彩管理（Imaging, RAW & Color Management）
- **454+ 相机 RAW 与白平衡域 RCD 去马赛克**：GPU Compute（512 行防 TDR 分带）与 CPU 双路径统一升级为白平衡域 RCD 去马赛克与三通道高光保真，大幅消除高对比边缘拉链锯齿与高光品红偏色；默认内置纯 Rust 14-bit Nikon HE/HE\* 解码器（`nikon-he-native`）并支持 Adobe `.dcp` 相机配置文件。
- **多品牌 RAW 内嵌预览与 EXIF 补全**：完善 Olympus (`ORF`)、Panasonic (`RW2`/`RAW`)、Fujifilm (`RAF`)、Minolta (`MRW`)、Canon (`CRW`)、Leaf (`MOS`)、Phase One (`IIQ`) 及 Netpbm (`PPM`) 的内嵌图与拍摄参数解析。
- **16-bit 浮点 ICC 与 HDR 校准**：`moxcms 0.8` 烘焙 `65³` 四面体 3D LUT（`ΔE₀₀ < 0.05`）；自动识别 Windows 11 `MHC2` 校准配置避免双重校色；支持每 2.5 秒自动监听与一键【刷新】热重载系统 ICC/HDR；支持 Windows HDR 模式下的系统 SDR 白点亮度适配，修复界面发灰问题。
- **新增 Apple `.icns` 支持**与 **360°/720° 解析球面雅可比无缝全景查看**（球面 / 小行星 / 水晶球 / 鱼眼）。
- **专业审片示波器与曝光监看**：768×320 Catmull-Rom 直方图（RGB 曲线不再叠加黑白灰层，保留独立黑白亮度视图）、升级版 1024×384 DaVinci 荧光波形图（静图与视频观感统一并按视频容器帧率实时刷新）、独立阴影/高光剪切告警，以及支持透明背景避让与视频 `HOOK MAIN` 管线实时联动的 ARRI / RED / Sony S-Log / 斑马纹伪色曝光监看。

### 视频审片（Video Inspection）
- **动态 `libmpv` 4K/8K 硬件与 HDR 管线**：支持 MP4 / MOV / MKV / WebM / HEVC / TS / M2TS 等主流容器与编码。
- **精准 HDR10 / SDR 色彩校准**：实时读取 DXGI 显示器 `MaxLuminance`，配合 `rgba16hf` FBO、`bt.2390` 动态峰值映射、`deband` 去色带与面板位深抖动。
- **流畅审片交互**：60 FPS 平滑时间轴与逐帧步进、倍速控制（双击恢复 `1.0×`）、滚轮与双击锚定缩放、左键拖拽平移、视频旋转/镜像、右键定格对比、单帧导出 PNG，以及视频播放/暂停下的实时伪色与示波器联动。

### CAD、3D 模型与文档（CAD, 3D & Documents）
- **双端矢量加速 AutoCAD `.dwg` / `.dxf`**：原生纯 Rust 解析 R12–R2025（`acadrust`），Windows 端通过 D3D11 独显管线、macOS 端通过 32×32 空间网格索引 CoreGraphics 矢量管线直接绘制线段、填充与文字标注（预读命中与冷打开全路径保持矢量加速，平移缩放零卡顿）；同时兼容外部可选 `dwg2SVG`。
- **D3D11 硬件 8×/4× MSAA 多贴图全彩 3D 审片引擎**：原生纯 Rust 支持 `.3mf`、`.stl`、`.obj`、`.glb`/`.gltf`、`.fbx`、`.blend`、`.ply`；新增 **Blender 2.x–5.0 多帧 Seekable Zstd `.blend`** 原生解析（`ruzstd` + `Mesh.attribute_storage` + 对象隔离 `DATA` 查表 + `Image.packedfiles` 打包贴图 + 节点树漫反射绑定）、**glTF 2.0 PBR 与卡通自发光（`emissiveTexture`）管线**（遵循 §3.7.3.1 蒙皮姿态规则与 `*_lod` 去重）及 **FBX Binary/ASCII 层级解析与外置贴图加载**；具备多材质批次贴图采样、40° CAD 折痕法线拆分、影棚半球柔和光照、无死角 360° 轨道旋转、指针锚定缩放、可拖拽折叠的 XYZ 方位立方体、`18cm×18cm` 热床显示、单模型独立双色配色与全彩 3D 缩略图自转开关。
- **原生交互式 Markdown 阅读器（`.md` / `.markdown`）**：支持本地/Base64/SVG 图片解码显示、可点击小三角展开收起的 HTML `<details>` / `<summary>` 折叠块（含嵌套与全部展开/收起）、GFM 表格、代码块、GitHub Alert 引用块、任务列表、锚点跳转、本地文档互跳、字号缩放与胶片条文档缩略图。
- **办公、平面矢量与流式漫画文档**：
  - **DWG 级双端实时 GPU 2D 矢量直绘（`.svg` / `.svgz` / `.cdr` / `.eps` / `.ps`）**：新增原生纯 Rust CorelDRAW `.cdr`（X4–2025 ZIP 与经典 v3–X3 RIFF 曲线/填充/描边及多页）与 PostScript / Adobe Illustrator AGM `.eps`/`.ps` 引擎（支持 AGM 渐变与内嵌图像、缩略图优先内嵌预览、并发解析去重与无效 Level-2 块跳过，6 MB 复杂 EPS 百毫秒级秒开）；Windows 端一次性编译为 Direct2D 1.1 硬件几何/画刷/位图，macOS 端同步预编译为 CoreGraphics 视锥直绘（含多层嵌套裁剪链），在 `6%–10000%` 缩放与高速拖拽下 0 模糊 60–240 FPS（含罕见滤镜/遮罩的 SVG 自动无缝回退至 `resvg` ROI）。
  - **高速 `.pdf` / `.ai` 句柄缓存与 2.4× 过扫预载**：Windows（WinRT `PdfDocument`）与 macOS（`CGPDFDocument`）双端新增 4 文件句柄 LRU 缓存，搭配 2.4× 大范围过扫预载、边缘 14% 提前后台补全与拖拽方向前瞻，彻底消除高倍拖拽清/糊分界线，同时支持连续滚动与多页导航。
  - **纯 Rust `.pptx`（主题色与中文字体增强）与流式 `.cbz`/`.cbr` 漫画归档（Komga `ComicInfo.xml`）**：零 Office 依赖解析多页 `.pptx`，新增 `ppt/theme/theme1.xml` 主题色、`normAutofit` 字号缩放与 `<a:ea>` 中文字体映射；`.cbz`/`.cbr` 支持尾部直读 ZIP/ZIP64、纯 Rust Store RAR4/RAR5 与压缩 RAR 管道提取，自动过滤 `__MACOSX` 并完整解析 Komga `ComicInfo.xml`（系列、卷号、作者、标签、分级、日漫阅读方向与简介）。
- **GIF / WebP / APNG 动图无限循环播放**：双端异步解码帧序列，首帧秒显、原生帧延迟流畅循环、空格暂停/继续，D3D11 单层防残影与完整 ICC 色彩管理。

### 界面、国际化与合规（UI, i18n & Legal）
- **全量免版权矢量图标**：界面图标全部替换为 Apache-2.0 的 Google Material Icons 矢量路径绘制。
- **独立可拖出弹窗**：设置与偏好、媒体与拍摄参数、关于、快捷键指南、开源软件声明均支持拖出主窗至桌面任意位置。
- **幻灯片、全局淡入淡出、分大类可逆文件关联与交互细节完善**：移除冗余延时摄影按钮，顶部栏内置淡入淡出幻灯片播放及 `0–10s` 时长输入框（缩放与幻灯片双击输入新增平滑闪烁竖条光标），设置与偏好新增**软件全局淡入淡出效果开/关**、**顶部栏 RAM 监控与幻灯片控件显隐开关**，以及**四大类独立开关 + 全局总开关 + 可点击弹出式「关联与格式说明」窗口（66 种主流扩展名明细与还原说明）**的双端可逆系统默认文件关联管理；精细收窄左右切图热区、缩小避让左下角 `?` 图标；修复胶片条分类计数对齐（`FBX`/`BLEND`/`CBR` 归入文档/3D）、暗色模式蓝色按钮对比度以及「清理」按钮延迟修剪工作集并抑制预读重解码反弹；支持「含子目录」递归扫描、「仅本次」筛选、20 种界面语言与星级评分持久化。
- **极低配置（2 GB 内存 / HDD / DX9-FL9-WARP / 800×600）极致架构优化与 0.0% 待机 CPU**：新增 4 维硬件自适应画像（物理内存、独显显存、D3D Feature Level 9_1–11_1/WARP 与机械硬盘 `StorageDeviceSeekPenaltyProperty` 自动检测）、全核心解码 crate 启用 `opt-level = 3` 提速解码、异步无阻塞打开文件与目录导入、主图优先 I/O 门控、Explorer 零解包缩略图缓存复用、超大 JPG/PNG/INSP 零落盘 WIC ROI 流式解码、拖拽双线性/停手 65 ms 无损 Lanczos-3 动静自适应、10 个非必要着色器与 3D 深度缓冲及独立弹窗懒加载；彻底移除定时 1s/2.5s 轮询，改用纯 `WM_DISPLAYCHANGE` 与 `WM_APP_WAKE` 事件驱动内核休眠，静止待机严格达成 **0.0% CPU** 且零假死。
- **原生离线 AVIF/AVIFS、复古/现代全格式动图与智能全景兼容升级**：
  - 引入 GPLv3 兼容的纯 Rust 零 C 依赖 **`rav1d 1.1`（BSD-2-Clause）** 与 **`zenavif-parse 0.7`（MPL-2.0）**，在无微软商店扩展与无 FFmpeg 的 Windows 10/11（含 LTSC / Tiny11 / 虚拟机）与 macOS 上原生离线解码 8/10/12-bit `.avif`（支持 Grid/Alpha/ICC/nclx/旋转镜像）与 `.avifs` 多帧动图。
  - 修复 D3D11 `IMMUTABLE` 纹理导致动图卡死首帧的回归，并新增纯 Rust 多帧解码引擎支持 **`.flc` / `.fli`、`.mng`（含 JNG JPEG 帧与全局 PLTE）、Amiga IFF `.anim`（Opt 3/5）** 及 **`.heics` / `.heifs` 图像序列** 完整循环播放；支持 Nokia H.266/VVC `.heif`（`vvic` Annex-B 提取）。
  - 新增 **Apple QTVR `.mov` 柱面全景自动拼接**（识别 `qtvr`/`pano` 原子，自动将旋转 90° 的柱面切片无缝拼合为正向 360° 全景）、**Insta360 `.insp` 实时 GPU 双鱼眼 360° 拼接**（走 JPEG 硬件 DCT 秒开快轨）、**全景图横/竖/宽幅柱面方向自适应**（`effective_pano_spans` + `orientation_flags` 联动），以及 Autopano `.pano` / krpano `.xml` 工程预览卡片；45 份多格式实测样本库达成 **45/45 全部通过**。
- **零缓存全量用户设置持久化、首次启动全收起与右键定位修复**：修复便携版无法保存用户配置的问题——Windows 端统一使用用户注册表 `HKCU\Software\JojiuViewer\Prefs`（零磁盘缓存文件，卸载时由 `--uninstall-cleanup` 彻底清除），macOS 便携版保存至 `.app/Contents/Resources/prefs.ini`；新增完整记忆 40+ 项菜单与偏好状态；**首次使用/首次安装默认全收起顶部工具栏、右侧信息栏、底部胶片条与状态栏**呈现极简纯画布（之后永久记住用户自己的展开/收起布局）；修复 Windows 右键「在文件夹中显示」在含空格路径下无法定位的问题（`explorer.exe` `raw_arg` 精准高亮选中）；Windows 便携版 `.zip` 同步内置 `libs/libmpv-2.dll` 与 `libs/libraw.dll` 实现真正到手即用，并精简 `opt-level` 压缩单文件体积。
- **双向多槽显存瞬切引擎与画质防模糊全面修复**：
  - 升级单槽单向预读为**双向多槽 GPU 显存瞬切缓存**（最高 5 槽：`N-2`/`N-1`/`N+1`/`N+2` + 切出画面零拷贝回存），预读触发延迟从 180 ms 缩短至 **25 ms** 并放行全部静态/动图/QTVR/INSP/AVIF/JXL/DWG 格式，左右往返切图实现 **< 0.5 ms 零等待秒开**；普通单次切图不再闪现 200px 模糊缩略图占位。
  - FFmpeg 抽帧/VVC/QTVR 管道从 zlib PNG 全面切换为**零压缩 BMP 直传**并启用 `-threads 0` 多核与单进程直出；AVIF 升级 `rayon` 并行行转换与双线性色度上采样；QTVR 柱面全景提升至 `8192px` 锐利拼接、`.insp` 双鱼眼底图提升至 `4096px`（低配 `2560px`）、小尺寸像素/复古动图（`<= 320px`）自动启用点对点锐利放大，彻底消除预览模糊。
- **开源合规**：全仓统一采用 `GNU GPL v3.0-or-later`，完善 [LEGAL.md](LEGAL.md) 与软件内置声明全部 30 项组件清单（含 `rav1d 1.1`、`zenavif-parse 0.7` 与 `ruzstd 0.7`）。

---

## [V2.0.0] — 2026-12-31 (English)

### Architecture & Performance
- **Native 5-tier Pure-Rust Architecture**: Removed heavy cross-platform UI toolkits and excluded `wgpu` from the main GUI binary. Drives Windows (`Win32 + D3D11 + DXGI 1.6 + Direct2D 1.1 + DirectWrite`) and macOS Universal (`arm64` Apple Silicon + `x86_64` Intel, `AppKit + Metal/CoreGraphics + CoreText`, macOS 12.0+) directly with zero bundled `.ttf` font files.
- **Binary Size & Dependency Deduplication**: Detached `jojiu_gpu` (`wgpu`) behind an optional feature, unified `jxl-oxide 0.12` and `moxcms 0.8` across the workspace, replaced duplicate icon payloads, and removed duplicate `.dylib` copies from the macOS bundle script.
- **Gigapixel Streaming**: `256×256` lossless tile pyramid with OS auto-deleting scratch files (`FILE_FLAG_DELETE_ON_CLOSE` / `unlink`) plus a **world-locked multi-level `256×256` GPU tile grid engine** for huge `.psb` (`memmap2`) and gigapixel LZW/Deflate BigTIFF files (zero-`mmap` lock-free positional `seek_read`/`read_at` + `weezl`)—eliminating 400–800 MB resident RAM spikes while delivering single-pass row-band LZW multi-tile slicing, 2D box anti-aliasing, a 1-slot latest-viewport scheduler, direction-aware pan prefetch + idle 4-direction 2-ring silent pre-warm (`384` Win / `224` macOS adaptive VRAM LRU), 32 MB lean strip cache, and background mid-res scroll upgrades for zero-shimmer panning.
- **macOS Universal Parity & Tuning**: Zero-copy `CGImage` sharing, `malloc_zone_pressure_relief` trimming, 2-slot viewport cache, shadow/highlight clipping & false-color overlays, multi-core `rayon` 4-mode panorama projection, `ImageIO` scaled thumbnails + QuickLook video thumbnails, `LaunchServices` file associations, and Finder `openFile:`/`openURLs:` delegate.
- **Deterministic Independent Dual-Platform Builds**: Added `rust-toolchain.toml` (`1.100.1`) and split release workflows `.github/workflows/release-windows.yml` & `release-macos.yml` (Windows and macOS build and publish independently without waiting for each other), plus a trimmed 6-layer Windows `.ico` and concise `FileDescription`.

### Imaging, RAW & Color Management
- **454+ Camera RAWs & White-Balance-Domain RCD Demosaicing**: Unified GPU Compute (512-row TDR-safe) and CPU WB-domain RCD demosaicing with 3-channel highlight headroom, Adobe `.dcp` camera profiles, and built-in pure-Rust 14-bit Nikon HE/HE\* decoding (`nikon-he-native`, enabled by default).
- **Multi-Brand Embedded Previews & EXIF**: Expanded fast embedded preview extraction and EXIF parsing for `ORF`, `RW2`, `RAF`, `MRW`, `CRW`, `MOS`, `IIQ`, and `PPM`.
- **16-bit Float ICC & Live HDR Calibration**: `moxcms 0.8` `65³` tetrahedral 3D LUTs (`ΔE₀₀ < 0.05`), Windows 11 `MHC2` double-calibration prevention, automatic 2.5s OS ICC/HDR watcher with manual Refresh, Windows HDR SDR-white-level UI adaptation, Apple `.icns` support, and 360°/720° analytic spherical-Jacobian panorama projection.
- **Studio Scopes**: 768×320 Catmull-Rom histogram (clean RGB decoupled from dedicated Luma tab), upgraded 1024×384 DaVinci waveform (unified photo/video look, live FPS-synced during video playback), decoupled shadow/highlight clipping alerts, and alpha-safe + `HOOK MAIN` video-integrated ARRI / RED / Sony S-Log / Zebra false color.

### Video Inspection
- **Dynamic `libmpv` 4K/8K Hardware & HDR Engine**: Supports MP4, MOV, MKV, WebM, HEVC, TS/M2TS, etc.
- **Calibrated HDR10 / SDR Playback**: Live DXGI `MaxLuminance` query, `rgba16hf` FBO, `bt.2390` dynamic peak tone-mapping, debanding, and display-matched dithering.
- **Interactive Controls**: 60 FPS smooth scrubbing, frame stepping, playback speed (double-click to reset `1.0×`), cursor-anchored zoom & drag pan, rotation/flip, right-click freeze-frame, PNG frame export, and live false-color & scope updates.

### CAD, 3D & Documents
- **Dual-Platform Vector-Accelerated AutoCAD `.dwg` / `.dxf`**: Pure-Rust R12–R2025 parsing (`acadrust`) with D3D11 hardware rendering on Windows and 32×32 spatial-indexed CoreGraphics vector rendering on macOS (consistent across both fresh loads and prefetch hits), plus optional external `dwg2SVG` support.
- **Hardware 8×/4× MSAA Multi-Texture 3D Viewer**: Native pure-Rust support for `.3mf`, `.stl`, `.obj`, `.glb`/`.gltf`, `.fbx`, `.blend`, and `.ply`—featuring **Blender 2.x–5.0 Multi-Frame Seekable Zstd `.blend`** (`ruzstd`, `Mesh.attribute_storage`, owner-scoped `DATA` blocks, `Image.packedfiles` & node-tree diffuse binding), **glTF 2.0 PBR + Toon (`emissiveTexture`) + §3.7.3.1 skinned pose & `*_lod` filtering**, and **FBX Binary/ASCII with sibling external texture loading**, alongside multi-texture batched D3D11 rendering, 40° CAD crease-angle normals, studio hemisphere lighting, unlimited 360° orbit, pointer-anchored zoom, draggable/collapsible XYZ orientation cube, `18cm×18cm` heatbed overlay, per-model dual-color customization, and full-color spinning 3D thumbnails.
- **Native Interactive Markdown Reader (`.md` / `.markdown`)**: Supports local/Base64/SVG image rendering, clickable `<details>` / `<summary>` collapsible sections (including nested blocks & Expand/Collapse All), GFM tables, fenced code blocks, GitHub Alerts, task lists, anchor & relative file navigation, text scaling, and filmstrip document thumbnails.
- **Design Vectors, Office & Streaming Comics**:
  - **DWG-Grade Dual-Platform Real-Time GPU 2D Vector Engine (`.svg` / `.svgz` / `.cdr` / `.eps` / `.ps`)**: Added pure-Rust CorelDRAW `.cdr` (X4–2025 ZIP & classic v3–X3 RIFF curves/fills/strokes, multi-page) and PostScript / Adobe Illustrator AGM `.eps`/`.ps` engines (AGM gradients, inline images, fast embedded thumbnails, deduplicated parsing & Level-2 fallback skipping—opening complex 6 MB EPS files in ~107 ms). Compiled once into hardware Direct2D 1.1 geometries/brushes/bitmaps on Windows and frustum-culled CoreGraphics `CGPath` on macOS (including nested clip chains) for 0-blur, 0-latency 60–240 FPS zoom & drag up to 10000% (automatic `resvg` fallback for exotic filters/masks).
  - **Cached `.pdf` / `.ai` Handles & 2.4× Overscan Preload**: Added 4-file LRU document handle caching on both Windows (`PdfDocument`) and macOS (`CGPDFDocument`) alongside 2.4× wide overscan preloading, 14% preemptive edge refill, and pan-direction lead to eliminate sharp/blurry drag seams, plus continuous scroll and multi-page navigation.
  - **Pure-Rust `.pptx` (Theme Colors & CJK Fonts) & Streaming `.cbz`/`.cbr` Comics (Komga `ComicInfo.xml`)**: Zero-Office multi-page `.pptx` viewer with `ppt/theme/theme1.xml` theme colors, `normAutofit` scaling & `<a:ea>` CJK font mapping, plus streaming `.cbz`/`.cbr` comic reader (tail-seek ZIP/ZIP64, pure-Rust Store RAR4/RAR5 + CLI pipe fallback for compressed RAR, `__MACOSX` filtering, and full Komga `ComicInfo.xml` metadata & tag parsing).
- **Infinite-Loop GIF / WebP / APNG Animations**: Dual-platform async frame-sequence playback with instant frame 0, authored per-frame timing, Space pause/resume, D3D11 single-mip anti-ghosting, and full ICC color management.

### UI, i18n & Legal
- **Slideshow, Global Fade, 4-Category File Association & Rebound-Free Trim**: Removed the redundant Timelapse toggle in favor of top-bar Slideshow playback with smooth fade in/out, editable `0–10s` timer & blinking input caret (shared with Zoom input), **Global Fade In / Out** master switch, **Settings toggles for Top-Bar RAM Monitor & Slideshow**, and **4-category reversible OS file association + Master switch + interactive Format Guide modal (66 extensions)**; fixed filmstrip category sum alignment (`FBX`/`BLEND`/`CBR` in Docs/3D), dark-theme blue link contrast, and rebound-free one-click memory/working-set trim (`GpuUploadOp::TrimWorkingSet` + post-trim prefetch/lookahead suppression); refined disjoint hover hot-zones for zero misclicks.
- **Extreme Low-End PC Optimization (2 GB RAM / HDD / DX9-FL9-WARP / 800×600) & True 0.0% Idle CPU**: Added 4D hardware profiling (RAM, dedicated VRAM, D3D Feature Level 9_1–11_1/WARP, and cached HDD seek-penalty detection), `opt-level = 3` on all hot decoder crates, non-blocking file picker and async folder enumeration, Main-First I/O Gate, Explorer cached-only thumbnail reuse, Zero-Disk WIC ROI streaming for large JPG/PNG/INSP, motion/still dynamic resampling (60 FPS pan + 65 ms exact Lanczos-3 settle), and lazy shaders / 3D depth buffer / detached modal popup; replaced 1s/2.5s timers with pure `WM_DISPLAYCHANGE` & `WM_APP_WAKE` event-driven kernel sleep for true **0.0% idle CPU** and zero `(Not Responding)` stalls.
- **Offline Pure-Rust AVIF/AVIFS, Full Animation Playback & Smart Panorama Adaptation**:
  - Integrated GPLv3-compatible pure-Rust **`rav1d 1.1` (BSD-2-Clause)** and **`zenavif-parse 0.7` (MPL-2.0)** for 100% offline native 8/10/12-bit `.avif` (grid, alpha, ICC/nclx, irot/imir) and animated `.avifs` decoding on clean Windows 10/11 (LTSC/Tiny11/VMs) and macOS.
  - Fixed D3D11 `IMMUTABLE` texture freeze on animated GIF/WebP/APNG frames and added pure-Rust multi-frame playback for **`.flc`/`.fli`, `.mng` (incl. JNG + global PLTE), Amiga IFF `.anim` (Opt 3/5)**, plus **`.heics`/`.heifs`** sequences and Nokia H.266/VVC `.heif` (`vvic` Annex-B extraction).
  - Added automatic **Apple QTVR `.mov` cylindrical panorama stitching**, real-time GPU **Insta360 `.insp` dual-fisheye 360° stitching** (with fast JPEG DCT overview + Zero-Disk ROI), **portrait/landscape/cylindrical panorama orientation adaptation**, and Autopano `.pano` / krpano `.xml` project preview cards (**45/45 pass** on the multi-format real-world corpus).
- **Zero-Cache Persistent Settings, Pure First-Run Canvas, Reveal-in-Folder Fix & Out-of-the-Box Portable ZIP**: Fixed portable builds not saving preferences (Windows persists cleanly in `HKCU\Software\JojiuViewer\Prefs` with zero disk cache files; macOS portable persists inside `.app/Contents/Resources/prefs.ini`); **first-time launch / fresh install now starts with all 4 chrome panels cleanly collapsed** (remembering user layout thereafter); fixed Windows right-click "Reveal in Folder" for paths with spaces via `explorer.exe` `raw_arg`; bundled `libs/libmpv-2.dll` & `libs/libraw.dll` into the Windows Portable ZIP for zero-setup video playback, and trimmed per-crate `opt-level` to reduce binary size.
- **Bidirectional Multi-Slot GPU Slide Cache & Sharp Preview Overhaul**:
  - Upgraded 1-way prefetch into a **bounded bidirectional GPU VRAM slide cache** (up to 5 slots: `N-2`/`N-1`/`N+1`/`N+2` + zero-copy outgoing frame parking) with a **25 ms** settle trigger across all image/vector/QTVR/INSP/AVIF/JXL/DWG formats for **< 0.5 ms instant back-and-forth switching**, and stopped flashing stretched 200px thumbnails on single clicks.
  - Replaced zlib PNG FFmpeg pipes with **zero-compression BMP pipes** + `-threads 0` multi-threading + single-process first-frame extraction; upgraded `avif_dec` with `rayon` parallel rows and bilinear chroma upsampling; raised QTVR stitching to `8192px` and `.insp` overview to `4096px` (`2560px` on low-RAM), and enabled crisp pixel-exact scaling for small `<= 320px` animations to eliminate blurry previews.
- **Apache-2.0 Google Material Icons**, detachable Settings / Info / About / Shortcuts / OSS Notices windows, recursive subfolder toggle, 20 UI languages, and full `GNU GPL v3.0-or-later` compliance across all 30 disclosed components in [LEGAL.md](LEGAL.md) and in-app notices.
