<div align="center">

<img src="ico/about_logo_128.png" alt="Jojiu Viewer Logo" width="96" />

# 玖九查看器 · Jojiu Viewer `V2.0.0`

**纯 Rust 双端原生无损影像、RAW、HDR 视频、CAD、3D 模型与文档审片工具**  
**Pure-Rust Native Lossless Image, Camera RAW, HDR Video, CAD, 3D & Document Viewer**

Windows 10/11 (x64) · macOS Universal (Apple Silicon arm64 + Intel x86_64 · macOS 12.0+) · `GNU GPL v3.0-or-later`

[**🇨🇳 简体中文**](#中文完整文档) · [**🇺🇸 English**](#english-documentation) · [**更新日志 / Changelog**](CHANGELOG.md) · [**法律与开源声明 / Legal**](LEGAL.md)

</div>

---

# 中文完整文档

> 切换到英文文档：[**🇺🇸 Jump to English Documentation**](#english-documentation)

## 目录导航

- [一、项目概述与核心指标](#一项目概述与核心指标)
- [二、六大工作流核心能力](#二六大工作流核心能力)
- [三、全格式支持基线（9 大类 · 243 个注册扩展名）](#三全格式支持基线9-大类--243-个注册扩展名)
- [四、系统架构与九大 Crate 模块](#四系统架构与九大-crate-模块)
- [五、可选运行时动态库与外部工具](#五可选运行时动态库与外部工具)
- [六、从源码编译与双端体积对齐](#六从源码编译与双端体积对齐)
- [七、完整快捷键与交互操作](#七完整快捷键与交互操作)
- [八、开源协议与安全边界](#八开源协议与安全边界)

---

## 一、项目概述与核心指标

在摄影后期、平面印刷、建筑 CAD、3D 打印和影视审片中，日常看图往往被迫在 Lightroom、Photoshop、AutoCAD、切片软件、视频播放器与 Markdown 工具之间频繁切换，既拖慢效率又占用大量内存。

> **🤡 作者自白（防劝退声明）**：说白了，这就是一名**原本只想安安静静挑几张 RAW 照片的摄影师📸，结果彻底放飞自我、啥都想顺便看一眼👀**的强迫症产物。日常工作里受够了“看张图要等 Lightroom 建库⏳、瞄眼图层要请出 Photoshop 内存起飞🚀、查个甲方 DWG 图纸得开 AutoCAD📐、看个 3MF 打印件要启动切片软件🧊、顺带还得另开视频播放器和文档阅读器🎬”的折磨——电脑风扇天天像要原地起飞🛫。一怒之下干脆管不住手😤，把摄影审片台、4K/8K HDR 监视器、CAD 看图桌、3D 模型转盘和 Markdown 阅读器全焊死进一个原生小窗口里🔧，生生造出了这么一台“**主业拍片、副业全能、绝不向内存和切换窗口低头的纯纯缝合怪🧬**”。别问为什么看图软件能看 3D 模型和 CAD，问就是“万一哪天用得上呢”🤷‍♂️！

**玖九查看器（Jojiu Viewer）** 是一套从底层用纯 Rust 编写的双端原生只读审片引擎。它不依赖 Electron、Qt、OpenGL 或运行态 `wgpu`，直接驱动操作系统底层图形与文字管线（Windows：`Win32 + D3D11 + DXGI 1.6 + Direct2D 1.1 + DirectWrite`；macOS Universal：`AppKit + Metal/CoreGraphics + CoreText`），在单个原生可执行文件中集成了 **9 大类 243 个扩展名**的快速无损只读预览、专业 16-bit 色彩管理与硬件加速审片能力。

| 核心维度 | 实测指标与工程实现 |
| :--- | :--- |
| **支持平台** | Windows 10 / 11 (`x86_64`)、macOS Universal（Apple Silicon `arm64` + Intel `x86_64`，macOS 12.0+） |
| **原生构建** | 纯 Rust 原生编译（Fat-LTO + Strip，未加壳防杀软误报），无 Electron / Qt / 字体包冗余 |
| **内存占用** | 空载约 `11–15 MB`，常规审片 `15–40 MB`，不打包任何 `.ttf` / `.otf` 字体文件 |
| **色彩管线精度** | 内部 32-bit 浮点线性光计算 + `moxcms 0.8` 16-bit ICC + GPU `65³` 四面体 3D LUT（`ΔE₀₀ < 0.05`） |
| **显示输出能力** | 自动协商真 16-bit scRGB HDR（Win）/ 16-bit EDR Display P3（macOS）/ 真 10-bit SDR / 8-bit GPU TPDF 抖动 |
| **隐私与文件安全** | **100% 纯只读、100% 本地离线**：绝不修改原始文件，无遥测、无静默联网，临时缓存随进程退出自动销毁 |

### 为什么选择玖九查看器（核心优势）
1. **一个轻量程序顶替多套重型软件**：看 RAW 不用等 Lightroom 建目录，看 24 GB PSB 不用开 Photoshop，看 DWG 不用装 AutoCAD，看 3MF/STL 不用开切片软件，看 4K HDR 视频和 Markdown 也不用额外切窗口。
2. **轻量原生与低内存控制**：不套 Electron / 浏览器内核 / Qt，不打包任何字体文件；日常审片稳态内存仅 `15–40 MB`，百兆像素巨幅 TIFF 与数十 GB PSB 通过流式瓦片与无 `mmap` 并发定位直读按需加载，低配机与笔记本同样流畅不卡顿。
3. **真 16-bit 色彩科学 & HDR 桌面深度适配**：很多轻量看图工具在 Windows 开启 HDR 后会整体发灰、过曝或忽略显示器校色。玖九内置 `moxcms` 16-bit 浮点 ICC + `65³` 3D LUT、Windows 11 `MHC2` 防双重校色、系统 SDR 白点自动缩放、实时直方图/波形图与电影级伪色监看，所见即所得。
4. **自研无损 RAW 与 GPU 硬件加速管线**：自研白平衡域 RCD 去马赛克与三通道高光恢复（抑制高对比斜线锯齿与高光偏色），配合 D3D11 硬件加速的 CAD 图纸绘制与 `8×/4× MSAA` 3D 模型渲染，兼顾原图精度与 60–240 FPS 交互手感。
5. **纯只读、零广告、完全离线可控**：不扫盘建索引、不改写用户原文件、无账号登录、无任何后台联网上报，适合注重素材隐私的个人创作者与工作室。

---

## 二、六大工作流核心能力

### 1. 常规照片、高位深图像与百兆像素流式看图
- **逐比特无损 1:1 与线性光缩放**：100% 缩放按物理像素点对点显示；非整数倍率采用线性光 Lanczos-3 采样配合 GPU 4×4 Lanczos-2 Mipmap 生成，避免硬件盒式滤波带来的摩尔纹与暗部变灰。
- **百兆像素与超大分层文件零爆内存**：
  - 超大 JPG / 16-bit PNG 按 256 行流式切片落盘为 `256×256` 无损瓦片金字塔，临时文件附带操作系统内核自动删除标记（Windows `FILE_FLAG_DELETE_ON_CLOSE` / macOS `unlink`-on-open），进程异常退出也零残留。
  - 超大型 `.psb`（已验证 24.6 GB 级别）与 4 GB+ LZW/Deflate BigTIFF 采用**世界坐标锁定多级 `256×256` GPU 瓦片网格引擎**：压缩巨幅 TIFF 改用无 `mmap` 锁自由并发定位直读（`seek_read` / `read_at`）消除数百 MB 常驻内存暴涨，配合 `weezl` 同行带 LZW 单次解压多瓦片切片、2D 盒式抗锯齿、单槽最新视口优先调度、拖拽方向预测 + 闲时四向双环静默预热（Windows `384` 瓦片 / macOS `224` 瓦片自适应显存 LRU）与超宽长卷后台中分辨底图升级，双端跟手丝滑、零闪烁马赛克。
- **极速秒切、全格式动图循环与智能 360° 全景**：零 `stat` 异步目录导入、主图优先 I/O 门控、**双向多槽 GPU 显存瞬切缓存（最高 5 槽：`N-2`/`N-1`/`N+1`/`N+2` + 切出画面零拷贝回存，< 0.5 ms 往返秒切）**、25 ms 极速双向预读、小尺寸像素动图锐利点对点放大、低配 2 GB/HDD/DX9(FL9)/WARP 极限自适应与 **0.0% 纯事件唤醒待机 CPU**；原生纯 Rust 离线支持 **8/10/12-bit `.avif` / `.avifs`**（`rav1d` + `zenavif-parse` 并行双线性色度上采样），并支持 **GIF / 动图 WebP / APNG / AVIFS / FLC / FLI / MNG(含JNG) / Amiga ANIM / HEICS / HEIFS 全格式多帧循环播放**；内置解析球面雅可比 180°/270°/360°/720° 无缝全景投影，支持 **Insta360 `.insp` 4K 实时 GPU 双鱼眼拼接**、**Apple QTVR `.mov` 8K 柱面全景自动拼接**、**横/竖/宽幅柱面方向自适应**及 Autopano `.pano` / krpano `.xml` 全景工程预览。
- **完整元数据与 AI 绘图参数**：支持 46 项双栏完整 EXIF 详情面板（镜头、焦距、冲印尺寸、色度采样、位深）与零依赖 AI 生图提示词解析（Stable Diffusion WebUI / ComfyUI / Flux / NovelAI）。

### 2. 多品牌相机 RAW 与 16-bit 色彩管理
- **454+ 相机 RAW / DNG 解码与「RAW 还原」双模式**：
  - **关闭「RAW 还原」**：优先瞬开内嵌高清预览图，支持快速挑片筛选。
  - **开启「RAW 还原」**：通过 GPU Compute（512 行防 TDR 分带）或 CPU 多核执行**白平衡域 RCD 去马赛克**与**三通道高光冗余恢复**，抑制高对比边缘拉链锯齿与高光偏色；原生支持 Adobe `.dcp` 相机配置文件与多品牌 EXIF/内嵌图（Sony `ARW`、Nikon `NEF`/`NRW`、Canon `CR2`/`CR3`/`CRW`、Fujifilm `RAF`、Olympus `ORF`、Panasonic `RW2`、Phase One `IIQ`、Hasselblad `3FR`/`FFF`、Leica/DJI `DNG`、Minolta `MRW`、Leaf `MOS` 等）。
  - **Nikon HE / HE\* 兼容**：内置纯 Rust 14-bit Nikon HE/HE\* 解码支持，并兼容外部 `LibRaw 0.22+` 与内嵌高清预览图。
- **专业色彩校准与 HDR 适配**：
  - 自动读取系统显示器 ICC 配置文件并烘焙 GPU `65³` 3D LUT；自动识别 Windows 11 `MHC2` 硬件校准配置，避免 DWM 与软件双重校色导致偏色。
  - 后台定时监听系统 ICC 与 Windows HDR 开关切换，亦可在右侧色彩栏一键点击【刷新】立即热重载。
  - Windows HDR 模式下自动读取系统 `DISPLAYCONFIG_SDR_WHITE_LEVEL` 缩放 UI 与 SDR 图像亮度，解决 HDR 桌面界面发灰问题。
- **审片示波器与曝光监看**：内置 `768×320` Catmull-Rom 抗锯齿直方图（纯净 RGB 分色曲线与独立亮度/黑白视图）、升级版 `1024×384` DaVinci 风格荧光波形图（静图与视频观感一致且按视频帧率实时驱动刷新）、独立阴影/高光剪切告警，以及支持透明背景避让与视频 `HOOK MAIN` 管线联动的 ARRI / RED / Sony S-Log / 95% IRE 斑马纹伪色曝光监看。

### 3. 4K / 8K 视频与 HDR10 审片（可选 `libmpv`）
- **广覆盖视频解码**：动态加载 `libmpv` 支持 MP4、MOV、MKV、WebM、HEVC/H.265、AVI、TS/M2TS、FLV、WMV、ProRes、DNxHR 等主流容器与编码，支持硬件解码与软解切换。
- **HDR10 / HLG 与 SDR 精准校准**：实时读取显示器 DXGI `MaxLuminance`，结合 `rgba16hf` 浮点帧缓冲、`bt.2390` 动态峰值映射、`deband` 去色带与面板位深匹配抖动，还原真实亮度层次并避免高光溢出或色彩断层。
- **专业审片操控**：载入默认暂停首帧，支持 60 FPS 平滑时间轴拖拽、左右键逐帧步进、倍速切换（双击倍速按钮复位 `1.0×`）、滚轮与双击锚定缩放、左键拖拽平移、视频 90° 旋转/镜像翻转、右键画面定格、无损单帧导出 PNG，以及视频播放/暂停状态下实时联动的伪色曝光监看与直方图/波形图。

### 4. AutoCAD 矢量 CAD、平面设计矢量与办公/漫画/Markdown 文档
- **双端矢量加速 AutoCAD `.dwg` / `.dxf`**：原生纯 Rust 解析 R12–R2025（`AC1009`–`AC1032`），Windows 端通过 D3D11 独显管线、macOS 端通过 32×32 空间网格索引 CoreGraphics 矢量管线直接绘制全部线段、填充与文字标注，拖拽平移与大幅缩放流畅无卡顿；如用户本机放置了可选外部工具 `dwg2SVG`（LibreDWG），也可自动协同。
- **DWG 级双端实时 GPU 2D 矢量直绘（`.svg` / `.svgz` / `.cdr` / `.eps` / `.ps`）**：
  - 原生纯 Rust 解析 **CorelDRAW `.cdr`**（X4–2025 ZIP + 经典 v3–X3 RIFF 曲线/填充/描边与多页）及 **PostScript / Adobe Illustrator AGM `.eps`/`.ps`**（DOS Binary 与 ASCII PostScript、AGM 渐变与内嵌图像流、极速缩略图与并发去重，6 MB 复杂 EPS 百毫秒级秒开）。
  - Windows 端一次性编译为硬件 **Direct2D 1.1 `ID2D1PathGeometry` / 渐变画刷 / `ID2D1Bitmap`**（含多层嵌套裁剪链与 O(1) 视锥剔除），macOS 端同步采用预编译 **CoreGraphics `CGPath` 视锥直绘**——在 `6%–10000%` 任意缩放与快速拖拽下全程 **0 等待、0 模糊、60–240 FPS**；对含罕见滤镜/遮罩的 SVG 自动无缝回退至高精度 `resvg` 视口渲染。
- **高速 `.pdf` / `.ai`、纯 Rust `.pptx` 与流式 `.cbz` 漫画包**：
  - `.pdf` / `.ai` 在 Windows（WinRT `PdfDocument`）与 macOS（`CGPDFDocument`）双端内置 **4 文件句柄 LRU 缓存** + **2.4× 大范围过扫预载（边缘 14% 提前后台补全 + 拖拽方向前瞻）**，彻底消除高倍拖拽时的清/糊分界线，同时支持连续滚动与多页导航胶囊。
  - 纯 Rust 零 Office 依赖解析多页 `.pptx`（支持 `ppt/theme/theme1.xml` 主题色、`normAutofit` 字号缩放与中文字体映射）；新增纯 Rust 流式 **`.cbz` / `.cbr` 漫画归档引擎**（ZIP/ZIP64 尾部直读、RAR4/RAR5 Store 纯 Rust 直读 + 压缩 RAR 管道提取、自然排序过滤 `__MACOSX`、单页原图与连续滚动无缝切换），并完整支持 **Komga `ComicInfo.xml` 漫画元数据与标签解析**。
- **原生交互式 Markdown 阅读器（`.md` / `.markdown`）**：
  - 支持文档内图片渲染（本地相对/绝对路径含空格路径、Base64 `data:image` 内嵌图、PNG/JPG/WebP/SVG/GIF 等全格式；远程外链图片在离线模式下展示可点击卡片）。
  - 完整支持 HTML `<details>` / `<summary>` 折叠展开块（含 `<details open>` 与多层嵌套），**可点击小三角（▶ / ▼）或标题行实时展开收起**，顶部提供「全部展开 / 全部收起」与字号缩放（`A- / 100% / A+`）。
  - 支持 GFM 表格、围栏代码块、引用与 GitHub Alert（`NOTE`/`TIP`/`WARNING`/`CAUTION`）、任务列表、文档内 `#anchor` 锚点跳转与本地相对文档跳转，并自动生成胶片条文档缩略图。

### 5. 硬件 8× MSAA 全彩多贴图 3D 模型审片
- 原生纯 Rust 支持 **`.3mf`、`.stl`、`.obj`、`.glb`/`.gltf`、`.fbx`、`.blend`、`.ply`** 交互式 3D 渲染与全彩胶片缩略图：
  - **`.blend`（Blender 2.x–5.0）**：内置多帧 Seekable Zstd（`ruzstd`）解压、Blender 5.0 `Mesh.attribute_storage` 与按对象隔离的 `DATA` 查表、`Image.packedfiles` 打包贴图提取及材质节点树漫反射绑定，离线秒开交互式全彩 3D。
  - **`.glb` / `.gltf`（glTF 2.0）**：完整支持 PBR 与卡通自发光（`emissiveTexture`）管线、§3.7.3.1 蒙皮绑定姿态防倒伏、`*_lod` 冗余网格自动去重与多材质批次独立贴图采样。
  - **`.fbx`（Binary v7100–7700 / ASCII）**：支持层级变换、`*_lod` 过滤、内嵌及同目录/`textures/` 外置漫反射贴图加载。
- Windows 端使用 D3D11 硬件多贴图批次管线、`8×/4×` 硬件 MSAA 抗锯齿、`D32_FLOAT` 深度缓冲、CAD **40° 折痕角法线拆分**与影棚半球柔和光照，兼顾硬边锐度与曲面顺滑度。
- 支持无死角 360° 四元数轨球旋转、指针锚定缩放、可拖拽旋转与折叠收起的 XYZ 基准方位立方体、`18cm×18cm` 打印热床网格、单模型独立双色外观配色、线框切换以及 3D 缩略图自转开关。

### 6. 桌面效率交互与全球化
- **灵活布局、幻灯片与全局淡入淡出**：顶部栏内置可调时长（`0–10s` 输入框与滚轮微调）的**淡入淡出幻灯片播放**，设置与偏好提供**软件全局淡入淡出效果开/关**（统一覆盖主画布/幻灯片、全部面板、HUD、菜单、弹窗与 Toast）；底部胶片条支持按类别筛选、**含子目录**递归浏览、**仅本次**拖入过滤、自由拉伸高度与平滑滚轮滚动；右侧信息栏可自定义各个功能模块开关。
- **零误触精准悬浮热区**：左上角（导航窗 / 3D XYZ 方位立方体）与左下角（状态栏）折叠小三角仅在鼠标移入对应角区热区时轻柔浮现，左下角 `?` 快捷键圆标紧凑收小并独立避让，画布左右中段切图悬浮箭头收窄为互不重叠热区，各浮窗零遮挡、零误触。
- **可拖出独立弹窗**：设置与偏好、完整拍摄参数、关于、快捷键指南、开源软件声明均可拖出软件主窗口停放到多屏任意位置。
- **全局视觉、零缓存持久化配置与分大类可逆系统关联**：内置 **20 种界面语言**、深色/浅色/跟随系统主题、WCAG 高对比度模式、星级评分持久化、**顶部栏 RAM 监控与幻灯片控件独立显隐开关**、缩放/幻灯片输入框平滑闪烁光标、一键**零反弹内存与工作集清理**（释放 GPU 预读缓存与屏外缩略图后即刻修剪工作集且不触发重解码反弹），以及**四大类独立开关 + 全局总开关 + 可点击交互式「关联与格式说明」弹窗（覆盖 66 种主流扩展名）**的双端可逆系统默认打开方式管理；**零磁盘缓存文件的全量菜单与偏好记忆**（Windows 统一写入 `HKCU\Software\JojiuViewer\Prefs`，macOS 便携版存包内 `Resources/prefs.ini`，卸载即彻底清除）；全量 UI 图标采用 Apache-2.0 的 Google Material Icons 矢量路径绘制。

---

## 三、全格式支持基线（9 大类 · 243 个注册扩展名）

系统采用**文件头魔数优先 + 扩展名兜底**的双重识别机制（定义见 [io.rs](Jojiu_codec/crates/jojiu_codec/src/io.rs)），防止扩展名错写导致无法读取：

| 类别 | 数量 | 核心代表格式 | 解码与渲染管线 |
| :--- | ---: | :--- | :--- |
| **1. 常规 / 现代 / HDR 图像** | 32 | `jpg`, `png`, `apng`, `webp`, `tif/tiff`, `heic/heif`, `avif`, `gif`, `ico`, `icns`, `bmp`, `tga`, `qoi`, `ppm`, `hdr`, `exr`, `psd` | `zune-jpeg` SIMD + `rav1d`/`zenavif-parse` 离线纯 Rust AVIF + `png` 流式切片 + `image` 位深保留 + OS WIC/ImageIO + 零落盘 ROI / 瓦片金字塔 |
| **2. 专业相机 RAW** | 45 (+TIFF-RAW) | `arw`, `nef`, `nrw`, `cr2`, `cr3`, `crw`, `dng`, `raf`, `orf`, `rw2`, `pef`, `srw`, `iiq`, `3fr`, `fff`, `x3f`, `mrw`, `kdc`, `mos` | GPU/CPU 白平衡域 RCD 去马赛克 + `rawler` + 内置 `nikon-he-native` + 动态 `LibRaw` + `.dcp` |
| **3. 视频容器与编码流** | 46 | `mp4`, `mov`, `mkv`, `webm`, `hevc`, `h265`, `h264`, `av1`, `avi`, `wmv`, `flv`, `ts`, `m2ts`, `mxf`, `prores`, `dnxhr` | 动态 `libmpv` 硬解/软解 + HDR10/SDR 校准 + 60 FPS 时间轴（可选外部 `ffmpeg`/`ffprobe`） |
| **4. 动态图 / JPEG XL / Live** | 9 (+gif/apng/webp) | `jxl`, `mng`, `avifs`, `heics`, `heifs`, `flc`, `fli`, `anim`, `gifv` | `jxl-oxide 0.12` + `rav1d` 纯 Rust AVIFS + `retro_anim_dec` (FLC/FLI/MNG/JNG/ANIM) + `anim_dec` 多帧序列引擎 |
| **5. 全景图像** | 8 | `360`, `pano`, `insp`, `insv`, `36p`, `qtvr`, `p2vr`, `krpano` | `pano_project.wgsl` 双鱼眼实时拼接 + QTVR 柱面自动拼图 + 横竖方向自适应投影（180°–720°）+ `.pano`/krpano `.xml` 预览 |
| **6. 2D 矢量图形** | 22 | `svg`, `svgz`, `ai`, `cdr`, `emf`, `wmf`, `odg`, `lottie`, `xps`, `afdesign`, `plt`, `hpgl`, `gbr` | 双端 Direct2D 1.1 / CoreGraphics 实时 GPU 矢量直绘 + 原生 CorelDRAW CDR 解析 + PDF/AI 句柄缓存 2.4× 过扫 |
| **7. 设计 / 分层 / 办公与漫画文档** | 31 | `psb`, `pdf`, `pptx`, `cbz`, `cbr`, `md`, `markdown`, `eps`, `ps`, `xcf`, `kra`, `indd`, `sketch`, `fig`, `djvu` | 24.6 GB PSB `memmap2` 瓦片 + 原生 AGM EPS GPU 直绘 + 流式 CBZ/CBR (ComicInfo.xml) + PDF + PPTX + Markdown |
| **8. 3D 模型与 CAD** | 41 | `3mf`, `stl`, `obj`, `glb`, `gltf`, `ply`, `dwg`, `dxf`, `fbx`, `dae`, `3ds`, `step`, `igs`, `blend`, `skp` | D3D11 硬件 8×/4× MSAA 3D 管线 + `acadrust` D3D11/CoreGraphics 硬件 CAD 引擎（可选外部 `dwg2SVG`） |
| **9. 天文与科学数据** | 9 | `fits`, `fit`, `fts`, `xisf`, `vic`, `asdf`, `h5`, `hdf`, `nc` | 纯 Rust FITS 解码器（完整保留 `BITPIX 8/16/32/-32/-64` 真实位深） |
| **合计** | **243** | — | **21 个优先级后端调度 + 魔数优先识别** |

<details>
<summary>点击展开查看全部 243 个注册扩展名完整明细（按 9 大类）</summary>

1. **常规 / 现代 / HDR 图像（32）**：`jpg`, `jpeg`, `jfif`, `jpe`, `png`, `apng`, `webp`, `tif`, `tiff`, `bmp`, `dib`, `gif`, `qoi`, `tga`, `pbm`, `pgm`, `ppm`, `pnm`, `jp2`, `pcx`, `sgi`, `ico`, `cur`, `icns`, `hdr`, `rgbe`, `pfm`, `exr`, `psd`, `heic`, `heif`, `avif`
2. **专业相机 RAW（45 + TIFF-RAW）**：`3fr`, `ari`, `arw`, `arq`, `bay`, `braw`, `cap`, `cri`, `crw`, `cr2`, `cr3`, `dcs`, `dcr`, `drf`, `k25`, `kdc`, `nef`, `nrw`, `erf`, `mef`, `mos`, `mrw`, `mdc`, `orf`, `pef`, `ptx`, `raf`, `rw2`, `raw`, `rwl`, `srw`, `x3f`, `r3d`, `gpr`, `iiq`, `eip`, `fff`, `dng`, `jxs`, `tco`, `pxn`, `rwz`, `srf`, `sr2`, `obm`
3. **视频容器与编码流（46）**：`mp4`, `mkv`, `mov`, `webm`, `avi`, `m4v`, `wmv`, `flv`, `f4v`, `ts`, `mts`, `m2ts`, `mpg`, `mpeg`, `mpe`, `vob`, `ogv`, `rm`, `rmvb`, `divx`, `xvid`, `3gp`, `3g2`, `asf`, `mxf`, `bik`, `smk`, `dv`, `y4m`, `mpv`, `mj2`, `mjpg`, `h264`, `h265`, `hevc`, `vvc`, `h266`, `av1`, `vp8`, `vp9`, `avs`, `avs2`, `avs3`, `dnxhd`, `dnxhr`, `prores`
4. **动态图 / JPEG XL / Live（9）**：`jxl`, `mng`, `avifs`, `heics`, `heifs`, `flc`, `fli`, `anim`, `gifv`
5. **全景图像（8）**：`qtvr`, `pano`, `insp`, `insv`, `36p`, `360`, `p2vr`, `krpano`
6. **2D 矢量图形（22）**：`svg`, `svgz`, `wmf`, `emf`, `odg`, `vml`, `mml`, `tvg`, `lottie`, `cgm`, `gle`, `plt`, `hpgl`, `hvif`, `ai`, `cdr`, `xps`, `xar`, `afdesign`, `qcc`, `gbr`, `ger`
7. **设计 / 分层 / 办公与漫画文档（31）**：`pdf`, `pptx`, `cbz`, `cbr`, `md`, `markdown`, `psb`, `indd`, `idml`, `eps`, `ps`, `xd`, `xcf`, `kra`, `pdn`, `ora`, `sai`, `clip`, `cpt`, `cd5`, `mdp`, `pld`, `ufo`, `upf`, `afphoto`, `sketch`, `fig`, `psp`, `djvu`, `pict`, `pct`
8. **3D 模型与 CAD（41）**：`3mf`, `amf`, `asy`, `blend`, `dae`, `fbx`, `gltf`, `glb`, `obj`, `ogex`, `ply`, `pov`, `prc`, `stl`, `u3d`, `wrl`, `x3d`, `xgl`, `xvl`, `hsf`, `3df`, `3ds`, `dgn`, `dwf`, `dwg`, `dxf`, `edrw`, `eprt`, `easm`, `igs`, `iges`, `jt`, `step`, `stp`, `3dm`, `3dxml`, `flt`, `ma`, `mb`, `skp`, `xaml`
9. **天文与科学数据（9）**：`fits`, `fit`, `fts`, `xisf`, `vic`, `asdf`, `h5`, `hdf`, `nc`

> 注：部分商业软件专有格式（如 `.skp`、`.braw`、`.r3d` 等）在文件包含内嵌预览图时可自动提取预览；若不含预览流则会明确提示对应格式状态。`.blend` 与 `.fbx` 已支持纯 Rust 原生 3D 网格解析与交互渲染。

</details>

---

## 四、系统架构与九大 Crate 模块

```mermaid
flowchart TB
    L1["L1 · Jojiu_UI (jojiu_ui)<br/>跨平台状态机 · 缩略图池 · 示波器 · Markdown阅读器 · 独立弹窗 · 20语言"]
    L2["L2 · jojiu_render (原生渲染层 + 编译期 naga 着色器)<br/>Windows: Win32 + D3D11 + DXGI 1.6 + Direct2D/DirectWrite<br/>macOS: AppKit + Metal 16-bit EDR/P3 + CoreText"]
    L3["L3 · 四组 WGSL 着色器 (编译期转译 HLSL SM5.0 / MSL 2.4)<br/>image_display · mipmap_lanczos · raw_demosaic_rcd · pano_project"]
    L4["L4 · jojiu_core + jojiu_tile<br/>8/16/32-bit 像素 · moxcms 0.8 16-bit ICC · 65³ 3D LUT · 256×256 流式瓦片金字塔"]
    L5["L5 · jojiu_codec + jojiu_platform<br/>243 扩展名 19 后端解码中枢 · WIC/WCS/WinRT & ImageIO/ColorSync 系统桥接"]
    EXT["可选外部运行组件 (运行时动态加载 / 独立子进程，不静态链接)<br/>libmpv · LibRaw · FFmpeg/FFprobe · LibreDWG (dwg2SVG)"]

    L1 --> L2
    L2 --> L3
    L1 --> L4
    L4 --> L5
    L5 -.动态加载 / 可选子进程.-> EXT
```

| 层级 | Crate | 路径 | 职责说明 |
| :--- | :--- | :--- | :--- |
| **L1** | `jojiu_ui` | `Jojiu_UI/` | 主程序入口、交互状态机、示波器、多模态控制、Markdown 阅读器、弹窗与 20 语言（不链接 `wgpu`） |
| **L2/L3** | `jojiu_render` | `Jojiu_codec/crates/jojiu_render/` | Win32/D3D11/D2D/DW & macOS Metal/CoreText 渲染后端 + `naga` 编译期转译 4 组 WGSL 着色器 |
| **L4** | `jojiu_core` | `Jojiu_codec/crates/jojiu_core/` | 多位深像素容器、`moxcms 0.8` 16-bit ICC、`65³` 3D LUT、Lanczos-3、内存预算与 LRU 缓存 |
| **L4** | `jojiu_tile` | `Jojiu_codec/crates/jojiu_tile/` | `256×256` 无损流式瓦片金字塔与内核自动销毁 NVMe 临时页存 |
| **L5** | `jojiu_codec` | `Jojiu_codec/crates/jojiu_codec/` | 9 大类 243 扩展名编解码中枢（RAW/DCP/PSB/BigTIFF/JXL/SVG/CDR/EPS/CBZ/CBR/PDF/PPTX/DWG/3D/视频/FITS/EXIF/AI 元数据） |
| **L5** | `jojiu_platform` | `Jojiu_codec/crates/jojiu_platform/` | Windows WIC/WCS/WinRT PDF 与 macOS ImageIO/ColorSync 原生系统桥接 |
| **辅助** | `jojiu_gpu` | `Jojiu_codec/crates/jojiu_gpu/` | 独立 `wgpu` 计算参考库（仅用于 `jojiu_ffi` / `jojiu_bench`，未编入主程序） |
| **辅助** | `jojiu_ffi` | `Jojiu_codec/crates/jojiu_ffi/` | 跨语言 C ABI 动态库接口 |
| **辅助** | `jojiu_bench` | `Jojiu_codec/crates/jojiu_bench/` | 画质、延迟与内存自动化基准测试套件 |

---

## 五、可选运行时动态库与外部工具

主程序**单文件即可直接运行**，图片、主流 RAW、PSB、SVG、PDF、PPTX、DWG/DXF、3D 模型与 Markdown 均可开箱即用。如需解锁视频硬解或扩展 RAW 回退，只需将对应动态库放到可执行文件同目录或 `libs/` 子目录（macOS 放到 `.app/Contents/Frameworks/`）即可自动加载：

| 扩展能力 | Windows 文件名 | macOS 文件名 | 协议 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| 4K/8K 视频硬解与 HDR10 播放 | `libmpv-2.dll` | `libmpv.2.dylib` | LGPL-2.1-or-later | 放同目录或 `libs/` 自动启用；官方构建：[mpv-winbuild](https://github.com/shinchiro/mpv-winbuild-cmake/releases) / `brew install mpv` |
| 特殊 RAW 回退（X3F / Nikon HE 等） | `libraw.dll` / `libraw_r.dll` | `libraw.dylib` | LGPL-2.1 / CDDL-1.0 | 放同目录或 `libs/` 自动启用（推荐 **LibRaw 0.22+**）：[libraw.org/download](https://www.libraw.org/download) / `brew install libraw` |
| 可选外部 DWG → SVG 转换器 | `dwg2SVG.exe` | `dwg2SVG` | GPL-3.0-or-later | 可选外部子进程；不放置也能用内置 `acadrust` 引擎直接打开 DWG |
| 可选扩展视频元数据探测 | `ffprobe.exe` / `ffmpeg.exe` | `ffprobe` / `ffmpeg` | LGPL-2.1-or-later | 仅在用户本机 PATH 已安装时按需调用 |

> **安装与开箱即用说明（安装版与便携版均开箱即用）**：
> - **Windows 安装包（`Setup.exe`）**：在 Releases 下载 `Jojiu-Viewer-V2.0.0-Windows-x64-Setup.exe`，双击安装即可（默认路径 `D:\Jojiu-Viewer`，默认勾选创建桌面快捷方式，**已内置 `libs/libmpv-2.dll` 与 `libs/libraw.dll` 安装即用**，卸载自动彻底清理）。
> - **Windows 便携免安装版（`.zip`）**：解压即用，**同样已内置 `libs/libmpv-2.dll` 与 `libs/libraw.dll`**，小白零配置直接播放 4K/8K 视频与解 RAW，且不产生磁盘缓存文件（删除文件夹即彻底无残留）。
> - **macOS Universal 拖曳安装包（`.dmg` / `.zip`）**：下载 `Jojiu-Viewer-V2.0.0-macOS-Universal.dmg`（或 `.zip`），将 `Jojiu Viewer.app` 拖入 `Applications` 即可使用（同时支持 **Apple Silicon M1–M6 与 Intel Mac，macOS 12.0+**，双架构均已全量自包含 `libmpv` 与 `LibRaw` 无需安装 Homebrew；首次打开若提示「无法验证开发者」或「已损坏」，右键图标选「打开」或在终端执行 `xattr -cr "/Applications/Jojiu Viewer.app"`）。
> - **自编译用户手动放置动态库结构**：
> ```text
> D:\Jojiu-Viewer\
> ├── Jojiu-Viewer-V2.0.0.exe
> └── libs/
>     ├── libmpv-2.dll      (4K/8K HDR 视频播放)
>     └── libraw.dll        (LibRaw 0.22+ 特殊 RAW 回退)
> ```

---

## 六、从源码编译与双端体积对齐

仓库根目录已锁定 [rust-toolchain.toml](rust-toolchain.toml)（`rustc 1.100.1`）、`Cargo.lock` 与 [.cargo/config.toml](.cargo/config.toml)（`rust-lld` + `-C link-self-contained=yes`），使用下方命令即可与独立双端工作流（[.github/workflows/release-windows.yml](.github/workflows/release-windows.yml) / [.github/workflows/release-macos.yml](.github/workflows/release-macos.yml)）云端构建保持一致的产物与体积：

### Windows 10 / 11 (`x86_64`)
```powershell
# 1. 工作区编译检查与单元测试
cargo check --workspace --locked --target x86_64-pc-windows-gnu
cargo test --locked --target x86_64-pc-windows-gnu -p jojiu_core -p jojiu_platform -p jojiu_codec -p jojiu_render --lib
cargo test --locked --target x86_64-pc-windows-gnu -p jojiu_ui

# 2. 编译 Release 主程序（纯 Rust 原生单可执行文件，不含 wgpu）
cargo build --release --locked --target x86_64-pc-windows-gnu -p jojiu_ui --bin jojiu_ui
```

### macOS Universal (`arm64` Apple Silicon + `x86_64` Intel · minOS 12.0)
```bash
# 1. 默认纯净打包（与 GitHub Actions 云端产物结构与体积保持对齐）
bash "macOS Apple Silicon（M1–M6）一键打包脚本/package_macos.sh"

# 2. 如需同时将本机 Homebrew 的 libmpv / libraw 打入 Contents/Frameworks/：
JOJIU_BUNDLE_HOMEBREW=1 bash "macOS Apple Silicon（M1–M6）一键打包脚本/package_macos.sh"
```

---

## 七、完整快捷键与交互操作

| 快捷键 / 鼠标操作 | 功能说明 |
| :--- | :--- |
| `←` / `→` / `Home` / `End` | 上一张 / 下一张 / 首张 / 末张（视频模式下逐帧步进） |
| `滚轮` / `+` / `-` | 以光标为中心平滑缩放（全景调 FOV / Markdown 与连续 PDF 上下滚动） |
| `左键拖拽` | 平移图片与视频 / 拖拽 360° 全景 / 无死角 360° 旋转 3D 模型 |
| `F` / `双击画布` / `Z` | 适合窗口 ↔ 记忆缩放倍率切换 |
| `Ctrl/⌘ + 0` / `Ctrl/⌘ + 1` | 适合窗口 (Fit) / 1:1 原始物理像素无损显示 |
| `0`–`5`（主键盘或小键盘） | 快速设置 1–5 星评分，按 `0` 清除星级（本地持久化） |
| `R` / `Shift + R` / `H` / `V` | 顺时针 / 逆时针旋转 90° / 水平翻转 / 垂直翻转（支持图片与视频） |
| `I` / `B` / `P` | 切换右侧信息栏 / 底部缩略图胶片条 / 360° 全景模式 |
| `Space` / `M` | 视频播放或暂停 / 静音（双击倍速按钮恢复 `1.0×`；右键视频画面定格） |
| `PageUp` / `PageDown` | PDF / AI / PPTX / CBZ / CBR / 多页 CDR 翻页，或 Markdown 整页滚动 |
| `Del` / `⌫` / `Ctrl/⌘ + Z` | 仅从当前胶片条移除 / 撤销移除（绝不删除磁盘原文件） |
| `Ctrl/⌘ + O` / `Ctrl/⌘ + W` | 打开文件 / 关闭当前项 |
| `Ctrl + Alt + Q` / `⌘ + ⌥ + Q` | 退出程序并记忆窗口位置、尺寸与最大化状态 |
| `双击顶部倍率胶囊` | 直接键入自定义缩放百分比（`6%` – `10000%`） |

---

## 八、开源协议与安全边界

- 本项目以 **[GNU General Public License v3.0 or later (GPL-3.0-or-later)](LICENSE)** 开源发布。
- 完整的无担保免责声明以及全部 **30 项** 第三方开源组件与官方协议链接请查阅 **[LEGAL.md](LEGAL.md)**。
- 版本演进记录请查阅 **[CHANGELOG.md](CHANGELOG.md)**。

---

# English Documentation

> Switch to Chinese: [**🇨🇳 返回中文完整文档**](#中文完整文档)

## Table of Contents

- [1. Overview & Key Metrics](#1-overview--key-metrics)
- [2. Core Capabilities Across 6 Workflows](#2-core-capabilities-across-6-workflows)
- [3. Format Support Baseline (9 Categories · 243 Extensions)](#3-format-support-baseline-9-categories--243-extensions)
- [4. System Architecture & 9 Rust Crates](#4-system-architecture--9-rust-crates)
- [5. Optional Runtime Libraries & External CLI Tools](#5-optional-runtime-libraries--external-cli-tools)
- [6. Building from Source (Local & GitHub Actions Parity)](#6-building-from-source-local--github-actions-parity)
- [7. Complete Keyboard Shortcuts & Interactions](#7-complete-keyboard-shortcuts--interactions)
- [8. License & Legal Notice](#8-license--legal-notice)

---

## 1. Overview & Key Metrics

Reviewing daily production assets often requires juggling Lightroom for RAWs, Photoshop for gigapixel PSBs, CAD tools for DWGs, slicers for 3MF/STL meshes, video players for HDR clips, and separate Markdown readers.

> **🤡 Author's Note (Fair Warning)**: Honestly, this started out as a humble tool for a photographer 📸 who just wanted to cull some RAW photos in peace—before spiralling completely out of control 🤯 into *"wait, what if I also want to peek at literally everything else?"* 👀 Tired of waiting for Lightroom catalogs to load ⏳, watching Photoshop eat half the RAM for one PSB 🚀, firing up AutoCAD just to pan a DWG 📐, opening a slicer for a 3MF print 🧊, and juggling separate video and Markdown apps 🎬 while the laptop fans sound like a jet engine about to take off 🛫—I snapped 😤 and welded a darkroom, an HDR video monitor, a CAD drafting table, a 3D turntable, and a doc reader into a single native window 🔧. Yes, it is a shameless **all-in-one Franken-viewer** 🧬 stitched together by a photographer with zero restraint. Don't ask why an image viewer renders 3D meshes and CAD drawings—the answer is always *"just in case I need to look at one today!"* 🤷‍♂️

**Jojiu Viewer** consolidates read-only inspection for all of these workflows into a single pure-Rust native application. With zero Electron, Qt, OpenGL, or runtime `wgpu` overhead, it drives native OS graphics and typography directly—**Win32 + D3D11 + DXGI 1.6 + Direct2D 1.1 + DirectWrite** on Windows, and **AppKit + Metal/CoreGraphics + CoreText** on macOS Universal (`arm64` + `x86_64`)—delivering 16-bit color management and hardware-accelerated rendering in a single native executable.

| Dimension | Measured Spec & Implementation |
| :--- | :--- |
| **Supported Platforms** | Windows 10 / 11 (`x86_64`), macOS Universal (`arm64` Apple Silicon + `x86_64` Intel, macOS 12.0+) |
| **Native Build** | Pure-Rust native compilation (Fat-LTO + Strip, unpacked to avoid AV false positives), zero Electron/Qt/font bloat |
| **Memory Usage** | ~`11–15 MB` idle, `15–40 MB` active browsing; zero bundled `.ttf` / `.otf` font files |
| **Color Precision** | 32-bit float linear pipeline + `moxcms 0.8` 16-bit ICC + GPU `65³` tetrahedral 3D LUT (`ΔE₀₀ < 0.05`) |
| **Display Output** | True 16-bit scRGB HDR (Win) / 16-bit EDR Display P3 (macOS) / True 10-bit SDR / 8-bit GPU TPDF dither |
| **Privacy & Safety** | **100% read-only, 100% offline**: never modifies source files, zero telemetry, kernel auto-deleting temp cache |

### Why Jojiu Viewer
1. **Six Workflows in One Lightweight App**: Inspect camera RAWs without waiting for Lightroom catalogs, open multi-gigabyte `.psb` files without Photoshop, pan `.dwg` drawings without AutoCAD, orbit `.3mf`/`.stl` meshes without a slicer, and review 4K HDR videos or `.md` docs in the same window.
2. **Lean Native Footprint**: Zero Electron, Qt, or bundled font files—using ~`11–15 MB` idle RAM and `15–40 MB` during active browsing, while handling gigapixel TIFFs & multi-GB PSBs via streaming tiles and zero-`mmap` positional reads without resident RAM bloat.
3. **True 16-Bit Color & Windows HDR Adaptation**: Unlike lightweight viewers that look washed out or double-calibrated under Windows HDR, Jojiu pairs `moxcms` 16-bit float ICC + `65³` 3D LUTs with Windows 11 `MHC2` detection, live `DISPLAYCONFIG_SDR_WHITE_LEVEL` scaling, studio scopes, and false-color exposure overlays.
4. **Custom RAW & Hardware-Accelerated CAD/3D Engine**: White-balance-domain RCD demosaicing with 3-channel highlight recovery (eliminating zipper artifacts and pink highlight clipping), plus D3D11 hardware-accelerated CAD and `8×/4× MSAA` 3D rendering.
5. **Strictly Read-Only & Offline**: Never alters your original files, requires no account or background indexing, and makes zero silent network requests.

---

## 2. Core Capabilities Across 6 Workflows

### 1. Photos, High-Bit-Depth & Gigapixel Streaming
- **Bit-Exact 1:1 & Linear-Light Scaling**: Exact 1:1 physical pixel fetch at 100%; linear-light Lanczos-3 resampling paired with GPU 4×4 Lanczos-2 mipmaps to prevent moiré and gamma darkening.
- **Zero-OOM Gigapixel Viewing**:
  - Huge JPG / 16-bit PNG files stream in 256-row strips into a `256×256` lossless NVMe tile pyramid backed by OS kernel auto-delete flags (`FILE_FLAG_DELETE_ON_CLOSE` on Windows / `unlink`-on-open on macOS).
  - Multi-gigabyte `.psb` (tested up to 24.6 GB) and LZW/Deflate BigTIFF files use a **world-locked multi-level `256×256` GPU tile grid engine**: compressed giant TIFFs use lock-free zero-`mmap` positional I/O (`seek_read` / `read_at`) to eliminate hundreds of MB of resident RAM bloat, paired with single-pass `weezl` row-band LZW multi-tile slicing, 2D box anti-aliasing, a 1-slot latest-viewport demand scheduler, direction-aware pan prefetch + idle 4-direction 2-ring silent pre-warm (`384` tiles on Windows / `224` tiles on macOS adaptive VRAM LRU), and background mid-res scroll band upgrades for silky, zero-shimmer panning.
- **Instant Switching, All-Format Animations & Smart 360° Panoramas**: Zero-stat async folder loading, Main-First I/O gate, **bidirectional multi-slot GPU VRAM slide cache (up to 5 slots: `N-2`/`N-1`/`N+1`/`N+2` + zero-copy outgoing frame parking for `< 0.5 ms` instant back-and-forth switching)**, 25 ms dual-direction prefetch, crisp pixel-sharp scaling for small animations, 2 GB RAM / HDD / DX9 (FL9) / WARP extreme low-end adaptation with **0.0% pure event-driven idle CPU**; built-in offline pure-Rust **8/10/12-bit `.avif` / `.avifs`** (`rav1d` + `zenavif-parse` with parallel bilinear chroma upsampling) and infinite-loop **GIF / WebP / APNG / AVIFS / FLC / FLI / MNG (incl. JNG) / Amiga ANIM / HEICS / HEIFS** playback; real-time GPU **Insta360 `.insp` 4K dual-fisheye stitching**, automatic **Apple QTVR `.mov` 8K cylindrical panorama stitching**, portrait/landscape/cylindrical orientation adaptation, Autopano `.pano` & krpano `.xml` project preview cards, 46-field dual-column EXIF inspector, and zero-dependency AI metadata parser.

### 2. Multi-Brand Camera RAW & 16-Bit Color Management
- **454+ Camera RAW / DNG Support with Dual Preview Modes**:
  - **RAW Develop OFF**: Instant embedded high-resolution preview extraction for rapid culling.
  - **RAW Develop ON**: GPU Compute (512-row TDR-safe striped) and multi-core CPU **white-balance-domain RCD demosaicing** with 3-channel highlight headroom recovery, Adobe `.dcp` camera profiles, and broad brand EXIF/preview support (`ARW`, `NEF`/`NRW`, `CR2`/`CR3`/`CRW`, `RAF`, `ORF`, `RW2`, `IIQ`, `3FR`/`FFF`, `DNG`, `MRW`, `MOS`, `PPM`).
  - **Nikon HE / HE\***: Built-in pure-Rust 14-bit Nikon HE/HE\* decoding alongside external `LibRaw 0.22+` and embedded preview support.
- **ICC Calibration, Live Refresh & HDR Adaptation**:
  - Automatic OS monitor ICC loading with GPU `65³` 3D LUTs and automatic Windows 11 `MHC2` detection to avoid double-calibration.
  - Periodic background OS ICC/HDR watcher plus one-click manual **Refresh**, along with live Windows `DISPLAYCONFIG_SDR_WHITE_LEVEL` adaptation so UI and SDR assets never appear washed out under Windows HDR.
- **Studio Scopes & Exposure**: `768×320` Catmull-Rom histogram (clean RGB channels decoupled from dedicated Luma view), upgraded `1024×384` DaVinci phosphor waveform (visually consistent across photos & video, driven live at video container FPS), decoupled shadow/highlight clipping alerts, and alpha-safe + `HOOK MAIN` video-integrated ARRI / RED / Sony S-Log / 95% IRE Zebra false color.

### 3. 4K / 8K Video & HDR10 Inspection (Optional `libmpv`)
- Dynamically loads `libmpv` for MP4, MOV, MKV, WebM, HEVC/H.265, AVI, TS/M2TS, FLV, WMV, ProRes, and DNxHR with hardware/software decode switching.
- Reads live DXGI `MaxLuminance` for calibrated HDR10/HLG vs SDR rendering (`rgba16hf` FBO, `bt.2390` dynamic peak tone-mapping, debanding, and display-matched dithering).
- Loads paused on frame 0 with 60 FPS smooth scrubbing, frame stepping, playback speed control (double-click to reset `1.0×`), cursor-anchored zoom & drag pan, 90° rotation/flip, right-click freeze-frame, lossless PNG frame export, and real-time false-color & scope overlays.

### 4. AutoCAD CAD, Design Vectors, Office, Comics & Interactive Markdown
- **Dual-Platform Vector-Accelerated AutoCAD `.dwg` / `.dxf`**: Pure-Rust R12–R2025 parsing (`acadrust`) with D3D11 hardware rendering on Windows and 32×32 spatial-indexed CoreGraphics vector rendering on macOS for fluid panning and deep zooming, plus optional external `dwg2SVG` support.
- **DWG-Grade Dual-Platform Real-Time GPU 2D Vector Rendering (`.svg` / `.svgz` / `.cdr` / `.eps` / `.ps`)**:
  - Built-in pure-Rust **CorelDRAW `.cdr`** vector parser (X4–2025 ZIP + classic v3–X3 RIFF curves/fills/strokes & multi-page) and **PostScript / Adobe Illustrator AGM `.eps`/`.ps`** engine (DOS Binary & ASCII PostScript, AGM gradients & inline images, fast embedded thumbnails & deduplicated parsing—opening complex 6 MB EPS banners in ~107 ms).
  - Compiled once into hardware **Direct2D 1.1 `ID2D1PathGeometry` / gradient brushes / `ID2D1Bitmap`** on Windows and frustum-culled **CoreGraphics `CGPath`** on macOS (including nested clip chains)—delivering **0-blur, 0-latency, 60–240 FPS** pan & zoom from `6%` to `10000%`, with automatic `resvg` fallback for exotic SVG filter/mask effects.
- **Fast `.pdf` / `.ai`, Pure-Rust `.pptx` & Streaming `.cbz` Comics**:
  - `.pdf` / `.ai` features a **4-file document handle LRU cache** on both Windows (`PdfDocument`) and macOS (`CGPDFDocument`) plus **2.4× wide overscan preloading with 14% preemptive edge refill & pan-direction lead**, eliminating sharp/blurry drag seams while supporting continuous scroll and multi-page navigation.
  - Zero-Office pure-Rust multi-page `.pptx` viewer (with `ppt/theme/theme1.xml` theme colors, `normAutofit` scaling & CJK font mapping) and streaming **`.cbz` / `.cbr` comic archive** reader (tail-seek ZIP/ZIP64 Central Directory, pure-Rust Store RAR4/RAR5 + CLI pipe fallback for compressed RAR, natural page sorting, `__MACOSX` filtering, single-page / continuous-scroll modes, and **Komga `ComicInfo.xml` metadata & tag parsing**).
- **Native Interactive Markdown Reader (`.md` / `.markdown`)**:
  - Renders local images (including paths with spaces), inline Base64 `data:image` assets, PNG/JPG/WebP/SVG/GIF via the built-in codec engine, and offline clickable cards for remote URLs.
  - Supports HTML `<details>` / `<summary>` collapsible sections (including `<details open>` and nested blocks) with **clickable disclosure triangles (`▶` / `▼`)**, Expand All / Collapse All buttons, and text zoom (`A- / 100% / A+`).
  - Supports GFM tables, fenced code blocks, blockquotes & GitHub Alerts, task lists, in-document `#anchor` jumping, local relative document navigation, and filmstrip thumbnails.

### 5. Hardware 8× MSAA Multi-Texture 3D Model Viewer
- Native pure-Rust interactive 3D rendering & full-color filmstrip thumbnails for **`.3mf`, `.stl`, `.obj`, `.glb`/`.gltf`, `.fbx`, `.blend`, and `.ply`**:
  - **`.blend` (Blender 2.x–5.0)**: Multi-frame Seekable Zstd (`ruzstd`), Blender 5.0 `Mesh.attribute_storage` with owner-scoped `DATA` lookup, `Image.packedfiles` extraction & node-tree diffuse texture binding.
  - **`.glb` / `.gltf` (glTF 2.0)**: Full PBR + Toon (`emissiveTexture`) pipeline, §3.7.3.1 bind-pose skinned mesh handling, `*_lod` deduplication & multi-material batched texture sampling.
  - **`.fbx` (Binary v7100–7700 / ASCII)**: Hierarchical transforms, `*_lod` filtering, embedded & sibling/`textures/` external diffuse texture loading.
- D3D11 multi-texture batched hardware pipeline on Windows featuring **`8×/4×` hardware MSAA**, `D32_FLOAT` depth buffering, **40° CAD crease-angle normal splitting**, and studio hemisphere lighting.
- Includes unlimited 360° quaternion orbit, pointer-anchored zoom, draggable & collapsible XYZ orientation cube, `18cm×18cm` print heatbed overlay, per-model independent dual-color styling, wireframe toggle, and optional spinning 3D thumbnails.

### 6. Ergonomics & Globalization
- Built-in top-bar **Slideshow playback with fade in/out & editable `0–10s` timer** plus a **Global Fade In / Out** master toggle in Settings (governing canvas/slideshow, all panels, HUD, menus, dialogs & Toasts); category-filtered filmstrip with **Include Subfolders** recursive scanning, **Dropped Only** filter, free height resizing, and smooth wheel scrolling; customizable Inspector modules and collapsible Navigator minimap.
- **Disjoint Zero-Misclick Hover Controls**: Collapsed top-left (Navigator / 3D XYZ Cube) and bottom-left (Status Bar) micro-triangles gently fade in only when hovering their dedicated corner hot-zones; the compact `22px` `?` shortcuts button sits cleanly clear of the bottom-left triangle, and left/right image-switch hover arrows are tightly scoped to the mid-edges with zero overlap.
- Detachable top-level windows for Settings, Image Info, About, Shortcuts, and Open-Source Notices.
- **20 UI languages**, Dark / Light / System themes, WCAG high-contrast mode, **Settings toggles for Top-Bar RAM Monitor & Slideshow controls**, blinking text-input caret on zoom/slideshow fields, **rebound-free one-click memory & working-set trim**, **4-category reversible OS file association + Master toggle + interactive Format Guide modal (66 extensions across 4 categories)**, **zero-cache persistent user settings & menu state** (Windows persists cleanly in `HKCU\Software\JojiuViewer\Prefs`; macOS portable stores inside `.app/Contents/Resources/prefs.ini`—completely wiped on uninstall), and Apache-2.0 Google Material Icons rendered as crisp vector paths.

---

## 3. Format Support Baseline (9 Categories · 243 Extensions)

Magic-byte detection runs ahead of extension lookup (see [io.rs](Jojiu_codec/crates/jojiu_codec/src/io.rs)):

| Category | Count | Key Formats | Decode & Render Pipeline |
| :--- | ---: | :--- | :--- |
| **1. Standard / Modern / HDR Images** | 32 | `jpg`, `png`, `apng`, `webp`, `tif/tiff`, `heic/heif`, `avif`, `gif`, `ico`, `icns`, `bmp`, `tga`, `qoi`, `ppm`, `hdr`, `exr`, `psd` | `zune-jpeg` SIMD + pure-Rust offline `rav1d`/`zenavif-parse` AVIF + streaming `png` + `image` + OS WIC/ImageIO + Zero-Disk ROI / tile pyramid |
| **2. Camera RAW** | 45 (+TIFF-RAW) | `arw`, `nef`, `nrw`, `cr2`, `cr3`, `crw`, `dng`, `raf`, `orf`, `rw2`, `pef`, `srw`, `iiq`, `3fr`, `fff`, `x3f`, `mrw`, `kdc`, `mos` | GPU/CPU WB-domain RCD demosaic + `rawler` + built-in `nikon-he-native` + dynamic `LibRaw` + `.dcp` |
| **3. Video Containers & Streams** | 46 | `mp4`, `mov`, `mkv`, `webm`, `hevc`, `h265`, `h264`, `av1`, `avi`, `wmv`, `flv`, `ts`, `m2ts`, `mxf`, `prores`, `dnxhr` | Dynamic `libmpv` HW/SW decode + HDR10/SDR calibration + 60 FPS timeline (optional external `ffmpeg`/`ffprobe`) |
| **4. Animated / JPEG XL / Live** | 9 (+gif/apng/webp) | `jxl`, `mng`, `avifs`, `heics`, `heifs`, `flc`, `fli`, `anim`, `gifv` | `jxl-oxide 0.12` + pure-Rust `rav1d` AVIFS + `retro_anim_dec` (FLC/FLI/MNG/JNG/ANIM) + `anim_dec` |
| **5. Panoramas** | 8 | `360`, `pano`, `insp`, `insv`, `36p`, `qtvr`, `p2vr`, `krpano` | `pano_project.wgsl` real-time dual-fisheye stitch + QTVR cylinder auto-stitch + orientation-adaptive projection + `.pano`/krpano `.xml` cards |
| **6. 2D Vector Graphics** | 22 | `svg`, `svgz`, `ai`, `cdr`, `emf`, `wmf`, `odg`, `lottie`, `xps`, `afdesign`, `plt`, `hpgl`, `gbr` | Direct2D 1.1 / CoreGraphics real-time GPU 2D vector engine + native CorelDRAW CDR + cached 2.4× overscan PDF/AI |
| **7. Design, Office & Comic Docs** | 31 | `psb`, `pdf`, `pptx`, `cbz`, `cbr`, `md`, `markdown`, `eps`, `ps`, `xcf`, `kra`, `indd`, `sketch`, `fig`, `djvu` | 24.6 GB PSB tiles + native AGM EPS GPU engine + streaming CBZ/CBR (ComicInfo.xml) + PDF + PPTX + Markdown |
| **8. 3D Models & CAD** | 41 | `3mf`, `stl`, `obj`, `glb`, `gltf`, `ply`, `dwg`, `dxf`, `fbx`, `dae`, `3ds`, `step`, `igs`, `blend`, `skp` | D3D11 8×/4× MSAA 3D pipeline + `acadrust` D3D11/CoreGraphics CAD engine (optional external `dwg2SVG`) |
| **9. Astronomy & Science** | 9 | `fits`, `fit`, `fts`, `xisf`, `vic`, `asdf`, `h5`, `hdf`, `nc` | Pure-Rust FITS decoder (`BITPIX 8/16/32/-32/-64` full precision) |
| **Total** | **243** | — | **21 priority-ordered backends + magic-byte detection** |

<details>
<summary>Expand full list of all 243 registered extensions across 9 categories</summary>

1. **Standard / Modern / HDR Images (32)**: `jpg`, `jpeg`, `jfif`, `jpe`, `png`, `apng`, `webp`, `tif`, `tiff`, `bmp`, `dib`, `gif`, `qoi`, `tga`, `pbm`, `pgm`, `ppm`, `pnm`, `jp2`, `pcx`, `sgi`, `ico`, `cur`, `icns`, `hdr`, `rgbe`, `pfm`, `exr`, `psd`, `heic`, `heif`, `avif`
2. **Camera RAW (45 + TIFF-RAW)**: `3fr`, `ari`, `arw`, `arq`, `bay`, `braw`, `cap`, `cri`, `crw`, `cr2`, `cr3`, `dcs`, `dcr`, `drf`, `k25`, `kdc`, `nef`, `nrw`, `erf`, `mef`, `mos`, `mrw`, `mdc`, `orf`, `pef`, `ptx`, `raf`, `rw2`, `raw`, `rwl`, `srw`, `x3f`, `r3d`, `gpr`, `iiq`, `eip`, `fff`, `dng`, `jxs`, `tco`, `pxn`, `rwz`, `srf`, `sr2`, `obm`
3. **Video Containers & Codecs (46)**: `mp4`, `mkv`, `mov`, `webm`, `avi`, `m4v`, `wmv`, `flv`, `f4v`, `ts`, `mts`, `m2ts`, `mpg`, `mpeg`, `mpe`, `vob`, `ogv`, `rm`, `rmvb`, `divx`, `xvid`, `3gp`, `3g2`, `asf`, `mxf`, `bik`, `smk`, `dv`, `y4m`, `mpv`, `mj2`, `mjpg`, `h264`, `h265`, `hevc`, `vvc`, `h266`, `av1`, `vp8`, `vp9`, `avs`, `avs2`, `avs3`, `dnxhd`, `dnxhr`, `prores`
4. **Animated / JPEG XL / Live (9)**: `jxl`, `mng`, `avifs`, `heics`, `heifs`, `flc`, `fli`, `anim`, `gifv`
5. **Panoramas (8)**: `qtvr`, `pano`, `insp`, `insv`, `36p`, `360`, `p2vr`, `krpano`
6. **2D Vector Graphics (22)**: `svg`, `svgz`, `wmf`, `emf`, `odg`, `vml`, `mml`, `tvg`, `lottie`, `cgm`, `gle`, `plt`, `hpgl`, `hvif`, `ai`, `cdr`, `xps`, `xar`, `afdesign`, `qcc`, `gbr`, `ger`
7. **Design, Office & Comic Docs (31)**: `pdf`, `pptx`, `cbz`, `cbr`, `md`, `markdown`, `psb`, `indd`, `idml`, `eps`, `ps`, `xd`, `xcf`, `kra`, `pdn`, `ora`, `sai`, `clip`, `cpt`, `cd5`, `mdp`, `pld`, `ufo`, `upf`, `afphoto`, `sketch`, `fig`, `psp`, `djvu`, `pict`, `pct`
8. **3D Models & CAD (41)**: `3mf`, `amf`, `asy`, `blend`, `dae`, `fbx`, `gltf`, `glb`, `obj`, `ogex`, `ply`, `pov`, `prc`, `stl`, `u3d`, `wrl`, `x3d`, `xgl`, `xvl`, `hsf`, `3df`, `3ds`, `dgn`, `dwf`, `dwg`, `dxf`, `edrw`, `eprt`, `easm`, `igs`, `iges`, `jt`, `step`, `stp`, `3dm`, `3dxml`, `flt`, `ma`, `mb`, `skp`, `xaml`
9. **Astronomy & Science (9)**: `fits`, `fit`, `fts`, `xisf`, `vic`, `asdf`, `h5`, `hdf`, `nc`

</details>

---

## 4. System Architecture & 9 Rust Crates

| Layer | Crate | Path | Responsibility |
| :--- | :--- | :--- | :--- |
| **L1** | `jojiu_ui` | `Jojiu_UI/` | Cross-platform UI state machine, scopes, Markdown reader, modals & 20-language i18n (zero `wgpu`) |
| **L2/L3** | `jojiu_render` | `Jojiu_codec/crates/jojiu_render/` | Native Win32/D3D11/D2D/DW & macOS Metal/CoreText backends + build-time `naga` WGSL→HLSL/MSL transpilation |
| **L4** | `jojiu_core` | `Jojiu_codec/crates/jojiu_core/` | Multi-depth pixel buffers, `moxcms 0.8` 16-bit ICC, `65³` 3D LUT, Lanczos-3, memory budget & LRU |
| **L4** | `jojiu_tile` | `Jojiu_codec/crates/jojiu_tile/` | `256×256` lossless streaming tile pyramid with OS auto-deleting NVMe scratch |
| **L5** | `jojiu_codec` | `Jojiu_codec/crates/jojiu_codec/` | 243-extension 21-backend codec hub (RAW/DCP/AVIF/AVIFS/RetroAnim/QTVR/PSB/BigTIFF/JXL/SVG/CDR/EPS/CBZ/CBR/PDF/PPTX/DWG/3D/Video/FITS/EXIF/AI Meta) |
| **L5** | `jojiu_platform` | `Jojiu_codec/crates/jojiu_platform/` | Windows WIC/WCS/WinRT PDF & macOS ImageIO/ColorSync OS bridges |
| **Aux** | `jojiu_gpu` | `Jojiu_codec/crates/jojiu_gpu/` | Standalone `wgpu` compute validation crate (used by `jojiu_ffi` / `jojiu_bench`, excluded from `jojiu_ui`) |
| **Aux** | `jojiu_ffi` | `Jojiu_codec/crates/jojiu_ffi/` | Cross-language C ABI shared library surface |
| **Aux** | `jojiu_bench` | `Jojiu_codec/crates/jojiu_bench/` | Automated quality, latency & memory benchmark suite |

---

## 5. Optional Runtime Libraries & External CLI Tools

The main binary runs standalone out of the box for images, standard RAWs, PSB, SVG, PDF, PPTX, DWG/DXF, 3D meshes, and Markdown. Place optional shared libraries alongside the executable or in a `libs/` subfolder (or inside `.app/Contents/Frameworks/` on macOS) to enable extra codecs:

| Capability | Windows | macOS | License | Notes |
| :--- | :--- | :--- | :--- | :--- |
| 4K/8K Hardware & HDR Video | `libmpv-2.dll` | `libmpv.2.dylib` | LGPL-2.1-or-later | Drop into `libs/` or next to `.exe`: [mpv-winbuild](https://github.com/shinchiro/mpv-winbuild-cmake/releases) / `brew install mpv` |
| Extended RAW Fallback (X3F, Nikon HE, etc.) | `libraw.dll` / `libraw_r.dll` | `libraw.dylib` | LGPL-2.1 / CDDL-1.0 | **LibRaw 0.22+** recommended: [libraw.org/download](https://www.libraw.org/download) / `brew install libraw` (also supports `JOJIU_LIBRAW_DIR`) |
| Optional DWG → SVG Converter | `dwg2SVG.exe` | `dwg2SVG` | GPL-3.0-or-later | Optional external subprocess; built-in `acadrust` works without it |
| Optional Video Metadata Fallback | `ffprobe.exe` / `ffmpeg.exe` | `ffprobe` / `ffmpeg` | LGPL-2.1-or-later | Invoked only if already installed on host PATH |

> **Out-of-the-Box Packages (Both Installer & Portable ZIP Ready to Run)**:
> - **Windows Installer (`Setup.exe`)**: Download `Jojiu-Viewer-V2.0.0-Windows-x64-Setup.exe` from Releases (defaults to `D:\Jojiu-Viewer` with a Desktop Shortcut option and **bundles `libs/libmpv-2.dll` + `libs/libraw.dll` out of the box**, with clean native uninstall).
> - **Windows Portable ZIP (`.zip`)**: Extract and run—**also bundles `libs/libmpv-2.dll` + `libs/libraw.dll` out of the box** for zero-setup 4K/8K video & RAW support with zero disk cache files (deleting the folder leaves zero trace).
> - **macOS Universal Drag-and-Drop (`DMG` / `ZIP`)**: Download `Jojiu-Viewer-V2.0.0-macOS-Universal.dmg` (or `.zip`) and drag `Jojiu Viewer.app` to `Applications` (**supports both Apple Silicon M1–M6 & Intel Macs on macOS 12.0+**, bundling self-contained `libmpv` & `LibRaw` for both architectures with no Homebrew required; on first launch, right-click → **Open** or run `xattr -cr "/Applications/Jojiu Viewer.app"` in Terminal).
> - **Manual Library Layout for Source Builds**:
> ```text
> D:\Jojiu-Viewer\
> ├── Jojiu-Viewer-V2.0.0.exe
> └── libs/
>     ├── libmpv-2.dll      (4K/8K HDR video)
>     └── libraw.dll        (LibRaw 0.22+ fallback)
> ```

---

## 6. Building from Source (Local & GitHub Actions Parity)

This repository pins `rustc 1.100.1` via [rust-toolchain.toml](rust-toolchain.toml), locks dependencies via `Cargo.lock`, and configures `rust-lld` + `-C link-self-contained=yes` on Windows via [.cargo/config.toml](.cargo/config.toml) so local builds match the independent [.github/workflows/release-windows.yml](.github/workflows/release-windows.yml) and [.github/workflows/release-macos.yml](.github/workflows/release-macos.yml) workflows:

```bash
# Windows x64 (GNU + rust-lld, pure-Rust native binary, excludes wgpu)
cargo build --release --locked --target x86_64-pc-windows-gnu -p jojiu_ui --bin jojiu_ui

# macOS Universal (arm64 + x86_64, minOS 12.0; set JOJIU_BUNDLE_HOMEBREW=1 to bundle Homebrew dylibs)
bash "macOS Apple Silicon（M1–M6）一键打包脚本/package_macos.sh"
```

---

## 7. Complete Keyboard Shortcuts & Interactions

| Shortcut / Gesture | Action |
| :--- | :--- |
| `←` / `→` / `Home` / `End` | Prev / Next / First / Last item (frame-step in Video mode) |
| `Wheel` / `+` / `-` | Cursor-anchored zoom (FOV in Panorama / vertical scroll in Markdown & continuous PDF) |
| `Left Drag` | Pan image or video / Orbit 360° panorama / Unlimited 360° 3D rotation |
| `F` / `Double Click` / `Z` | Toggle Fit Window ↔ remembered zoom percentage |
| `Ctrl/⌘ + 0` / `Ctrl/⌘ + 1` | Fit Window / 1:1 bit-exact physical pixels |
| `0`–`5` (Main or Numpad) | Set 1–5 star rating (`0` clears rating; persisted locally) |
| `R` / `Shift + R` / `H` / `V` | Rotate CW / CCW 90° / Flip Horizontal / Flip Vertical (photos & videos) |
| `I` / `B` / `P` | Toggle Inspector / Filmstrip / 360° Panorama mode |
| `Space` / `M` | Video Play/Pause / Mute (double-click speed pill resets `1.0×`; right-click freezes frame) |
| `PageUp` / `PageDown` | Prev / Next page in PDF / AI / PPTX / CBZ / CBR / multi-page CDR, or page-scroll in Markdown |
| `Del` / `⌫` / `Ctrl/⌘ + Z` | Remove from current filmstrip / Undo remove (strictly read-only on disk) |
| `Ctrl/⌘ + O` / `Ctrl/⌘ + W` | Open file / Close current item |
| `Ctrl + Alt + Q` / `⌘ + ⌥ + Q` | Quit and persist window geometry |
| `Double-click Zoom Pill` | Enter exact custom zoom percentage (`6%` – `10000%`) |

---

## 8. License & Legal Notice

- Released under the **[GNU General Public License v3.0 or later (GPL-3.0-or-later)](LICENSE)**.
- See **[LEGAL.md](LEGAL.md)** for full warranty/liability disclaimers and all **30** third-party open-source attributions.
- See **[CHANGELOG.md](CHANGELOG.md)** for release history.

---

<details>
<summary>☕ 捐赠支持 / Support &amp; Donate（如果这款应用对你有帮助，欢迎扫码支持我，谢谢!）</summary>

如果这款应用对你有帮助，欢迎扫码支持我，谢谢! · If this app helps you, feel free to scan a QR code to support me, thank you!

| 微信 / WeChat | 支付宝 / Alipay |
| :---: | :---: |
| <img src="ico/wx.png" alt="微信赞赏" width="160" /> | <img src="ico/zfb.png" alt="支付宝赞赏" width="160" /> |

</details>
