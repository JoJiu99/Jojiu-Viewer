// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Global 20-Language i18n dictionary for Jojiu Viewer V2.0.0.
#![allow(dead_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppLang {
    ZhCn,
    ZhTw,
    En,
    Ja,
    Ko,
    De,
    Fr,
    Es,
    Ru,
    Pt,
    It,
    Vi,
    #[allow(dead_code)]
    Ar,
    Th,
    Id,
    Tr,
    Pl,
    Nl,
    Uk,
    #[allow(dead_code)]
    Hi,
}

impl AppLang {
    #[allow(dead_code)]
    pub const ALL: [Self; 20] = [
        Self::ZhCn,
        Self::ZhTw,
        Self::En,
        Self::Ja,
        Self::Ko,
        Self::De,
        Self::Fr,
        Self::Es,
        Self::Ru,
        Self::Pt,
        Self::It,
        Self::Vi,
        Self::Ar,
        Self::Th,
        Self::Id,
        Self::Tr,
        Self::Pl,
        Self::Nl,
        Self::Uk,
        Self::Hi,
    ];

    /// All 20 languages supported via `eframe / egui 0.31` multilingual font fallback.
    pub const MENU_LANGS: [Self; 20] = Self::ALL;

    #[allow(dead_code)]
    pub fn code_badge(self) -> &'static str {
        match self {
            Self::ZhCn => "SC",
            Self::ZhTw => "TC",
            Self::En => "EN",
            Self::Ja => "JA",
            Self::Ko => "KO",
            Self::De => "DE",
            Self::Fr => "FR",
            Self::Es => "ES",
            Self::Ru => "RU",
            Self::Pt => "PT",
            Self::It => "IT",
            Self::Vi => "VI",
            Self::Ar => "AR",
            Self::Th => "TH",
            Self::Id => "ID",
            Self::Tr => "TR",
            Self::Pl => "PL",
            Self::Nl => "NL",
            Self::Uk => "UK",
            Self::Hi => "HI",
        }
    }

    pub fn is_zh(self) -> bool {
        matches!(self, Self::ZhCn | Self::ZhTw)
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::ZhCn => "简中",
            Self::ZhTw => "繁中",
            Self::En => "EN",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::De => "DE",
            Self::Fr => "FR",
            Self::Es => "ES",
            Self::Ru => "RU",
            Self::Pt => "PT",
            Self::It => "IT",
            Self::Vi => "VI",
            Self::Ar => "AR",
            Self::Th => "TH",
            Self::Id => "ID",
            Self::Tr => "TR",
            Self::Pl => "PL",
            Self::Nl => "NL",
            Self::Uk => "UK",
            Self::Hi => "HI",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::En => "English",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::De => "Deutsch",
            Self::Fr => "Français",
            Self::Es => "Español",
            Self::Ru => "Русский",
            Self::Pt => "Português",
            Self::It => "Italiano",
            Self::Vi => "Tiếng Việt",
            Self::Ar => "العربية",
            Self::Th => "ไทย",
            Self::Id => "Bahasa Indonesia",
            Self::Tr => "Türkçe",
            Self::Pl => "Polski",
            Self::Nl => "Nederlands",
            Self::Uk => "Українська",
            Self::Hi => "हिन्दी",
        }
    }

    pub fn open_file(self) -> &'static str {
        match self {
            Self::ZhCn => "打开文件",
            Self::ZhTw => "開啟檔案",
            Self::En => "Open",
            Self::Ja => "開く",
            Self::Ko => "열기",
            Self::De => "Öffnen",
            Self::Fr => "Ouvrir",
            Self::Es => "Abrir",
            Self::Ru => "Открыть",
            Self::Pt => "Abrir",
            Self::It => "Apri",
            Self::Vi => "Mở tệp",
            Self::Ar => "فتح",
            Self::Th => "เปิด",
            Self::Id => "Buka",
            Self::Tr => "Aç",
            Self::Pl => "Otwórz",
            Self::Nl => "Openen",
            Self::Uk => "Відкрити",
            Self::Hi => "खोलें",
        }
    }

    pub fn fit(self) -> &'static str {
        match self {
            Self::ZhCn => "适合",
            Self::ZhTw => "符合",
            Self::En => "Fit",
            Self::Ja => "全体",
            Self::Ko => "맞춤",
            Self::De => "Anpassen",
            Self::Fr => "Ajuster",
            Self::Es => "Ajustar",
            Self::Ru => "Вписать",
            Self::Pt => "Ajustar",
            Self::It => "Adatta",
            Self::Vi => "Vừa khít",
            Self::Ar => "ملاءمة",
            Self::Th => "พอดี",
            Self::Id => "Pas",
            Self::Tr => "Sığdır",
            Self::Pl => "Dopasuj",
            Self::Nl => "Passend",
            Self::Uk => "Вписати",
            Self::Hi => "फिट",
        }
    }

    pub fn raw_restore(self, on: bool) -> &'static str {
        match (self, on) {
            (Self::ZhCn, true) => "原始数据",
            (Self::ZhCn, false) => "RGB渲染",
            (Self::ZhTw, true) => "原始數據",
            (Self::ZhTw, false) => "RGB渲染",
            (Self::Ja, true) => "生データ",
            (Self::Ja, false) => "RGB現像",
            (Self::Ko, true) => "원본 데이터",
            (Self::Ko, false) => "RGB 렌더",
            (Self::De, true) => "Rohdaten",
            (Self::De, false) => "RGB-Render",
            (Self::Fr, true) => "Données RAW",
            (Self::Fr, false) => "Rendu RGB",
            (Self::Ru | Self::Uk, true) => "Исходные",
            (Self::Ru | Self::Uk, false) => "RGB Рендер",
            (_, true) => "Raw Data",
            (_, false) => "RGB Render",
        }
    }

    pub fn cache_stat(self, used_mb: f32, max_mb: f32, dec_cnt: u64) -> String {
        match self {
            Self::ZhCn => format!("缓存 {:.0}/{:.0}M · 解码 {}", used_mb, max_mb, dec_cnt),
            Self::ZhTw => format!("快取 {:.0}/{:.0}M · 解碼 {}", used_mb, max_mb, dec_cnt),
            Self::Ja => format!("キャッシュ {:.0}/{:.0}M · {}", used_mb, max_mb, dec_cnt),
            Self::Ko => format!("캐시 {:.0}/{:.0}M · 디코드 {}", used_mb, max_mb, dec_cnt),
            Self::Ru | Self::Uk => format!("Кэш {:.0}/{:.0}M · {}", used_mb, max_mb, dec_cnt),
            Self::Vi => format!("Đệm {:.0}/{:.0}M · {}", used_mb, max_mb, dec_cnt),
            Self::Tr => format!("Önbellek {:.0}/{:.0}M · {}", used_mb, max_mb, dec_cnt),
            Self::Pl => format!("Pamięć {:.0}/{:.0}M · {}", used_mb, max_mb, dec_cnt),
            _ => format!("Cache {:.0}/{:.0}M · Dec {}", used_mb, max_mb, dec_cnt),
        }
    }

    pub fn false_color(self) -> &'static str {
        match self {
            Self::ZhCn => "伪色曝光检测",
            Self::ZhTw => "偽色曝光檢測",
            Self::En => "False Color Exposure",
            Self::Ja => "フォルスカラー露出",
            Self::Ko => "가색상 노출 모니터",
            Self::De => "Falschfarben-Belichtung",
            Self::Fr => "Exposition fausses couleurs",
            Self::Es => "Exposición color falso",
            Self::Ru => "Ложные цвета (IRE)",
            Self::Pt => "Exposição cor falsa",
            Self::It => "Esposizione falsi colori",
            Self::Vi => "Phơi sáng màu giả",
            Self::Ar => "الألوان الزائفة (IRE)",
            Self::Th => "สีเทียม (IRE)",
            Self::Id => "Warna Palsu (IRE)",
            Self::Tr => "Sahte Renk (IRE)",
            Self::Pl => "Fałszywe kolory (IRE)",
            Self::Nl => "Valse kleuren (IRE)",
            Self::Uk => "Хибні кольори (IRE)",
            Self::Hi => "फॉल्स कलर (IRE)",
        }
    }

    pub fn color_mgmt(self) -> &'static str {
        match self {
            Self::ZhCn | Self::ZhTw => "色彩管理",
            Self::En => "Color Management",
            Self::Ja => "カラー管理",
            Self::Ko => "색상 관리",
            Self::De => "Farbmanagement",
            Self::Fr => "Gestion des couleurs",
            Self::Es => "Gestión de color",
            Self::Ru => "Управление цветом",
            Self::Pt => "Gestão de cores",
            Self::It => "Gestione colore",
            Self::Vi => "Quản lý màu sắc",
            Self::Ar => "إدارة الألوان",
            Self::Th => "การจัดการสี",
            Self::Id => "Manajemen Warna",
            Self::Tr => "Renk Yönetimi",
            Self::Pl => "Zarządzanie kolorem",
            Self::Nl => "Kleurbeheer",
            Self::Uk => "Керування кольором",
            Self::Hi => "रंग प्रबंधन",
        }
    }

    #[allow(dead_code)]
    pub fn calibrated(self) -> &'static str {
        match self {
            Self::ZhCn => "• 已校准",
            Self::ZhTw => "• 已校準",
            Self::En => "• Calibrated",
            Self::Ja => "• 校正済",
            Self::Ko => "• 보정됨",
            Self::De => "• Kalibriert",
            Self::Fr => "• Calibré",
            Self::Es | Self::Pt => "• Calibrado",
            Self::Ru | Self::Uk => "• Калибровано",
            Self::It => "• Calibrato",
            Self::Vi => "• Đã hiệu chỉnh",
            Self::Ar => "• معاير",
            Self::Th => "• ปรับเทียบแล้ว",
            Self::Id => "• Terkalibrasi",
            Self::Tr => "• Kalibreli",
            Self::Pl => "• Skalibrowano",
            Self::Nl => "• Gekalibreerd",
            Self::Hi => "• कैलिब्रेटेड",
        }
    }

    pub fn source_space(self) -> &'static str {
        match self {
            Self::ZhCn => "源色彩空间",
            Self::ZhTw => "來源色彩空間",
            Self::En => "Source Space",
            Self::Ja => "ソース色空間",
            Self::Ko => "원본 색 공간",
            Self::De => "Quellfarbraum",
            Self::Fr => "Espace source",
            Self::Es => "Espacio origen",
            Self::Ru | Self::Uk => "Исх. профиль",
            Self::Pt => "Espaço origem",
            Self::It => "Spazio sorgente",
            Self::Vi => "Không gian nguồn",
            Self::Ar => "مساحة المصدر",
            Self::Th => "พื้นที่สีต้นทาง",
            Self::Id => "Ruang Sumber",
            Self::Tr => "Kaynak Alanı",
            Self::Pl => "Przestrzeń źródł.",
            Self::Nl => "Bronruimte",
            Self::Hi => "स्रोत रंग स्थान",
        }
    }

    pub fn display_icc(self) -> &'static str {
        match self {
            Self::ZhCn => "屏幕 ICC",
            Self::ZhTw => "螢幕 ICC",
            Self::En => "Display ICC",
            Self::Ja => "モニター ICC",
            Self::Ko => "모니터 ICC",
            Self::De => "Monitor-ICC",
            Self::Fr => "ICC écran",
            Self::Es => "ICC pantalla",
            Self::Ru | Self::Uk => "ICC экрана",
            Self::Pt => "ICC tela",
            Self::It => "ICC schermo",
            Self::Vi => "ICC màn hình",
            Self::Ar => "ملف ICC للشاشة",
            Self::Th => "ICC หน้าจอ",
            Self::Id => "ICC Layar",
            Self::Tr => "Ekran ICC",
            Self::Pl => "ICC ekranu",
            Self::Nl => "Scherm ICC",
            Self::Hi => "डिस्प्ले ICC",
        }
    }

    pub fn cmm_engine(self) -> &'static str {
        match self {
            Self::ZhCn | Self::ZhTw => "CMM 引擎",
            Self::Ja => "CMM エンジン",
            Self::Ko => "CMM 엔진",
            Self::De => "CMM-Engine",
            Self::Fr | Self::Pt => "Motor CMM",
            Self::Es => "Motor CMM",
            Self::Ru | Self::Uk => "Движок CMM",
            Self::It => "Motore CMM",
            Self::Vi => "Bộ máy CMM",
            Self::Tr => "CMM Motoru",
            Self::Pl => "Silnik CMM",
            _ => "CMM Engine",
        }
    }

    pub fn media_info_video(self) -> &'static str {
        match self {
            Self::ZhCn => "媒体信息（视频参数）",
            Self::ZhTw => "媒體資訊（影片參數）",
            Self::En => "Media Info (Video)",
            Self::Ja => "メディア情報（動画）",
            Self::Ko => "미디어 정보 (비디오)",
            Self::De => "Medieninfo (Video)",
            Self::Fr => "Infos média (Vidéo)",
            Self::Es => "Info multimedia (Vídeo)",
            Self::Ru => "Медиаданные (Видео)",
            Self::Pt => "Info de mídia (Vídeo)",
            Self::It => "Info media (Video)",
            Self::Vi => "Thông tin video",
            Self::Ar => "معلومات الفيديو",
            Self::Th => "ข้อมูลวิดีโอ",
            Self::Id => "Info Media (Video)",
            Self::Tr => "Medya Bilgisi (Video)",
            Self::Pl => "Info o wideo",
            Self::Nl => "Media-info (Video)",
            Self::Uk => "Медіадані (Відео)",
            Self::Hi => "वीडियो जानकारी",
        }
    }

    pub fn shooting_info(self) -> &'static str {
        match self {
            Self::ZhCn => "拍摄参数（EXIF）",
            Self::ZhTw => "拍攝參數（EXIF）",
            Self::En => "Shooting Info (EXIF)",
            Self::Ja => "撮影情報（EXIF）",
            Self::Ko => "촬영 정보 (EXIF)",
            Self::De => "Aufnahmedaten (EXIF)",
            Self::Fr => "Données de prise (EXIF)",
            Self::Es => "Datos de disparo (EXIF)",
            Self::Ru => "Параметры съёмки (EXIF)",
            Self::Pt => "Dados da foto (EXIF)",
            Self::It => "Dati di scatto (EXIF)",
            Self::Vi => "Thông số chụp (EXIF)",
            Self::Ar => "بيانات التصوير (EXIF)",
            Self::Th => "ข้อมูลการถ่ายภาพ (EXIF)",
            Self::Id => "Info Pemotretan (EXIF)",
            Self::Tr => "Çekim Bilgisi (EXIF)",
            Self::Pl => "Dane zdjęcia (EXIF)",
            Self::Nl => "Opname-info (EXIF)",
            Self::Uk => "Дані зйомки (EXIF)",
            Self::Hi => "शूटिंग जानकारी (EXIF)",
        }
    }

    pub fn hw_decode(self, hw: bool) -> &'static str {
        match (self, hw) {
            (Self::ZhCn, true) => "硬解",
            (Self::ZhCn, false) => "软解",
            (Self::ZhTw, true) => "硬解",
            (Self::ZhTw, false) => "軟解",
            (Self::Ko, true) => "하드웨어",
            (Self::Ko, false) => "소프트웨어",
            (Self::Ru | Self::Uk, true) => "Аппар.",
            (Self::Ru | Self::Uk, false) => "Прогр.",
            (_, true) => "HW",
            (_, false) => "SW",
        }
    }

    pub fn export_frame(self) -> &'static str {
        match self {
            Self::ZhCn => "导出当前帧",
            Self::ZhTw => "匯出目前影格",
            Self::En => "Export Frame",
            Self::Ja => "フレーム保存",
            Self::Ko => "프레임 내보내기",
            Self::De => "Frame export.",
            Self::Fr => "Exporter image",
            Self::Es => "Exportar fotog.",
            Self::Ru => "Экспорт кадра",
            Self::Pt => "Exportar quadro",
            Self::It => "Esporta frame",
            Self::Vi => "Xuất khung hình",
            Self::Ar => "تصدير الإطار",
            Self::Th => "ส่งออกเฟรม",
            Self::Id => "Ekspor Frame",
            Self::Tr => "Kareyi Dışa Aktar",
            Self::Pl => "Eksportuj klatkę",
            Self::Nl => "Frame exporteren",
            Self::Uk => "Експорт кадру",
            Self::Hi => "फ़्रेम निर्यात",
        }
    }

    pub fn rating(self) -> &'static str {
        match self {
            Self::ZhCn => "评分",
            Self::ZhTw => "評分",
            Self::En => "Rate",
            Self::Ja => "評価",
            Self::Ko => "평점",
            Self::De | Self::Fr | Self::Pt => "Note",
            Self::Es => "Nota",
            Self::Ru | Self::Uk => "Оценка",
            Self::It => "Voto",
            Self::Vi => "Đánh giá",
            Self::Ar => "التقييم",
            Self::Th => "คะแนน",
            Self::Id => "Nilai",
            Self::Tr => "Puan",
            Self::Pl => "Ocena",
            Self::Nl => "Score",
            Self::Hi => "रेटिंग",
        }
    }

    pub fn filter_all(self) -> &'static str {
        match self {
            Self::ZhCn | Self::ZhTw => "全部",
            Self::En => "All",
            Self::Ja => "すべて",
            Self::Ko => "전체",
            Self::De => "Alle",
            Self::Fr => "Tout",
            Self::Es => "Todo",
            Self::Ru => "Все",
            Self::Pt => "Tudo",
            Self::It => "Tutti",
            Self::Vi => "Tất cả",
            Self::Ar => "الكل",
            Self::Th => "ทั้งหมด",
            Self::Id => "Semua",
            Self::Tr => "Tümü",
            Self::Pl => "Wszystkie",
            Self::Nl => "Alles",
            Self::Uk => "Усі",
            Self::Hi => "सभी",
        }
    }

    pub fn filter_photos(self) -> &'static str {
        match self {
            Self::ZhCn => "图片",
            Self::ZhTw => "圖片",
            Self::En => "Image",
            Self::Ja => "画像",
            Self::Ko => "이미지",
            Self::De => "Bilder",
            Self::Fr => "Images",
            Self::Es => "Imágenes",
            Self::Ru | Self::Uk => "Фото",
            Self::Pt => "Imagens",
            Self::It => "Immagini",
            Self::Vi => "Ảnh",
            Self::Ar => "صور",
            Self::Th => "รูปภาพ",
            Self::Id => "Gambar",
            Self::Tr => "Resim",
            Self::Pl => "Obrazy",
            Self::Nl => "Beelden",
            Self::Hi => "चित्र",
        }
    }

    pub fn filter_videos(self) -> &'static str {
        match self {
            Self::ZhCn => "视频",
            Self::ZhTw => "影片",
            Self::En | Self::It | Self::Vi | Self::Id | Self::Tr => "Video",
            Self::Ja => "動画",
            Self::Ko => "비디오",
            Self::De => "Videos",
            Self::Fr | Self::Es | Self::Pt => "Vídeos",
            Self::Ru => "Видео",
            Self::Ar => "فيديو",
            Self::Th => "วิดีโอ",
            Self::Pl => "Wideo",
            Self::Nl => "Video's",
            Self::Uk => "Відео",
            Self::Hi => "वीडियो",
        }
    }

    pub fn dropped_only(self) -> &'static str {
        match self {
            Self::ZhCn => "仅看本次导入",
            Self::ZhTw => "僅看本次匯入",
            Self::En => "Imported Only",
            Self::Ja => "今回読込のみ",
            Self::Ko => "가져온 항목만",
            Self::De => "Nur importiert",
            Self::Fr => "Importés",
            Self::Es => "Solo importados",
            Self::Ru => "Только импорт",
            Self::Pt => "Só importados",
            Self::It => "Solo importati",
            Self::Vi => "Chỉ tệp đã mở",
            Self::Ar => "المستوردة فقط",
            Self::Th => "เฉพาะที่นำเข้า",
            Self::Id => "Hanya diimpor",
            Self::Tr => "Yalnızca açılan",
            Self::Pl => "Tylko otwarte",
            Self::Nl => "Alleen geopend",
            Self::Uk => "Лише імпорт",
            Self::Hi => "केवल खोले गए",
        }
    }

    pub fn filter_other(self) -> &'static str {
        match self {
            Self::ZhCn => "文档/3D",
            Self::ZhTw => "文件/3D",
            Self::En => "Docs/3D",
            Self::Ja => "文書/3D",
            Self::Ko => "문서/3D",
            Self::De => "Dok./3D",
            Self::Fr => "Docs/3D",
            Self::Es => "Docs/3D",
            Self::Ru | Self::Uk => "Док./3D",
            _ => "Docs/3D",
        }
    }

    pub fn uncalibrated(self) -> &'static str {
        match self {
            Self::ZhCn => "○ 标准 sRGB",
            Self::ZhTw => "○ 標準 sRGB",
            Self::En => "○ Standard sRGB",
            Self::Ja => "○ 標準 sRGB",
            Self::Ko => "○ 표준 sRGB",
            Self::De => "○ Standard sRGB",
            Self::Fr => "○ sRGB standard",
            _ => "○ Standard sRGB",
        }
    }

    pub fn calibrated_badge(self) -> &'static str {
        match self {
            Self::ZhCn => "• 已校准",
            Self::ZhTw => "• 已校準",
            Self::En => "• Calibrated",
            Self::Ja => "• 校正済",
            Self::Ko => "• 보정됨",
            Self::De => "• Kalibriert",
            Self::Fr => "• Calibré",
            _ => "• Calibrated",
        }
    }

    pub fn appearance_label(self) -> &'static str {
        match self {
            Self::ZhCn => "界面外观",
            Self::ZhTw => "介面外觀",
            Self::Ja => "外観モード",
            Self::Ko => "화면 테마",
            Self::De => "Erscheinungsbild",
            Self::Fr => "Apparence",
            _ => "Appearance",
        }
    }

    pub fn appearance_system(self) -> &'static str {
        match self {
            Self::ZhCn => "跟随系统",
            Self::ZhTw => "跟隨系統",
            Self::Ja => "システムに従う",
            Self::Ko => "시스템 설정",
            Self::De => "System",
            Self::Fr => "Système",
            _ => "System",
        }
    }

    pub fn appearance_dark(self) -> &'static str {
        match self {
            Self::ZhCn => "深色工作室",
            Self::ZhTw => "深色工作室",
            Self::Ja => "ダーク",
            Self::Ko => "다크",
            Self::De => "Dunkel",
            Self::Fr => "Sombre",
            _ => "Dark",
        }
    }

    pub fn appearance_light(self) -> &'static str {
        match self {
            Self::ZhCn => "浅色",
            Self::ZhTw => "淺色",
            Self::Ja => "ライト",
            Self::Ko => "라이트",
            Self::De => "Hell",
            Self::Fr => "Clair",
            _ => "Light",
        }
    }

    pub fn high_contrast(self) -> &'static str {
        match self {
            Self::ZhCn => "增强对比度",
            Self::ZhTw => "增強對比度",
            Self::Ja => "コントラストを上げる",
            Self::Ko => "고대비",
            Self::De => "Hoher Kontrast",
            Self::Fr => "Contraste élevé",
            _ => "High Contrast",
        }
    }

    pub fn canvas_bg_title(self) -> &'static str {
        match self {
            Self::ZhCn => "画布背景",
            Self::ZhTw => "畫布背景",
            Self::Ja => "キャンバス背景",
            Self::Ko => "캔버스 배경",
            Self::De => "Leinwandhintergrund",
            Self::Fr => "Arrière-plan",
            _ => "Canvas Background",
        }
    }

    pub fn ui_scale_label(self) -> &'static str {
        match self {
            Self::ZhCn => "界面缩放",
            Self::ZhTw => "介面縮放",
            Self::Ja => "UI スケール",
            Self::Ko => "UI 배율",
            _ => "UI Scale",
        }
    }

    pub fn single_key_mode(self) -> &'static str {
        match self {
            Self::ZhCn => "单键专业快捷键",
            Self::ZhTw => "單鍵專業快捷鍵",
            Self::Ja => "単一キーショートカット",
            Self::Ko => "단일 키 단축키",
            _ => "Single-Key Shortcuts",
        }
    }

    pub fn loading_text(self) -> &'static str {
        match self {
            Self::ZhCn => "正在解码...",
            Self::ZhTw => "正在解碼...",
            Self::Ja => "デコード中...",
            Self::Ko => "디코딩 중...",
            _ => "Decoding...",
        }
    }

    pub fn cancel(self) -> &'static str {
        match self {
            Self::ZhCn | Self::ZhTw => "取消",
            Self::Ja => "キャンセル",
            Self::Ko => "취소",
            Self::De => "Abbrechen",
            Self::Fr => "Annuler",
            _ => "Cancel",
        }
    }

    pub fn retry(self) -> &'static str {
        match self {
            Self::ZhCn => "重试",
            Self::ZhTw => "重試",
            Self::Ja => "再試行",
            Self::Ko => "다시 시도",
            _ => "Retry",
        }
    }

    pub fn choose_another(self) -> &'static str {
        match self {
            Self::ZhCn => "选择其他文件",
            Self::ZhTw => "選擇其他檔案",
            Self::Ja => "別のファイルを選択",
            Self::Ko => "다른 파일 선택",
            _ => "Choose Another File",
        }
    }

    #[inline]
    pub const fn idx(self) -> usize {
        match self {
            Self::ZhCn => 0,
            Self::ZhTw => 1,
            Self::En => 2,
            Self::Ja => 3,
            Self::Ko => 4,
            Self::De => 5,
            Self::Fr => 6,
            Self::Es => 7,
            Self::Ru => 8,
            Self::Pt => 9,
            Self::It => 10,
            Self::Vi => 11,
            Self::Ar => 12,
            Self::Th => 13,
            Self::Id => 14,
            Self::Tr => 15,
            Self::Pl => 16,
            Self::Nl => 17,
            Self::Uk => 18,
            Self::Hi => 19,
        }
    }

    #[inline]
    pub const fn pick(self, table: [&'static str; 20]) -> &'static str {
        table[self.idx()]
    }

    /// Native Windows DirectWrite UI font family & BCP-47 locale for crisp script-authentic rendering
    /// across all 20 languages (zero `.ttf` font files in RAM!).
    pub const fn win_font_and_locale(self) -> (&'static str, &'static str) {
        match self {
            Self::ZhCn => ("Microsoft YaHei UI", "zh-CN"),
            Self::ZhTw => ("Microsoft JhengHei UI", "zh-TW"),
            Self::En => ("Segoe UI", "en-US"),
            Self::Ja => ("Yu Gothic UI", "ja-JP"),
            Self::Ko => ("Malgun Gothic", "ko-KR"),
            Self::De => ("Segoe UI", "de-DE"),
            Self::Fr => ("Segoe UI", "fr-FR"),
            Self::Es => ("Segoe UI", "es-ES"),
            Self::Ru => ("Segoe UI", "ru-RU"),
            Self::Pt => ("Segoe UI", "pt-BR"),
            Self::It => ("Segoe UI", "it-IT"),
            Self::Vi => ("Segoe UI", "vi-VN"),
            Self::Ar => ("Segoe UI", "ar-SA"),
            Self::Th => ("Leelawadee UI", "th-TH"),
            Self::Id => ("Segoe UI", "id-ID"),
            Self::Tr => ("Segoe UI", "tr-TR"),
            Self::Pl => ("Segoe UI", "pl-PL"),
            Self::Nl => ("Segoe UI", "nl-NL"),
            Self::Uk => ("Segoe UI", "uk-UA"),
            Self::Hi => ("Nirmala UI", "hi-IN"),
        }
    }

    pub fn app_title(self) -> &'static str {
        self.pick([
            "玖九查看器", "玖九檢視器", "Jojiu Viewer", "Jojiu ビューアー",
            "Jojiu 뷰어", "Jojiu Viewer", "Visionneuse Jojiu", "Visor Jojiu",
            "Просмотрщик Jojiu", "Visualizador Jojiu", "Visualizzatore Jojiu", "Trình xem Jojiu",
            "عارض Jojiu", "โปรแกรมดู Jojiu", "Penampil Jojiu", "Jojiu Görüntüleyici",
            "Przeglądarka Jojiu", "Jojiu Viewer", "Переглядач Jojiu", "Jojiu व्यूअर",
        ])
    }

    /// Translate dynamic EXIF / codec / color-space metadata tokens produced by `jojiu_codec`
    /// into the active UI language so non-Chinese languages never display stray Chinese words.
    pub fn localize_meta(self, s: &str) -> String {
        if self == Self::ZhCn || s.is_empty() || s == "-" {
            return s.to_string();
        }
        let mut out = s.to_string();
        let reps: &[(&str, &str)] = &[
            ("RAW 原始数据 (100% 传感器)", self.t("meta_raw_sensor")),
            ("RAW 原始数据 (GPU RCD · 预取)", self.t("meta_raw_gpu")),
            ("RAW 原始数据 (GPU RCD 16F)", self.t("meta_raw_gpu")),
            ("RAW 原始数据 (GPU RCD)", self.t("meta_raw_gpu")),
            ("RAW 原始数据", self.t("meta_raw_short")),
            ("高速连切预览 (停手自动无损精修)", self.t("meta_rapid_preview")),
            ("高速连切预览", self.t("meta_rapid_preview")),
            ("sRGB IEC61966-2.1 (默认)", self.t("meta_srgb_default")),
            ("未闪光（强制关闭）", self.t("meta_flash_off_compulsory")),
            ("未闪光", self.t("meta_flash_off")),
            ("强制闪光", self.t("meta_flash_on")),
            ("闪光", self.t("meta_flash_fired")),
            ("中央重点测光", self.t("meta_meter_center")),
            ("评价测光", self.t("meta_meter_pattern")),
            ("点测光", self.t("meta_meter_spot")),
            ("局部测光", self.t("meta_meter_partial")),
            ("光圈优先", self.t("meta_prog_ap")),
            ("快门优先", self.t("meta_prog_tv")),
            ("程序自动", self.t("meta_prog_auto")),
            ("手动曝光", self.t("meta_manual")),
            ("手动", self.t("meta_manual")),
            ("自动白平衡", self.t("meta_auto")),
            ("自动", self.t("meta_auto")),
            ("正常 (0°)", self.t("meta_orient_normal")),
            ("顺时针 90°", self.t("meta_orient_cw90")),
            ("逆时针 90°", self.t("meta_orient_ccw90")),
            ("旋转 180°", self.t("meta_orient_180")),
            ("水平翻转", self.t("meta_flip_h")),
            ("垂直翻转", self.t("meta_flip_v")),
            ("标准", self.t("meta_standard")),
            ("风景", self.t("meta_landscape")),
            ("人像", self.t("meta_portrait")),
            ("夜景", self.t("meta_night")),
            ("原图约", self.t("meta_raw_approx")),
            (" 秒", self.t("meta_sec_suffix")),
            ("(默认)", self.t("meta_default_paren")),
        ];
        for (zh_tok, loc) in reps {
            if out.contains(zh_tok) {
                out = out.replace(zh_tok, loc);
            }
        }
        out
    }

    pub fn undo(self) -> &'static str {
        self.pick([
            "撤销", "復原", "Undo", "元に戻す", "실행 취소",
            "Widerrufen", "Annuler", "Deshacer", "Отменить", "Desfazer",
            "Annulla", "Hoàn tác", "تراجع", "เลิกทำ", "Urungkan",
            "Geri Al", "Cofnij", "Ongedaan", "Скасувати", "पूर्ववत",
        ])
    }

    pub fn clear_cache(self) -> &'static str {
        match self {
            Self::ZhCn => "清理缓存",
            Self::ZhTw => "清理快取",
            Self::Ja => "キャッシュ削除",
            Self::Ko => "캐시 지우기",
            _ => "Clear Cache",
        }
    }

    pub fn custom_zoom(self) -> &'static str {
        match self {
            Self::ZhCn => "自定义 (%)",
            Self::ZhTw => "自訂 (%)",
            Self::Ja => "カスタム (%)",
            Self::Ko => "사용자 지정 (%)",
            _ => "Custom (%)",
        }
    }

    pub fn menu_more(self) -> &'static str {
        match self {
            Self::ZhCn | Self::ZhTw => "菜单",
            Self::Ja => "メニュー",
            Self::Ko => "메뉴",
            Self::De => "Menü",
            Self::Fr => "Menu",
            _ => "Menu",
        }
    }

    pub fn close_file(self) -> &'static str {
        match self {
            Self::ZhCn => "关闭当前文件",
            Self::ZhTw => "關閉目前檔案",
            Self::Ja => "ファイルを閉じる",
            Self::Ko => "파일 닫기",
            _ => "Close File",
        }
    }

    pub fn quit_app(self) -> &'static str {
        match self {
            Self::ZhCn => "退出",
            Self::ZhTw => "結束",
            Self::Ja => "終了",
            Self::Ko => "종료",
            _ => "Quit",
        }
    }

    pub fn toggle_filmstrip(self) -> &'static str {
        match self {
            Self::ZhCn => "缩略图栏",
            Self::ZhTw => "縮圖欄",
            Self::Ja => "フィルムストリップ",
            Self::Ko => "필름스트립",
            _ => "Filmstrip",
        }
    }

    pub fn toggle_inspector(self) -> &'static str {
        match self {
            Self::ZhCn => "右侧检查器",
            Self::ZhTw => "右側檢查器",
            Self::Ja => "インスペクタ",
            Self::Ko => "인스펙터",
            _ => "Inspector",
        }
    }

    pub fn shortcuts_guide(self) -> &'static str {
        self.pick([
            "快捷键指南", "快捷鍵指南", "Keyboard Shortcuts", "ショートカット", "단축키 안내",
            "Tastenkürzel", "Raccourcis clavier", "Atajos de teclado", "Горячие клавиши", "Atalhos de teclado",
            "Scorciatoie", "Phím tắt", "اختصارات لوحة المفاتيح", "แป้นลัด", "Pintasan Keyboard",
            "Klavye Kısayolları", "Skróty klawiszowe", "Sneltoetsen", "Гарячі клавіші", "कीबोर्ड शॉर्टकट",
        ])
    }

    pub fn about_app(self) -> &'static str {
        self.pick([
            "关于", "關於", "About", "このアプリについて", "정보",
            "Über", "À propos", "Acerca de", "О программе", "Sobre",
            "Informazioni", "Giới thiệu", "حول", "เกี่ยวกับ", "Tentang",
            "Hakkında", "O programie", "Over", "Про програму", "के बारे में",
        ])
    }

    pub fn oss_notices(self) -> &'static str {
        match self {
            Self::ZhCn => "开源软件声明",
            Self::ZhTw => "開源軟體聲明",
            Self::Ja => "オープンソースライセンス",
            Self::Ko => "오픈소스 라이선스",
            Self::De => "Open-Source-Hinweise",
            Self::Fr => "Licences open source",
            Self::Es => "Avisos de código abierto",
            Self::Ru => "Лицензии открытого ПО",
            Self::Pt => "Avisos de código aberto",
            Self::It => "Avvisi open source",
            Self::Vi => "Thông báo mã nguồn mở",
            Self::Ar => "إشعارات المصدر المفتوح",
            Self::Th => "ประกาศโอเพนซอร์ส",
            Self::Id => "Pemberitahuan Sumber Terbuka",
            Self::Tr => "Açık Kaynak Bildirimleri",
            Self::Pl => "Informacje open source",
            Self::Nl => "Open-source meldingen",
            Self::Uk => "Ліцензії відкритого ПЗ",
            Self::Hi => "ओपन-सोर्स सूचनाएं",
            Self::En => "Open-Source Notices",
        }
    }

    /// Unified full 20-language UI translator so EVERY one of the 20 languages updates the entire UI!
    pub fn t(self, key: &'static str) -> &'static str {
        match key {
            "settings_title" => match self {
                Self::ZhCn => "设置与偏好",
                Self::ZhTw => "設定與偏好",
                Self::En => "Settings & Preferences",
                Self::Ja => "設定と環境設定",
                Self::Ko => "설정 및 환경설정",
                Self::De => "Einstellungen",
                Self::Fr => "Paramètres",
                Self::Es => "Ajustes y preferencias",
                Self::Ru => "Настройки",
                Self::Pt => "Configurações",
                Self::It => "Impostazioni",
                Self::Vi => "Cài đặt & Tùy chọn",
                Self::Ar => "الإعدادات والتفضيلات",
                Self::Th => "การตั้งค่า",
                Self::Id => "Pengaturan",
                Self::Tr => "Ayarlar ve Tercihler",
                Self::Pl => "Ustawienia",
                Self::Nl => "Instellingen",
                Self::Uk => "Налаштування",
                Self::Hi => "सेटिंग्स और प्राथमिकताएं",
            },
            "canvas_bg" => match self {
                Self::ZhCn => "画布背景色",
                Self::ZhTw => "畫布背景色",
                Self::En => "Canvas Background",
                Self::Ja => "キャンバス背景",
                Self::Ko => "캔버스 배경",
                Self::De => "Leinwand-Hintergrund",
                Self::Fr => "Fond du canevas",
                Self::Es => "Fondo del lienzo",
                Self::Ru => "Фон холста",
                Self::Pt => "Fundo da tela",
                Self::It => "Sfondo tela",
                Self::Vi => "Nền khung ảnh",
                Self::Ar => "خلفية اللوحة",
                Self::Th => "พื้นหลังผืนผ้าใบ",
                Self::Id => "Latar Kanvas",
                Self::Tr => "Tuval Arka Planı",
                Self::Pl => "Tło płótna",
                Self::Nl => "Canvasachtergrond",
                Self::Uk => "Фон полотна",
                Self::Hi => "कैनवास पृष्ठभूमि",
            },
            "ui_appearance" => match self {
                Self::ZhCn => "界面外观与主题",
                Self::ZhTw => "介面外觀與主題",
                Self::En => "UI Appearance",
                Self::Ja => "外観とテーマ",
                Self::Ko => "화면 테마",
                Self::De => "Erscheinungsbild",
                Self::Fr => "Apparence",
                Self::Es => "Apariencia",
                Self::Ru => "Оформление",
                Self::Pt => "Aparência",
                Self::It => "Aspetto",
                Self::Vi => "Giao diện",
                Self::Ar => "مظهر الواجهة",
                Self::Th => "ธีมและลักษณะ",
                Self::Id => "Tampilan UI",
                Self::Tr => "Arayüz Teması",
                Self::Pl => "Wygląd",
                Self::Nl => "Uiterlijk",
                Self::Uk => "Оформлення",
                Self::Hi => "इंटरफ़ेस थीम",
            },
            "theme_sys" => match self {
                Self::ZhCn => "跟随系统",
                Self::ZhTw => "跟隨系統",
                Self::En => "System",
                Self::Ja => "システム",
                Self::Ko => "시스템",
                Self::De => "System",
                Self::Fr => "Système",
                Self::Es => "Sistema",
                Self::Ru => "Система",
                Self::Pt => "Sistema",
                Self::It => "Sistema",
                Self::Vi => "Hệ thống",
                Self::Ar => "النظام",
                Self::Th => "ระบบ",
                Self::Id => "Sistem",
                Self::Tr => "Sistem",
                Self::Pl => "System",
                Self::Nl => "Systeem",
                Self::Uk => "Система",
                Self::Hi => "सिस्टम",
            },
            "theme_dark" => match self {
                Self::ZhCn => "深色",
                Self::ZhTw => "深色",
                Self::En => "Dark",
                Self::Ja => "ダーク",
                Self::Ko => "다크",
                Self::De => "Dunkel",
                Self::Fr => "Sombre",
                Self::Es => "Oscuro",
                Self::Ru => "Тёмная",
                Self::Pt => "Escuro",
                Self::It => "Scuro",
                Self::Vi => "Tối",
                Self::Ar => "داكن",
                Self::Th => "มืด",
                Self::Id => "Gelap",
                Self::Tr => "Koyu",
                Self::Pl => "Ciemny",
                Self::Nl => "Donker",
                Self::Uk => "Темна",
                Self::Hi => "डार्क",
            },
            "theme_light" => match self {
                Self::ZhCn => "浅色",
                Self::ZhTw => "淺色",
                Self::En => "Light",
                Self::Ja => "ライト",
                Self::Ko => "라이트",
                Self::De => "Hell",
                Self::Fr => "Clair",
                Self::Es => "Claro",
                Self::Ru => "Светлая",
                Self::Pt => "Claro",
                Self::It => "Chiaro",
                Self::Vi => "Sáng",
                Self::Ar => "فاتح",
                Self::Th => "สว่าง",
                Self::Id => "Terang",
                Self::Tr => "Açık",
                Self::Pl => "Jasny",
                Self::Nl => "Licht",
                Self::Uk => "Світла",
                Self::Hi => "लाइट",
            },
            "high_contrast" => match self {
                Self::ZhCn => "增强对比度 (WCAG AAA)",
                Self::ZhTw => "增強對比度 (WCAG AAA)",
                Self::En => "High Contrast (WCAG)",
                Self::Ja => "ハイコントラスト (WCAG)",
                Self::Ko => "고대비 모드 (WCAG)",
                Self::De => "Hoher Kontrast (WCAG)",
                Self::Fr => "Contraste élevé (WCAG)",
                Self::Es => "Alto contraste (WCAG)",
                Self::Ru => "Высокий контраст",
                Self::Pt => "Alto contraste",
                Self::It => "Alto contrasto",
                Self::Vi => "Tương phản cao",
                Self::Ar => "تباين عالٍ",
                Self::Th => "คอนทราสต์สูง",
                Self::Id => "Kontras Tinggi",
                Self::Tr => "Yüksek Kontrast",
                Self::Pl => "Wysoki kontrast",
                Self::Nl => "Hoog contrast",
                Self::Uk => "Високий контраст",
                Self::Hi => "उच्च कंट्रास्ट",
            },
            "layout_scale" => match self {
                Self::ZhCn => "面板布局与缩放",
                Self::ZhTw => "面板佈局與縮放",
                Self::En => "Layout & UI Scale",
                Self::Ja => "レイアウトと拡大率",
                Self::Ko => "레이아웃 및 배율",
                Self::De => "Layout & Skalierung",
                Self::Fr => "Disposition & Échelle",
                Self::Es => "Diseño y escala",
                Self::Ru => "Макет и масштаб",
                Self::Pt => "Layout e escala",
                Self::It => "Layout e scala",
                Self::Vi => "Bố cục & Tỉ lệ",
                Self::Ar => "التخطيط والمقياس",
                Self::Th => "เลย์เอาต์และขนาด",
                Self::Id => "Tata Letak & Skala",
                Self::Tr => "Düzen ve Ölçek",
                Self::Pl => "Układ i skala",
                Self::Nl => "Indeling & schaal",
                Self::Uk => "Макет і масштаб",
                Self::Hi => "लेआउट और स्केल",
            },
            "inspector_key" => match self {
                Self::ZhCn => "信息栏 (I)",
                Self::ZhTw => "資訊欄 (I)",
                Self::En => "Inspector (I)",
                Self::Ja => "情報パネル (I)",
                Self::Ko => "정보 패널 (I)",
                Self::De => "Inspektor (I)",
                Self::Fr => "Inspecteur (I)",
                Self::Es => "Inspector (I)",
                Self::Ru => "Инспектор (I)",
                Self::Pt => "Inspetor (I)",
                Self::It => "Ispettore (I)",
                Self::Vi => "Thông tin (I)",
                Self::Ar => "المفتش (I)",
                Self::Th => "แถบข้อมูล (I)",
                Self::Id => "Inspektur (I)",
                Self::Tr => "Denetçi (I)",
                Self::Pl => "Inspektor (I)",
                Self::Nl => "Inspecteur (I)",
                Self::Uk => "Інспектор (I)",
                Self::Hi => "इंस्पेक्टर (I)",
            },
            "filmstrip_key" => match self {
                Self::ZhCn => "缩略图 (B)",
                Self::ZhTw => "縮圖欄 (B)",
                Self::En => "Filmstrip (B)",
                Self::Ja => "サムネイル (B)",
                Self::Ko => "썸네일 (B)",
                Self::De => "Filmstreifen (B)",
                Self::Fr => "Pellicule (B)",
                Self::Es => "Miniaturas (B)",
                Self::Ru => "Лента (B)",
                Self::Pt => "Miniaturas (B)",
                Self::It => "Miniature (B)",
                Self::Vi => "Ảnh thu nhỏ (B)",
                Self::Ar => "الشريط (B)",
                Self::Th => "แถบภาพย่อ (B)",
                Self::Id => "Filmstrip (B)",
                Self::Tr => "Film Şeridi (B)",
                Self::Pl => "Miniatury (B)",
                Self::Nl => "Filmstrip (B)",
                Self::Uk => "Стрічка (B)",
                Self::Hi => "थंबनेल (B)",
            },
            "single_key" => match self {
                Self::ZhCn => "单键快捷键模式 (0-5/B/I/P)",
                Self::ZhTw => "單鍵快捷鍵模式 (0-5/B/I/P)",
                Self::En => "Single-Key Shortcuts",
                Self::Ja => "単一キーショートカット",
                Self::Ko => "단일 키 단축키",
                Self::De => "Einzeltasten-Kürzel",
                Self::Fr => "Raccourcis touche unique",
                Self::Es => "Atajos de una tecla",
                Self::Ru => "Одноклавишные ярлыки",
                Self::Pt => "Atalhos de tecla única",
                Self::It => "Scorciatoie tasto singolo",
                Self::Vi => "Phím tắt đơn",
                Self::Ar => "اختصارات المفتاح الواحد",
                Self::Th => "ปุ่มลัดปุ่มเดียว",
                Self::Id => "Pintasan Satu Tombol",
                Self::Tr => "Tek Tuş Kısayolları",
                Self::Pl => "Skróty jednoklawiszowe",
                Self::Nl => "Enkeltoets-sneltoetsen",
                Self::Uk => "Одноклавішні ярлики",
                Self::Hi => "एकल-कुंजी शॉर्टकट",
            },
            "lang_section" => match self {
                Self::ZhCn => "界面语言 (20 种语言)",
                Self::ZhTw => "介面語言 (20 種語言)",
                Self::En => "Interface Language",
                Self::Ja => "表示言語",
                Self::Ko => "표시 언어",
                Self::De => "Sprache",
                Self::Fr => "Langue",
                Self::Es => "Idioma",
                Self::Ru => "Язык интерфейса",
                Self::Pt => "Idioma",
                Self::It => "Lingua",
                Self::Vi => "Ngôn ngữ",
                Self::Ar => "اللغة",
                Self::Th => "ภาษา",
                Self::Id => "Bahasa",
                Self::Tr => "Dil",
                Self::Pl => "Język",
                Self::Nl => "Taal",
                Self::Uk => "Мова",
                Self::Hi => "भाषा",
            },
            "assoc_section" => match self {
                Self::ZhCn => "系统文件关联",
                Self::ZhTw => "系統檔案關聯",
                Self::En => "System File Association",
                Self::Ja => "ファイル関連付け",
                Self::Ko => "파일 연결",
                Self::De => "Dateizuordnung",
                Self::Fr => "Association de fichiers",
                Self::Es => "Asociación de archivos",
                Self::Ru => "Ассоциация файлов",
                Self::Pt => "Associação de arquivos",
                Self::It => "Associazione file",
                Self::Vi => "Liên kết tệp hệ thống",
                Self::Ar => "ربط صيغ الملفات",
                Self::Th => "การเชื่อมโยงไฟล์",
                Self::Id => "Asosiasi File",
                Self::Tr => "Dosya İlişkilendirme",
                Self::Pl => "Skojarzenie plików",
                Self::Nl => "Bestandskoppeling",
                Self::Uk => "Асоціація файлів",
                Self::Hi => "फ़ाइल एसोसिएशन",
            },
            "assoc_btn" => match self {
                Self::ZhCn => "设置图像与 RAW 格式关联",
                Self::ZhTw => "設定影像與 RAW 格式關聯",
                Self::En => "Associate Image & RAW Formats",
                Self::Ja => "画像・RAW形式を関連付け",
                Self::Ko => "이미지 및 RAW 형식 연결",
                Self::De => "Bild- & RAW-Formate verknüpfen",
                Self::Fr => "Associer formats image & RAW",
                Self::Es => "Asociar formatos imagen y RAW",
                Self::Ru => "Связать форматы фото и RAW",
                Self::Pt => "Associar formatos de imagem",
                Self::It => "Associa formati immagine e RAW",
                Self::Vi => "Liên kết định dạng ảnh & RAW",
                Self::Ar => "ربط صيغ الصور و RAW",
                Self::Th => "ตั้งค่าการเชื่อมโยงไฟล์ภาพ/RAW",
                Self::Id => "Kaitkan Format Gambar & RAW",
                Self::Tr => "Görüntü ve RAW Biçimlerini İlişkilendir",
                Self::Pl => "Powiąż formaty obrazów i RAW",
                Self::Nl => "Koppel beeld- en RAW-formaten",
                Self::Uk => "Пов'язати формати фото і RAW",
                Self::Hi => "छवि और RAW प्रारूप जोड़ें",
            },
            "insp_sections" => match self {
                Self::ZhCn => "信息栏可展示模块",
                Self::ZhTw => "資訊欄可顯示模組",
                Self::En => "Inspector Visible Sections",
                Self::Ja => "情報パネル表示項目",
                Self::Ko => "정보 패널 표시 항목",
                Self::De => "Inspektor-Module",
                Self::Fr => "Sections de l'inspecteur",
                Self::Es => "Secciones del inspector",
                Self::Ru => "Разделы инспектора",
                Self::Pt => "Seções do inspetor",
                Self::It => "Sezioni ispettore",
                Self::Vi => "Mục hiển thị thông tin",
                Self::Ar => "أقسام لوحة المعلومات",
                Self::Th => "ส่วนที่แสดงในแถบข้อมูล",
                Self::Id => "Bagian Panel Info",
                Self::Tr => "Denetçi Görünür Bölümler",
                Self::Pl => "Sekcje inspektora",
                Self::Nl => "Inspecteur-secties",
                Self::Uk => "Розділи інспектора",
                Self::Hi => "इंस्पेक्टर दृश्य अनुभाग",
            },
            "sec_scope" => match self {
                Self::ZhCn => "直方图与广电波形图",
                Self::ZhTw => "直方圖與廣電波型圖",
                Self::En => "Histogram & Waveform",
                Self::Ja => "ヒストグラム・波形",
                Self::Ko => "히스토그램 / 파형",
                Self::De => "Histogramm & Waveform",
                Self::Fr => "Histogramme & Forme d'onde",
                Self::Es => "Histograma y onda",
                Self::Ru => "Гистограмма и осциллограф",
                Self::Pt => "Histograma e onda",
                Self::It => "Istogramma e forma d'onda",
                Self::Vi => "Biểu đồ & Dạng sóng",
                Self::Ar => "المدرج والموجة",
                Self::Th => "ฮิสโตแกรมและเวฟฟอร์ม",
                Self::Id => "Histogram & Waveform",
                Self::Tr => "Histogram ve Dalga",
                Self::Pl => "Histogram i przebieg",
                Self::Nl => "Histogram & golfvorm",
                Self::Uk => "Гістограма та хвиля",
                Self::Hi => "हिस्टोग्राम और वेवफॉर्म",
            },
            "sec_fc" => match self {
                Self::ZhCn => "伪色曝光监看",
                Self::ZhTw => "偽色曝光監看",
                Self::En => "False Color Exposure",
                Self::Ja => "フォルスカラー露出",
                Self::Ko => "폴스 컬러 노출",
                Self::De => "Falschfarben-Belichtung",
                Self::Fr => "Fausses couleurs",
                Self::Es => "Color falso",
                Self::Ru => "Псевдоцвета экспозиции",
                Self::Pt => "Cor falsa",
                Self::It => "Falsi colori",
                Self::Vi => "Màu giả phơi sáng",
                Self::Ar => "الألوان الزائفة للتعريض",
                Self::Th => "สีเทียมวัดแสง",
                Self::Id => "Warna Palsu Eksposur",
                Self::Tr => "Sahte Renk Pozlama",
                Self::Pl => "Fałszywe kolory",
                Self::Nl => "Valse kleuren",
                Self::Uk => "Псевдокольори експозиції",
                Self::Hi => "फ़ॉल्स कलर एक्सपोज़र",
            },
            "sec_cm" => match self {
                Self::ZhCn => "色彩管理管线",
                Self::ZhTw => "色彩管理管線",
                Self::En => "Color Management",
                Self::Ja => "カラーマネジメント",
                Self::Ko => "색상 관리",
                Self::De => "Farbmanagement",
                Self::Fr => "Gestion des couleurs",
                Self::Es => "Gestión de color",
                Self::Ru => "Управление цветом",
                Self::Pt => "Gestão de cores",
                Self::It => "Gestione colore",
                Self::Vi => "Quản lý màu sắc",
                Self::Ar => "إدارة الألوان",
                Self::Th => "การจัดการสี",
                Self::Id => "Manajemen Warna",
                Self::Tr => "Renk Yönetimi",
                Self::Pl => "Zarządzanie kolorem",
                Self::Nl => "Kleurbeheer",
                Self::Uk => "Керування кольором",
                Self::Hi => "रंग प्रबंधन",
            },
            "sec_params" => match self {
                Self::ZhCn => "媒体与拍摄参数",
                Self::ZhTw => "媒體與拍攝參數",
                Self::En => "Media & EXIF Details",
                Self::Ja => "メディア・撮影情報",
                Self::Ko => "미디어 및 촬영 정보",
                Self::De => "Medien- & EXIF-Daten",
                Self::Fr => "Paramètres média & EXIF",
                Self::Es => "Parámetros y EXIF",
                Self::Ru => "Параметры и EXIF",
                Self::Pt => "Parâmetros e EXIF",
                Self::It => "Dettagli media e EXIF",
                Self::Vi => "Thông số ảnh & Media",
                Self::Ar => "تفاصيل الوسائط و EXIF",
                Self::Th => "ข้อมูลสื่อและ EXIF",
                Self::Id => "Detail Media & EXIF",
                Self::Tr => "Medya ve EXIF Bilgisi",
                Self::Pl => "Parametry i EXIF",
                Self::Nl => "Media & EXIF-gegevens",
                Self::Uk => "Параметри та EXIF",
                Self::Hi => "मीडिया और EXIF विवरण",
            },
            "sec_footer" => match self {
                Self::ZhCn => "版本与版权页脚",
                Self::ZhTw => "版本與版權頁尾",
                Self::En => "Version & Copyright Footer",
                Self::Ja => "バージョン・著作権表示",
                Self::Ko => "버전 및 저작권",
                Self::De => "Version & Copyright",
                Self::Fr => "Version & Droits",
                Self::Es => "Versión y derechos",
                Self::Ru => "Версия и авторские права",
                Self::Pt => "Versão e direitos",
                Self::It => "Versione e copyright",
                Self::Vi => "Phiên bản & Bản quyền",
                Self::Ar => "الإصدار وحقوق النشر",
                Self::Th => "เวอร์ชันและลิขสิทธิ์",
                Self::Id => "Versi & Hak Cipta",
                Self::Tr => "Sürüm ve Telif",
                Self::Pl => "Wersja i prawa",
                Self::Nl => "Versie & copyright",
                Self::Uk => "Версія та авторство",
                Self::Hi => "संस्करण और कॉपीराइट",
            },
            "raw_on" => match self {
                Self::ZhCn => "RAW还原:开",
                Self::ZhTw => "RAW還原:開",
                Self::En => "RAW: On",
                Self::Ja => "RAW現像:入",
                Self::Ko => "RAW복원:켬",
                Self::De => "RAW: Ein",
                Self::Fr => "RAW: Oui",
                Self::Es => "RAW: Sí",
                Self::Ru => "RAW: Вкл",
                Self::Pt => "RAW: Sim",
                Self::It => "RAW: On",
                Self::Vi => "RAW: Bật",
                Self::Ar => "RAW: تشغيل",
                Self::Th => "RAW: เปิด",
                Self::Id => "RAW: Aktif",
                Self::Tr => "RAW: Açık",
                Self::Pl => "RAW: Wł.",
                Self::Nl => "RAW: Aan",
                Self::Uk => "RAW: Увімк",
                Self::Hi => "RAW: चालू",
            },
            "raw_off" => match self {
                Self::ZhCn => "RAW还原:关",
                Self::ZhTw => "RAW還原:關",
                Self::En => "RAW: Off",
                Self::Ja => "RAW現像:切",
                Self::Ko => "RAW복원:끔",
                Self::De => "RAW: Aus",
                Self::Fr => "RAW: Non",
                Self::Es => "RAW: No",
                Self::Ru => "RAW: Выкл",
                Self::Pt => "RAW: Não",
                Self::It => "RAW: Off",
                Self::Vi => "RAW: Tắt",
                Self::Ar => "RAW: إيقاف",
                Self::Th => "RAW: ปิด",
                Self::Id => "RAW: Mati",
                Self::Tr => "RAW: Kapalı",
                Self::Pl => "RAW: Wył.",
                Self::Nl => "RAW: Uit",
                Self::Uk => "RAW: Вимк",
                Self::Hi => "RAW: बंद",
            },
            "pano_off" => match self {
                Self::ZhCn => "全景:关",
                Self::ZhTw => "全景:關",
                Self::En => "Pano:Off",
                Self::Ja => "パノラマ:切",
                Self::Ko => "파노라마:끔",
                Self::De => "Pano:Aus",
                Self::Fr => "Pano:Non",
                Self::Es => "Pano:No",
                Self::Ru => "Пано:Выкл",
                Self::Pt => "Pano:Não",
                Self::It => "Pano:Off",
                Self::Vi => "Toàn cảnh:Tắt",
                Self::Ar => "بانوراما:إيقاف",
                Self::Th => "พาโนรามา:ปิด",
                Self::Id => "Pano:Mati",
                Self::Tr => "Pano:Kapalı",
                Self::Pl => "Pano:Wył",
                Self::Nl => "Pano:Uit",
                Self::Uk => "Пано:Вимк",
                Self::Hi => "पैनो:बंद",
            },
            "filter_all" => match self {
                Self::ZhCn | Self::ZhTw => "全部",
                Self::En => "All",
                Self::Ja => "全て",
                Self::Ko => "전체",
                Self::De => "Alle",
                Self::Fr => "Tous",
                Self::Es => "Todo",
                Self::Ru => "Все",
                Self::Pt => "Tudo",
                Self::It => "Tutti",
                Self::Vi => "Tất cả",
                Self::Ar => "الكل",
                Self::Th => "ทั้งหมด",
                Self::Id => "Semua",
                Self::Tr => "Tümü",
                Self::Pl => "Wszyst.",
                Self::Nl => "Alles",
                Self::Uk => "Усі",
                Self::Hi => "सभी",
            },
            "filter_photo" => match self {
                Self::ZhCn => "图片",
                Self::ZhTw => "圖片",
                Self::En => "Photo",
                Self::Ja => "写真",
                Self::Ko => "사진",
                Self::De => "Foto",
                Self::Fr => "Photo",
                Self::Es => "Foto",
                Self::Ru => "Фото",
                Self::Pt => "Foto",
                Self::It => "Foto",
                Self::Vi => "Ảnh",
                Self::Ar => "صور",
                Self::Th => "ภาพ",
                Self::Id => "Foto",
                Self::Tr => "Foto",
                Self::Pl => "Foto",
                Self::Nl => "Foto",
                Self::Uk => "Фото",
                Self::Hi => "फ़ोटो",
            },
            "filter_video" => match self {
                Self::ZhCn => "视频",
                Self::ZhTw => "影片",
                Self::En | Self::De | Self::Fr | Self::Es | Self::Pt | Self::It | Self::Vi | Self::Id | Self::Nl => "Video",
                Self::Ja => "動画",
                Self::Ko => "동영상",
                Self::Ru => "Видео",
                Self::Ar => "فيديو",
                Self::Th => "วิดีโอ",
                Self::Tr => "Video",
                Self::Pl => "Wideo",
                Self::Uk => "Відео",
                Self::Hi => "वीडियो",
            },
            "filter_doc" => match self {
                Self::ZhCn => "文档/3D",
                Self::ZhTw => "文件/3D",
                Self::En | Self::Fr | Self::Es | Self::Pt | Self::It | Self::Nl => "Doc/3D",
                Self::Ja => "文書/3D",
                Self::Ko => "문서/3D",
                Self::De => "Dok/3D",
                Self::Ru => "Док/3D",
                Self::Vi => "Tài liệu",
                Self::Ar => "مستند/3D",
                Self::Th => "เอกสาร",
                Self::Id => "Dok/3D",
                Self::Tr => "Belge/3D",
                Self::Pl => "Dok/3D",
                Self::Uk => "Док/3D",
                Self::Hi => "दस्तावेज़",
            },
            "imported_only" => match self {
                Self::ZhCn => "仅看本次导入",
                Self::ZhTw => "僅看本次匯入",
                Self::En => "Imported Only",
                Self::Ja => "今回取込のみ",
                Self::Ko => "가져온 항목만",
                Self::De => "Nur Import",
                Self::Fr => "Importés",
                Self::Es => "Solo import.",
                Self::Ru => "Только импорт",
                Self::Pt => "Só importados",
                Self::It => "Solo import.",
                Self::Vi => "Chỉ đã nhập",
                Self::Ar => "المستورد فقط",
                Self::Th => "เฉพาะที่นำเข้า",
                Self::Id => "Hanya Impor",
                Self::Tr => "Yalnız İçe Akt.",
                Self::Pl => "Tylko import",
                Self::Nl => "Alleen import",
                Self::Uk => "Тільки імпорт",
                Self::Hi => "केवल आयातित",
            },
            "rating" => match self {
                Self::ZhCn => "评分",
                Self::ZhTw => "評分",
                Self::En => "Rating",
                Self::Ja => "評価",
                Self::Ko => "별점",
                Self::De => "Bewertung",
                Self::Fr => "Note",
                Self::Es => "Nota",
                Self::Ru => "Оценка",
                Self::Pt => "Nota",
                Self::It => "Voto",
                Self::Vi => "Đánh giá",
                Self::Ar => "تقييم",
                Self::Th => "คะแนน",
                Self::Id => "Rating",
                Self::Tr => "Puan",
                Self::Pl => "Ocena",
                Self::Nl => "Score",
                Self::Uk => "Оцінка",
                Self::Hi => "रेटिंग",
            },
            "trim_short" => match self {
                Self::ZhCn => "清理",
                Self::ZhTw => "清理",
                Self::En => "Trim",
                Self::Ja => "解放",
                Self::Ko => "정리",
                Self::De => "Leeren",
                Self::Fr => "Vider",
                Self::Es => "Limpiar",
                Self::Ru => "Очист.",
                Self::Pt => "Limpar",
                Self::It => "Pulisci",
                Self::Vi => "Dọn",
                Self::Ar => "تنظيف",
                Self::Th => "ล้าง",
                Self::Id => "Bersih",
                Self::Tr => "Temizle",
                Self::Pl => "Czyść",
                Self::Nl => "Opsch.",
                Self::Uk => "Очист.",
                Self::Hi => "साफ़",
            },
            "quit_hotkey" => match self {
                Self::ZhCn => "退出应用 (Ctrl+Alt+Q)",
                Self::ZhTw => "結束應用 (Ctrl+Alt+Q)",
                Self::En => "Quit App (Ctrl+Alt+Q)",
                Self::Ja => "アプリを終了 (Ctrl+Alt+Q)",
                Self::Ko => "앱 종료 (Ctrl+Alt+Q)",
                Self::De => "Beenden (Ctrl+Alt+Q)",
                Self::Fr => "Quitter (Ctrl+Alt+Q)",
                Self::Es => "Salir (Ctrl+Alt+Q)",
                Self::Ru => "Выход (Ctrl+Alt+Q)",
                Self::Pt => "Sair (Ctrl+Alt+Q)",
                Self::It => "Esci (Ctrl+Alt+Q)",
                Self::Vi => "Thoát (Ctrl+Alt+Q)",
                Self::Ar => "خروج (Ctrl+Alt+Q)",
                Self::Th => "ออกจากโปรแกรม (Ctrl+Alt+Q)",
                Self::Id => "Keluar (Ctrl+Alt+Q)",
                Self::Tr => "Çıkış (Ctrl+Alt+Q)",
                Self::Pl => "Zakończ (Ctrl+Alt+Q)",
                Self::Nl => "Afsluiten (Ctrl+Alt+Q)",
                Self::Uk => "Вихід (Ctrl+Alt+Q)",
                Self::Hi => "बाहर निकलें (Ctrl+Alt+Q)",
            },
            "video_params" => match self {
                Self::ZhCn => "视频媒体参数",
                Self::ZhTw => "影片媒體參數",
                Self::En => "Video Media Info",
                Self::Ja => "動画メディア情報",
                Self::Ko => "동영상 미디어 정보",
                Self::De => "Video-Parameter",
                Self::Fr => "Infos vidéo",
                Self::Es => "Info de vídeo",
                Self::Ru => "Параметры видео",
                Self::Pt => "Info de vídeo",
                Self::It => "Info video",
                Self::Vi => "Thông số video",
                Self::Ar => "معلومات الفيديو",
                Self::Th => "ข้อมูลวิดีโอ",
                Self::Id => "Info Video",
                Self::Tr => "Video Bilgisi",
                Self::Pl => "Parametry wideo",
                Self::Nl => "Video-info",
                Self::Uk => "Параметри відео",
                Self::Hi => "वीडियो जानकारी",
            },
            "model3d_params" => match self {
                Self::ZhCn => "3D 模型参数",
                Self::ZhTw => "3D 模型參數",
                Self::En => "3D Model Info",
                Self::Ja => "3Dモデル情報",
                Self::Ko => "3D 모델 정보",
                Self::De => "3D-Modell-Daten",
                Self::Fr => "Infos modèle 3D",
                Self::Es => "Info modelo 3D",
                Self::Ru => "Параметры 3D",
                Self::Pt => "Info modelo 3D",
                Self::It => "Info modello 3D",
                Self::Vi => "Thông số 3D",
                Self::Ar => "معلومات 3D",
                Self::Th => "ข้อมูลโมเดล 3D",
                Self::Id => "Info Model 3D",
                Self::Tr => "3D Model Bilgisi",
                Self::Pl => "Parametry 3D",
                Self::Nl => "3D-modelinfo",
                Self::Uk => "Параметри 3D",
                Self::Hi => "3D मॉडल जानकारी",
            },
            "doc_params" => match self {
                Self::ZhCn => "矢量与文档参数",
                Self::ZhTw => "向量與文件參數",
                Self::En => "Vector / Doc Info",
                Self::Ja => "ベクター・文書情報",
                Self::Ko => "벡터 / 문서 정보",
                Self::De => "Vektor- & Dok-Info",
                Self::Fr => "Infos vecteur / doc",
                Self::Es => "Info vector / doc",
                Self::Ru => "Вектор и документ",
                Self::Pt => "Info vetor / doc",
                Self::It => "Info vettore / doc",
                Self::Vi => "Thông số vector/tài liệu",
                Self::Ar => "معلومات المستند",
                Self::Th => "ข้อมูลเวกเตอร์/เอกสาร",
                Self::Id => "Info Vektor / Dok",
                Self::Tr => "Vektör / Belge Bilgisi",
                Self::Pl => "Wektor / Dokument",
                Self::Nl => "Vector / Doc info",
                Self::Uk => "Вектор / Документ",
                Self::Hi => "वेक्टर / दस्तावेज़",
            },
            "exif_params" => match self {
                Self::ZhCn => "拍摄参数 (EXIF)",
                Self::ZhTw => "拍攝參數 (EXIF)",
                Self::En => "Capture Info (EXIF)",
                Self::Ja => "撮影情報 (EXIF)",
                Self::Ko => "촬영 정보 (EXIF)",
                Self::De => "Aufnahmedaten (EXIF)",
                Self::Fr => "Données EXIF",
                Self::Es => "Datos EXIF",
                Self::Ru => "Параметры (EXIF)",
                Self::Pt => "Dados EXIF",
                Self::It => "Dati EXIF",
                Self::Vi => "Thông số chụp (EXIF)",
                Self::Ar => "بيانات التصوير (EXIF)",
                Self::Th => "ข้อมูลการถ่ายภาพ (EXIF)",
                Self::Id => "Info Kamera (EXIF)",
                Self::Tr => "Çekim Bilgisi (EXIF)",
                Self::Pl => "Dane EXIF",
                Self::Nl => "Opname-info (EXIF)",
                Self::Uk => "Параметри (EXIF)",
                Self::Hi => "कैप्चर जानकारी (EXIF)",
            },
            "wave_btn" => match self {
                Self::ZhCn => "波形",
                Self::ZhTw => "波形",
                Self::En => "Wave",
                Self::Ja => "波形",
                Self::Ko => "파형",
                Self::De => "Welle",
                Self::Fr => "Onde",
                Self::Es => "Onda",
                Self::Ru => "Волна",
                Self::Pt => "Onda",
                Self::It => "Onda",
                Self::Vi => "Sóng",
                Self::Ar => "موجة",
                Self::Th => "คลื่น",
                Self::Id => "Wave",
                Self::Tr => "Dalga",
                Self::Pl => "Fala",
                Self::Nl => "Golf",
                Self::Uk => "Хвиля",
                Self::Hi => "वेव",
            },
            "luma_btn" => match self {
                Self::ZhCn => "黑白",
                Self::ZhTw => "黑白",
                Self::En => "Luma",
                Self::Ja => "輝度",
                Self::Ko => "휘도",
                Self::De => "Luma",
                Self::Fr => "Luma",
                Self::Es => "Luma",
                Self::Ru => "Ярк.",
                Self::Pt => "Luma",
                Self::It => "Luma",
                Self::Vi => "Sáng",
                Self::Ar => "سطوع",
                Self::Th => "ขาวดำ",
                Self::Id => "Luma",
                Self::Tr => "Luma",
                Self::Pl => "Luma",
                Self::Nl => "Luma",
                Self::Uk => "Яскр.",
                Self::Hi => "लूमा",
            },
            "full_details" => self.pick([
                "完整详情 ↗", "完整詳情 ↗", "Full Info ↗", "詳細情報 ↗", "전체 정보 ↗",
                "Details ↗", "Détails ↗", "Detalles ↗", "Подробнее ↗", "Detalhes ↗",
                "Dettagli ↗", "Chi tiết ↗", "التفاصيل ↗", "รายละเอียด ↗", "Detail ↗",
                "Ayrıntılar ↗", "Szczegóły ↗", "Details ↗", "Деталі ↗", "पूरा विवरण ↗",
            ]),
            // ── Canvas Background Presets (All 20 Languages) ──
            "bg_white" => self.pick([
                "纯白", "純白", "White", "純白", "순백", "Weiß", "Blanc", "Blanco", "Белый", "Branco",
                "Bianco", "Trắng", "أبيض", "ขาว", "Putih", "Beyaz", "Biały", "Wit", "Білий", "सफ़ेद",
            ]),
            "bg_light_gray" => self.pick([
                "浅灰", "淺灰", "Light Gray", "明灰", "밝은 회색", "Hellgrau", "Gris clair", "Gris claro", "Светло-сер.", "Cinza claro",
                "Grigio ch.", "Xám nhạt", "رمادي فاتح", "เทาอ่อน", "Abu terang", "Açık gri", "Jasnoszary", "Lichtgrijs", "Світло-сір.", "हल्का धूसर",
            ]),
            "bg_medium_gray" => self.pick([
                "中灰", "中灰", "Med Gray", "中灰", "중간 회색", "Mittelgrau", "Gris moyen", "Gris medio", "Серый", "Cinza méd.",
                "Grigio med.", "Xám vừa", "رمادي متوسط", "เทากลาง", "Abu sedang", "Orta gri", "Szary", "Middengrijs", "Сірий", "मध्यम धूसर",
            ]),
            "bg_dark_gray" => self.pick([
                "深灰", "深灰", "Dark Gray", "暗灰", "어두운 회색", "Dunkelgrau", "Gris foncé", "Gris oscuro", "Тёмно-сер.", "Cinza esc.",
                "Grigio sc.", "Xám đậm", "رمادي داكن", "เทาเข้ม", "Abu gelap", "Koyu gri", "Ciemnoszary", "Donkergrijs", "Темно-сір.", "गहरा धूसर",
            ]),
            "bg_dim_gray" => self.pick([
                "暗灰", "炭灰", "Dim Gray", "炭灰", "짙은 회색", "Anthrazit", "Gris somb.", "Gris tenue", "Графит", "Cinza graf.",
                "Antracite", "Xám than", "رمادي معتم", "เทาหม่น", "Abu redup", "Mat gri", "Grafitowy", "Antraciet", "Графіт", "धुंधला धूसर",
            ]),
            "bg_black" => self.pick([
                "纯黑", "純黑", "Black", "純黒", "순흑", "Schwarz", "Noir", "Negro", "Чёрный", "Preto",
                "Nero", "Đen", "أسود", "ดำ", "Hitam", "Siyah", "Czarny", "Zwart", "Чорний", "काला",
            ]),
            // ── Histogram Zones & False Color ──
            "zone_blacks" => self.pick([
                "黑色", "黑色", "Blacks", "黒", "블랙", "Schwarz", "Noirs", "Negros", "Чёрные", "Pretos",
                "Neri", "Đen", "أسود", "ดำ", "Hitam", "Siyahlar", "Czernie", "Zwart", "Чорні", "काले",
            ]),
            "zone_shadows" => self.pick([
                "阴影", "陰影", "Shadows", "シャドウ", "어두운", "Tiefen", "Ombres", "Sombras", "Тени", "Sombras",
                "Ombre", "Tối", "ظلال", "เงา", "Bayangan", "Gölgeler", "Cienie", "Schaduw", "Тіні", "छाया",
            ]),
            "zone_exp" => self.pick([
                "曝光", "曝光", "Exp", "露出", "노출", "Bel.", "Exp.", "Exp.", "Эксп.", "Exp.",
                "Esp.", "Phơi sáng", "تعريض", "แสง", "Eksp.", "Poz.", "Eksp.", "Bel.", "Експ.", "एक्सप.",
            ]),
            "zone_highs" => self.pick([
                "高光", "高光", "Highs", "ハイライト", "밝은", "Lichter", "Hautes", "Altas", "Света", "Realces",
                "Luci", "Sáng", "إضاءة", "ไฮไลต์", "Sorotan", "Vurgular", "Światła", "Hoog.", "Світла", "हाइलाइट",
            ]),
            "zone_whites" => self.pick([
                "白色", "白色", "Whites", "白", "화이트", "Weiß", "Blancs", "Blancos", "Белые", "Brancos",
                "Bianchi", "Trắng", "أبيض", "ขาว", "Putih", "Beyazlar", "Biele", "Wit", "Білі", "सफ़ेद",
            ]),
            "status_on" => self.pick([
                "已开启", "已開啟", "Active", "オン", "켜짐", "Aktiv", "Actif", "Activo", "Вкл.", "Ativo",
                "Attivo", "Đang bật", "مفعل", "เปิดอยู่", "Aktif", "Açık", "Wł.", "Aan", "Увімк.", "चालू",
            ]),
            "status_off" => self.pick([
                "已关闭", "已關閉", "Off", "オフ", "꺼짐", "Aus", "Désact.", "Apagado", "Выкл.", "Deslig.",
                "Spento", "Đã tắt", "متوقف", "ปิดอยู่", "Mati", "Kapalı", "Wył.", "Uit", "Вимк.", "बंद",
            ]),
            "fc_off" => self.pick([
                "关闭", "關閉", "Off", "オフ", "꺼짐", "Aus", "Désactivé", "Apagado", "Выкл.", "Desligado",
                "Spento", "Tắt", "إيقاف", "ปิด", "Mati", "Kapalı", "Wyłączone", "Uit", "Вимкнено", "बंद",
            ]),
            "fc_clipping" => self.pick([
                "高光/阴影剪切警告", "高光/陰影剪切警告", "Highlight/Shadow Clipping", "白飛び/黒潰れ警告", "하이라이트/섀도 클리핑",
                "Lichter/Tiefen-Clipping", "Écrêtage hautes/basses", "Recorte altas/sombras", "Отсечка светов/теней", "Corte realces/sombras",
                "Clipping luci/ombre", "Cảnh báo cháy sáng/tối", "تحذير قص الإضاءة والظل", "เตือนแสงจ้า/เงามืด", "Kliping Sorotan/Bayangan",
                "Parlama/Gölge Kırpması", "Obcinanie świateł/cieni", "Hooglicht/Schaduw clipping", "Відсічка світла/тіней", "हाइलाइट/शैडो क्लिपिंग",
            ]),
            "fc_arri" => self.pick([
                "ARRI 电影伪色 (IRE)", "ARRI 電影偽色 (IRE)", "ARRI Cinema (IRE)", "ARRI シネマ (IRE)", "ARRI 시네마 (IRE)",
                "ARRI Kino (IRE)", "ARRI Cinéma (IRE)", "ARRI Cine (IRE)", "ARRI Кино (IRE)", "ARRI Cinema (IRE)",
                "ARRI Cinema (IRE)", "ARRI Điện ảnh (IRE)", "ARRI سينما (IRE)", "ARRI ซีเนมา (IRE)", "ARRI Sinema (IRE)",
                "ARRI Sinema (IRE)", "ARRI Kino (IRE)", "ARRI Cinema (IRE)", "ARRI Кіно (IRE)", "ARRI सिनेमा (IRE)",
            ]),
            "fc_red" => self.pick([
                "RED 电影曝光表 (IRE)", "RED 電影曝光表 (IRE)", "RED Exposure (IRE)", "RED 露出メーター (IRE)", "RED 노출계 (IRE)",
                "RED Belichtung (IRE)", "RED Exposition (IRE)", "RED Exposición (IRE)", "RED Экспозиция (IRE)", "RED Exposição (IRE)",
                "RED Esposizione (IRE)", "RED Phơi sáng (IRE)", "RED تعريض (IRE)", "RED วัดแสง (IRE)", "RED Eksposur (IRE)",
                "RED Pozlama (IRE)", "RED Ekspozycja (IRE)", "RED Belichting (IRE)", "RED Експозиція (IRE)", "RED एक्सपोज़र (IRE)",
            ]),
            "fc_sony" => self.pick([
                "Sony S-Log 伪色 (IRE)", "Sony S-Log 偽色 (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)",
                "Sony S-Log (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)",
                "Sony S-Log (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)",
                "Sony S-Log (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)", "Sony S-Log (IRE)",
            ]),
            "fc_zebra95" => self.pick([
                "高光斑马纹 (95% IRE)", "高光斑馬紋 (95% IRE)", "Zebra Stripes (95%)", "ゼブラ (95% IRE)", "지브라 (95% IRE)",
                "Zebra (95% IRE)", "Zébra (95% IRE)", "Cebra (95% IRE)", "Зебра (95% IRE)", "Zebra (95% IRE)",
                "Zebra (95% IRE)", "Sọc ngựa vằn (95%)", "خطوط زيبرا (95%)", "ซีบรา (95% IRE)", "Zebra (95% IRE)",
                "Zebra (95% IRE)", "Zebra (95% IRE)", "Zebra (95% IRE)", "Зебра (95% IRE)", "ज़ेब्रा (95% IRE)",
            ]),
            "fc_zebra100" => self.pick([
                "纯白过曝斑马纹 (100%)", "純白過曝斑馬紋 (100%)", "Clip Zebra (100%)", "クリップゼブラ (100%)", "과노출 지브라 (100%)",
                "Clip-Zebra (100%)", "Zébra écrêtage (100%)", "Cebra recorte (100%)", "Зебра отсечки (100%)", "Zebra corte (100%)",
                "Zebra clipping (100%)", "Ngựa vằn cháy (100%)", "زيبرا فرط التعريض (100%)", "ซีบราแสงเกิน (100%)", "Zebra Klip (100%)",
                "Aşırı Poz Zebra (100%)", "Zebra przepaleń (100%)", "Clip-zebra (100%)", "Зебра відсічки (100%)", "क्लिप ज़ेब्रा (100%)",
            ]),
            // ── Color Management & Inspector Rows ──
            "cm_default_icc" => self.pick([
                "· 默认 ICC", "· 預設 ICC", "· Default ICC", "· 標準 ICC", "· 기본 ICC",
                "· Standard-ICC", "· ICC par défaut", "· ICC pred.", "· Станд. ICC", "· ICC padrão",
                "· ICC predef.", "· ICC mặc định", "· ICC افتراضي", "· ICC เริ่มต้น", "· ICC Default",
                "· Varsayılan ICC", "· Domyślny ICC", "· Standaard ICC", "· Станд. ICC", "· डिफ़ॉल्ट ICC",
            ]),
            "cm_bit_pipe" => self.pick([
                "位深管线", "位深管線", "Bit Pipeline", "ビット処理", "비트 파이프라인",
                "Bit-Pipeline", "Pipeline bits", "Canal de bits", "Битность", "Pipeline bits",
                "Pipeline bit", "Luồng bit", "مسار البت", "ท่อบิตสี", "Pipeline Bit",
                "Bit Hattı", "Potok bitowy", "Bit-pijplijn", "Бітність", "बिट पाइपलाइन",
            ]),
            "cm_output" => self.pick([
                "输出通道", "輸出通道", "Output", "出力", "출력 채널",
                "Ausgabe", "Sortie", "Salida", "Вывод", "Saída",
                "Uscita", "Đầu ra", "الإخراج", "เอาต์พุต", "Output",
                "Çıkış", "Wyjście", "Uitvoer", "Вивід", "आउटपुट",
            ]),
            "cm_intent" => self.pick([
                "渲染意图", "渲染意圖", "Intent", "レンダリング", "렌더링 의도",
                "Priorität", "Intention", "Propósito", "Намерение", "Intenção",
                "Intento", "Mục đích", "نية العرض", "เจตนาสี", "Intent",
                "Amaç", "Zamiar", "Intentie", "Намір", "रेंडर इंटेंट",
            ]),
            "cm_gpu" => self.pick([
                "计算引擎", "計算引擎", "GPU Engine", "GPUエンジン", "GPU 엔진",
                "GPU-Engine", "Moteur GPU", "Motor GPU", "Движок GPU", "Motor GPU",
                "Motore GPU", "Nhân GPU", "محرك GPU", "เอนจิน GPU", "Mesin GPU",
                "GPU Motoru", "Silnik GPU", "GPU-engine", "Рушій GPU", "GPU इंजन",
            ]),
            "cm_float_lin" => self.pick([
                "32b 浮点线性", "32b 浮點線性", "32b Float Linear", "32b 浮動小数線形", "32b 부동 선형",
                "32b Float Linear", "32b Flottant lin.", "32b Float lineal", "32b Float лин.", "32b Float linear",
                "32b Float lineare", "32b Float tuyến tính", "32b خطي عائم", "32b ลิเนียร์", "32b Float Linear",
                "32b Float Doğrusal", "32b Float liniowy", "32b Float lineair", "32b Float лін.", "32b फ़्लोट लीनियर",
            ]),
            "out_hdr16" => self.pick([
                "真 16-bit HDR (scRGB)", "真 16-bit HDR (scRGB)", "True 16-bit scRGB HDR", "16-bit scRGB HDR", "16-bit scRGB HDR",
                "Echtes 16-bit HDR", "Vrai 16-bit HDR", "16-bit scRGB HDR", "16-бит scRGB HDR", "16-bit scRGB HDR",
                "16-bit scRGB HDR", "16-bit scRGB HDR", "16-بت HDR حقيقي", "16-bit scRGB HDR", "16-bit scRGB HDR",
                "Gerçek 16-bit HDR", "16-bit scRGB HDR", "Echt 16-bit HDR", "16-біт scRGB HDR", "असली 16-बिट HDR",
            ]),
            "out_10bit" => self.pick([
                "真 10-bit 硬件直出", "真 10-bit 硬體直出", "True 10-bit Hardware", "10-bit ハード出力", "10-bit 하드웨어",
                "Echtes 10-bit", "Vrai 10-bit matériel", "10-bit hardware", "10-бит аппаратный", "10-bit hardware",
                "10-bit hardware", "10-bit phần cứng", "10-بت عتادي", "10-bit ฮาร์ดแวร์", "10-bit Hardware",
                "Gerçek 10-bit", "10-bit sprzętowy", "Echt 10-bit", "10-біт апаратний", "असली 10-बिट",
            ]),
            "out_edr" => self.pick([
                "真 16-bit EDR / P3", "真 16-bit EDR / P3", "True 16-bit EDR / P3", "16-bit EDR / P3", "16-bit EDR / P3",
                "16-bit EDR / P3", "16-bit EDR / P3", "16-bit EDR / P3", "16-бит EDR / P3", "16-bit EDR / P3",
                "16-bit EDR / P3", "16-bit EDR / P3", "16-بت EDR / P3", "16-bit EDR / P3", "16-bit EDR / P3",
                "16-bit EDR / P3", "16-bit EDR / P3", "16-bit EDR / P3", "16-біт EDR / P3", "16-बिट EDR / P3",
            ]),
            "out_8dither" => self.pick([
                "8-bit + GPU TPDF 抖动", "8-bit + GPU TPDF 抖動", "8-bit + GPU TPDF Dither", "8-bit + TPDF ディザ", "8-bit + TPDF 디더링",
                "8-bit + TPDF-Dither", "8-bit + tramage TPDF", "8-bit + tramado TPDF", "8-бит + TPDF дизер", "8-bit + TPDF dither",
                "8-bit + dithering TPDF", "8-bit + khử dải TPDF", "8-بت + تنعيم TPDF", "8-bit + TPDF ไดเธอร์", "8-bit + Dither TPDF",
                "8-bit + TPDF Titreme", "8-bit + dithering TPDF", "8-bit + TPDF-dither", "8-біт + TPDF дизер", "8-बिट + TPDF डिथर",
            ]),
            // ── Inspector Format-Aware Keys (Photo/RAW, Video, 3D, Vector/PDF) ──
            "k_format" => self.pick([
                "图片类型", "圖片類型", "Format", "形式", "형식", "Format", "Format", "Formato", "Формат", "Formato",
                "Formato", "Định dạng", "التنسيق", "รูปแบบ", "Format", "Biçim", "Format", "Formaat", "Формат", "प्रारूप",
            ]),
            "k_bits" => self.pick([
                "色彩位深", "色彩位深", "Bit Depth", "色深度", "비트 심도", "Farbtiefe", "Profondeur", "Profundidad", "Глубина цвета", "Profund. cor",
                "Profond. bit", "Độ sâu màu", "عمق اللون", "ความลึกสี", "Kedalaman Bit", "Bit Derinliği", "Głębia koloru", "Kleurdiepte", "Глибина кольору", "बिट गहराई",
            ]),
            "k_chroma" => self.pick([
                "色度采样", "色度採樣", "Chroma", "クロマ", "크로마", "Chroma", "Chroma", "Croma", "Субдискрет.", "Croma",
                "Croma", "Lấy mẫu màu", "أخذ عينات", "โครมา", "Kroma", "Kroma", "Chroma", "Chroma", "Субдискрет.", "क्रोमा",
            ]),
            "k_res_ratio" => self.pick([
                "分辨率 / 比例", "解析度 / 比例", "Size / Ratio", "解像度 / 比率", "해상도 / 비율", "Größe / Verh.", "Taille / Ratio", "Tamaño / Rel.", "Размер / Соотн.", "Tam. / Prop.",
                "Dim. / Rapp.", "Kích thước", "الأبعاد / النسبة", "ความละเอียด", "Ukuran / Rasio", "Boyut / Oran", "Rozmiar / Prop.", "Grootte / Verh.", "Розмір / Співв.", "आकार / अनुपात",
            ]),
            "k_size_time" => self.pick([
                "大小 / 耗时", "大小 / 耗時", "Size / Time", "容量 / 時間", "크기 / 시간", "Größe / Zeit", "Taille / Temps", "Tamaño / Tiempo", "Размер / Время", "Tam. / Tempo",
                "Dim. / Tempo", "Dung lượng", "الحجم / الوقت", "ขนาด / เวลา", "Ukuran / Waktu", "Boyut / Süre", "Rozmiar / Czas", "Grootte / Tijd", "Розмір / Час", "आकार / समय",
            ]),
            "k_make" => self.pick([
                "相机厂商", "相機廠商", "Make", "メーカー", "제조사", "Hersteller", "Fabricant", "Fabricante", "Производитель", "Fabricante",
                "Produttore", "Hãng máy", "الشركة المصنعة", "ผู้ผลิต", "Merek", "Üretici", "Producent", "Fabrikant", "Виробник", "निर्माता",
            ]),
            "k_camera" => self.pick([
                "设备型号", "裝置型號", "Camera", "カメラ機種", "카메라 모델", "Kamera", "Appareil", "Cámara", "Камера", "Câmera",
                "Fotocamera", "Máy ảnh", "الكاميرا", "กล้อง", "Kamera", "Kamera", "Aparat", "Camera", "Камера", "कैमरा",
            ]),
            "k_lens" => self.pick([
                "镜头型号", "鏡頭型號", "Lens", "レンズ", "렌즈", "Objektiv", "Objectif", "Objetivo", "Объектив", "Lente",
                "Obiettivo", "Ống kính", "العدسة", "เลนส์", "Lensa", "Lens", "Obiektyw", "Lens", "Об'єктив", "लेंस",
            ]),
            "k_lens_spec" => self.pick([
                "镜头规格", "鏡頭規格", "Lens Spec", "レンズ仕様", "렌즈 사양", "Objektiv-Spez.", "Spéc. objectif", "Espec. lente", "Спец. объектива", "Espec. lente",
                "Spec. obiettivo", "Thông số ống", "مواصفات العدسة", "สเปกเลนส์", "Spek Lensa", "Lens Özelliği", "Spec. obiektywu", "Lensspec.", "Спец. об'єктива", "लेंस विवरण",
            ]),
            "k_focal" => self.pick([
                "焦距 / 35mm", "焦距 / 35mm", "Focal / 35mm", "焦点 / 35mm", "초점 / 35mm", "Brennw. / 35mm", "Focale / 35mm", "Focal / 35mm", "Фокус / 35мм", "Focal / 35mm",
                "Focale / 35mm", "Tiêu cự / 35mm", "البعد / 35مم", "ทางยาวโฟกัส", "Fokal / 35mm", "Odak / 35mm", "Ognisk. / 35mm", "Brandp. / 35mm", "Фокус / 35мм", "फोकल / 35mm",
            ]),
            "k_aperture" => self.pick([
                "光圈 / 最大光圈", "光圈 / 最大光圈", "Aperture / Max", "絞り / 開放", "조리개 / 최대", "Blende / Max", "Ouvert. / Max", "Apert. / Máx", "Диафрагма", "Abertura / Máx",
                "Diafr. / Max", "Khẩu độ / Tối đa", "الفتحة / أقصى", "รูรับแสง", "Bukaan / Maks", "Diyafram / Maks", "Przysłona", "Diafragma", "Діафрагма", "अपर्चर / मैक्स",
            ]),
            "k_shutter" => self.pick([
                "快门 / 曝光补偿", "快門 / 曝光補償", "Shutter / EV", "シャッター / EV", "셔터 / EV", "Zeit / EV", "Vitesse / EV", "Obtur. / EV", "Выдержка / EV", "Obtur. / EV",
                "Tempo / EV", "Tốc độ / EV", "الغالق / EV", "ชัตเตอร์ / EV", "Rana / EV", "Enstantane / EV", "Migawka / EV", "Sluiter / EV", "Витримка / EV", "शटर / EV",
            ]),
            "k_iso" => self.pick([
                "ISO 感光度", "ISO 感光度", "ISO", "ISO感度", "ISO 감도", "ISO", "ISO", "ISO", "ISO", "ISO",
                "ISO", "ISO", "ISO", "ISO", "ISO", "ISO", "ISO", "ISO", "ISO", "ISO",
            ]),
            "k_program" => self.pick([
                "曝光程序 / 模式", "曝光程式 / 模式", "Program / Mode", "露出モード", "노출 프로그램", "Programm", "Programme", "Programa", "Программа", "Programa",
                "Programma", "Chế độ chụp", "برنامج التعريض", "โหมดแสง", "Program / Mode", "Program / Mod", "Program", "Programma", "Програма", "प्रोग्राम / मोड",
            ]),
            "k_meter" => self.pick([
                "测光 / 白平衡", "測光 / 白平衡", "Meter / WB", "測光 / WB", "측광 / WB", "Messung / WB", "Mesure / BdB", "Medición / WB", "Замер / ББ", "Medição / WB",
                "Espos. / WB", "Đo sáng / WB", "القياس / WB", "วัดแสง / WB", "Meter / WB", "Ölçüm / WB", "Pomiar / WB", "Meting / WB", "Замір / ББ", "मीटर / WB",
            ]),
            "k_flash" => self.pick([
                "闪光灯", "閃光燈", "Flash", "フラッシュ", "플래시", "Blitz", "Flash", "Flash", "Вспышка", "Flash",
                "Flash", "Đèn flash", "الفلاش", "แฟลช", "Lampu Kilat", "Flaş", "Lampa błysk.", "Flitser", "Спалах", "फ़्लैश",
            ]),
            "k_scene" => self.pick([
                "场景 / 方向", "場景 / 方向", "Scene / Orient", "シーン / 向き", "장면 / 방향", "Szene / Ausr.", "Scène / Orient.", "Escena / Orient.", "Сцена / Ориент.", "Cena / Orient.",
                "Scena / Orient.", "Cảnh / Hướng", "المشهد / الاتجاه", "ฉาก / ทิศทาง", "Adegan / Arah", "Sahne / Yön", "Scena / Orient.", "Scène / Oriënt.", "Сцена / Орієнт.", "दृश्य / दिशा",
            ]),
            "k_con_sat" => self.pick([
                "对比/饱和/锐度", "對比/飽和/銳度", "Con/Sat/Sharp", "コントラスト等", "대비/채도/선명", "Kon/Sät/Schärfe", "Con/Sat/Netteté", "Con/Sat/Nitidez", "Конт/Нас/Резк", "Con/Sat/Nitidez",
                "Con/Sat/Nitid.", "Tương phản/Nét", "تباين/تشبع/حدة", "คอนทราสต์/คมชัด", "Kon/Sat/Tajam", "Kon/Doy/Keskin", "Kon/Nas/Ostrość", "Con/Verz/Scherp", "Конт/Нас/Різк", "कॉन्ट/सैट/शार्प",
            ]),
            "k_date" => self.pick([
                "拍摄时间", "拍攝時間", "Date Taken", "撮影日時", "촬영 일시", "Aufnahmedatum", "Date de prise", "Fecha de toma", "Дата съёмки", "Data da foto",
                "Data scatto", "Ngày chụp", "تاريخ الالتقاط", "วันที่ถ่าย", "Tanggal Foto", "Çekim Tarihi", "Data zdjęcia", "Opnamedatum", "Дата зйомки", "फ़ोटो तिथि",
            ]),
            "k_software" => self.pick([
                "处理软件", "處理軟體", "Software", "ソフトウェア", "소프트웨어", "Software", "Logiciel", "Software", "ПО", "Software",
                "Software", "Phần mềm", "البرنامج", "ซอฟต์แวร์", "Perangkat Lunak", "Yazılım", "Oprogram.", "Software", "ПЗ", "सॉफ़्टवेयर",
            ]),
            "k_serial" => self.pick([
                "机身序列号", "機身序號", "Body Serial", "シリアル番号", "일련 번호", "Seriennummer", "N° de série", "N.º de serie", "Серийный №", "N.º de série",
                "N. di serie", "Số sê-ri", "الرقم التسلسلي", "หมายเลขเครื่อง", "Nomor Seri", "Seri No", "Nr seryjny", "Serienummer", "Серійний №", "सीरियल नंबर",
            ]),
            "k_ai_meta" => self.pick([
                "AI 生成参数", "AI 生成參數", "AI Metadata", "AI 生成情報", "AI 생성 정보", "AI-Metadaten", "Métadonnées IA", "Metadatos IA", "AI-метаданные", "Metadados IA",
                "Metadati IA", "Thông số AI", "بيانات AI", "ข้อมูล AI", "Metadata AI", "YZ Meta Verisi", "Metadane AI", "AI-metadata", "AI-метадані", "AI मेटाडेटा",
            ]),
            // ── Video / 3D / Doc Inspector Keys ──
            "k_v_fmt" => self.pick([
                "视频格式", "影片格式", "Container", "動画形式", "비디오 형식", "Container", "Conteneur", "Contenedor", "Контейнер", "Contêiner",
                "Contenitore", "Định dạng video", "تنسيق الفيديو", "รูปแบบวิดีโอ", "Format Video", "Video Biçimi", "Kontener", "Container", "Контейнер", "वीडियो प्रारूप",
            ]),
            "k_v_dec" => self.pick([
                "解码管线", "解碼管線", "Decoder", "デコーダー", "디코더", "Decoder", "Décodeur", "Decodificador", "Декодер", "Decodificador",
                "Decoder", "Bộ giải mã", "وحدة فك الترميز", "ตัวถอดรหัส", "Dekoder", "Çözücü", "Dekoder", "Decoder", "Декодер", "डिकोडर",
            ]),
            "k_v_res" => self.pick([
                "分辨率 / 画幅", "解析度 / 畫幅", "Resolution", "解像度", "해상도", "Auflösung", "Résolution", "Resolución", "Разрешение", "Resolução",
                "Risoluzione", "Độ phân giải", "الدقة", "ความละเอียด", "Resolusi", "Çözünürlük", "Rozdzielczość", "Resolutie", "Роздільність", "रिज़ॉल्यूशन",
            ]),
            "k_v_fps" => self.pick([
                "帧率 (FPS)", "影格率 (FPS)", "Frame Rate", "フレームレート", "프레임률", "Bildrate", "Fréquence", "Fotogramas", "Частота кадров", "Taxa quadros",
                "Framerate", "Tốc độ khung", "معدل الإطارات", "เฟรมเรต", "Frame Rate", "Kare Hızı", "Klatki/s", "Framerate", "Частота кадрів", "फ्रेम रेट",
            ]),
            "k_v_dur" => self.pick([
                "总时长", "總時長", "Duration", "再生時間", "재생 시간", "Dauer", "Durée", "Duración", "Длительность", "Duração",
                "Durata", "Thời lượng", "المدة", "ความยาว", "Durasi", "Süre", "Czas trwania", "Duur", "Тривалість", "अवधि",
            ]),
            "k_v_dr" => self.pick([
                "动态范围", "動態範圍", "Dynamic Range", "ダイナミック範囲", "다이내믹 레인지", "Dynamikumfang", "Plage dyn.", "Rango dinámico", "Динам. диапазон", "Faixa dinâmica",
                "Gamma dinamica", "Dải tương phản", "النطاق الديناميكي", "ช่วงไดนามิก", "Rentang Dinamis", "Dinamik Aralık", "Zakres dynam.", "Dynam. bereik", "Динам. діапазон", "डायनामिक रेंज",
            ]),
            "k_v_size" => self.pick([
                "文件大小", "檔案大小", "File Size", "ファイルサイズ", "파일 크기", "Dateigröße", "Taille", "Tamaño", "Размер файла", "Tam. arquivo",
                "Dim. file", "Dung lượng", "حجم الملف", "ขนาดไฟล์", "Ukuran File", "Dosya Boyutu", "Rozmiar pliku", "Bestandsgrootte", "Розмір файлу", "फ़ाइल आकार",
            ]),
            "k_v_state" => self.pick([
                "播放状态", "播放狀態", "Playback", "再生状態", "재생 상태", "Wiedergabe", "Lecture", "Reproducción", "Воспроизв.", "Reprodução",
                "Riproduzione", "Trạng thái", "حالة التشغيل", "สถานะเล่น", "Pemutaran", "Oynatma", "Odtwarzanie", "Afspelen", "Відтворення", "प्लेबैक",
            ]),
            "v_playing" => self.pick([
                "播放中", "播放中", "Playing", "再生中", "재생 중", "Läuft", "Lecture", "Reproduciendo", "Играет", "Reproduzindo",
                "In riprod.", "Đang phát", "قيد التشغيل", "กำลังเล่น", "Memutar", "Oynatılıyor", "Odtwarzanie", "Speelt af", "Відтворюється", "चल रहा है",
            ]),
            "v_paused" => self.pick([
                "已暂停", "已暫停", "Paused", "一時停止", "일시정지", "Pausiert", "En pause", "Pausado", "На паузе", "Pausado",
                "In pausa", "Tạm dừng", "متوقف مؤقتاً", "หยุดชั่วคราว", "Dijeda", "Duraklatıldı", "Wstrzymano", "Gepauzeerd", "На паузі", "रुका हुआ",
            ]),
            "k_3d_tris" => self.pick([
                "三角面片", "三角面片", "Triangles", "ポリゴン数", "삼각형 수", "Dreiecke", "Triangles", "Triángulos", "Треугольники", "Triângulos",
                "Triangoli", "Tam giác", "المثلثات", "สามเหลี่ยม", "Segitiga", "Üçgenler", "Trójkąty", "Driehoeken", "Трикутники", "त्रिभुज",
            ]),
            "k_3d_rend" => self.pick([
                "渲染管线", "渲染管線", "Renderer", "レンダラー", "렌더러", "Renderer", "Moteur rendu", "Renderizador", "Рендерер", "Renderizador",
                "Renderer", "Trình kết xuất", "محرك العرض", "ตัวเรนเดอร์", "Perender", "İşleyici", "Renderer", "Renderer", "Рендерер", "रेंडरर",
            ]),
            "k_3d_vp" => self.pick([
                "视口分辨率", "視埠解析度", "Viewport", "ビューポート", "뷰포트", "Viewport", "Fenêtre 3D", "Visor", "Область просм.", "Viewport",
                "Viewport", "Khung nhìn", "منفذ العرض", "ช่องมองภาพ", "Viewport", "Görünüm", "Widok", "Viewport", "Область", "व्यूपोर्ट",
            ]),
            "k_3d_wire" => self.pick([
                "线框模式", "線框模式", "Wireframe", "ワイヤーフレーム", "와이어프레임", "Drahtgitter", "Fil de fer", "Alambre", "Каркас", "Arame",
                "Wireframe", "Khung dây", "إطار سلكي", "โครงลวด", "Wireframe", "Tel Kafes", "Siatka", "Draadmodel", "Каркас", "वायरफ्रेम",
            ]),
            "k_3d_spin" => self.pick([
                "自动旋转", "自動旋轉", "Auto-Spin", "自動回転", "자동 회전", "Auto-Drehen", "Rotation auto", "Giro auto", "Автовращение", "Giro auto",
                "Rotaz. auto", "Tự động xoay", "تدوير تلقائي", "หมุนอัตโนมัติ", "Putar Otomatis", "Oto Döndür", "Autoobrót", "Auto-draaien", "Автообертання", "ऑटो-स्पिन",
            ]),
            "k_doc_eng" => self.pick([
                "矢量引擎", "向量引擎", "Engine", "ベクターエンジン", "벡터 엔진", "Vektor-Engine", "Moteur vecteur", "Motor vectorial", "Вектор. движок", "Motor vetorial",
                "Motore vett.", "Nhân vector", "محرك المتجهات", "เอนจินเวกเตอร์", "Mesin Vektor", "Vektör Motoru", "Silnik wektor.", "Vectorengine", "Вектор. рушій", "वेक्टर इंजन",
            ]),
            "k_doc_pages" => self.pick([
                "页码", "頁碼", "Pages", "ページ", "페이지", "Seiten", "Pages", "Páginas", "Страницы", "Páginas",
                "Pagine", "Trang", "الصفحات", "หน้า", "Halaman", "Sayfalar", "Strony", "Pagina's", "Сторінки", "पृष्ठ",
            ]),
            "k_doc_canvas" => self.pick([
                "基准画布", "基準畫布", "Canvas", "キャンバス", "캔버스", "Leinwand", "Canevas", "Lienzo", "Холст", "Tela",
                "Tela", "Khung vẽ", "لوحة الرسم", "ผืนผ้าใบ", "Kanvas", "Tuval", "Płótno", "Canvas", "Полотно", "कैनवास",
            ]),
            "k_doc_zoom" => self.pick([
                "缩放精度", "縮放精度", "Zoom Fidelity", "拡大精度", "확대 정밀도", "Zoom-Treue", "Fidélité zoom", "Fidelidad zoom", "Точность зума", "Fidelidade zoom",
                "Fedeltà zoom", "Độ nét thu phóng", "دقة التكبير", "ความคมชัดซูม", "Presisi Zoom", "Yakınlaştırma", "Jakość powiększ.", "Zoomkwaliteit", "Точність зуму", "ज़ूम गुणवत्ता",
            ]),
            // ── Panorama / Filmstrip / Navigation / Context Menu / Video Bar / 3D / PDF ──
            "nav_title" => self.pick([
                "导航窗", "導覽窗", "Navigator", "ナビゲーター", "내비게이터", "Navigator", "Navigateur", "Navegador", "Навигатор", "Navegador",
                "Navigatore", "Điều hướng", "الملاح", "หน้าต่างนำทาง", "Navigator", "Gezgin", "Nawigator", "Navigator", "Навігатор", "नेविगेटर",
            ]),
            "pano_sphere" => self.pick([
                "球面视角", "球面視角", "Sphere View", "球面ビュー", "구면 보기", "Kugelansicht", "Vue sphère", "Vista esférica", "Сфера 360°", "Vista esfera",
                "Vista sfera", "Góc nhìn cầu", "منظور كروي", "มุมมองทรงกลม", "Tampilan Bola", "Küre Görünümü", "Widok sfery", "Bolweergave", "Сфера 360°", "गोला दृश्य",
            ]),
            "pano_planet" => self.pick([
                "小行星", "小行星", "Little Planet", "リトルプラネット", "리틀 플래닛", "Kleiner Planet", "Petite planète", "Pequeño planeta", "Малая планета", "Pequeno planeta",
                "Piccolo pianeta", "Hành tinh nhỏ", "كوكب صغير", "ดาวเคราะห์น้อย", "Planet Kecil", "Küçük Gezegen", "Mała planeta", "Kleine planeet", "Мала планета", "छोटा ग्रह",
            ]),
            "pano_crystal" => self.pick([
                "水晶球", "水晶球", "Crystal Ball", "水晶玉", "수정구", "Kristallkugel", "Boule de cristal", "Bola de cristal", "Хрустальный шар", "Bola de cristal",
                "Sfera di cristallo", "Quả cầu pha lê", "كرة بلورية", "ลูกแก้วคริสตัล", "Bola Kristal", "Kristal Küre", "Kryształowa kula", "Kristallen bol", "Кришталева куля", "क्रिस्टल बॉल",
            ]),
            "pano_fisheye" => self.pick([
                "鱼眼广角", "魚眼廣角", "Fisheye", "魚眼広角", "어안 광각", "Fischauge", "Fisheye", "Ojo de pez", "Рыбий глаз", "Olho de peixe",
                "Fisheye", "Mắt cá", "عين السمكة", "เลนส์ตาปลา", "Fisheye", "Balıkgözü", "Rybie oko", "Fisheye", "Риб'яче око", "फ़िशआई",
            ]),
            "pano_exit" => self.pick([
                "退出全景", "退出全景", "Exit Pano", "パノラマ終了", "파노라마 종료", "Pano beenden", "Quitter Pano", "Salir de Pano", "Выход 360°", "Sair Pano",
                "Esci Pano", "Thoát 360°", "خروج بانوراما", "ออกพาโนรามา", "Keluar Pano", "Panodan Çık", "Wyjdź 360°", "Sluit Pano", "Вихід 360°", "पैनो बंद करें",
            ]),
            "pano_speed" => self.pick([
                "速度", "速度", "Speed", "速度", "속도", "Tempo", "Vitesse", "Veloc.", "Скор.", "Veloc.",
                "Veloc.", "Tốc độ", "السرعة", "ความเร็ว", "Kecep.", "Hız", "Prędk.", "Snelh.", "Швидк.", "गति",
            ]),
            "pano_collapse" => self.pick([
                "收起面板", "收起面板", "Hide HUD", "パネル収納", "패널 숨기기", "Ausblenden", "Masquer", "Ocultar", "Скрыть", "Ocultar",
                "Nascondi", "Thu gọn", "إخفاء", "ซ่อนแผง", "Sembunyikan", "Gizle", "Ukryj", "Verberg", "Сховати", "छिपाएं",
            ]),
            "strip_empty" => self.pick([
                "缩略图胶片条已就绪 · 拖入文件/文件夹或按 Ctrl+O 打开（拖动顶栏可调整高度）",
                "縮圖膠片條已就緒 · 拖入檔案/資料夾或按 Ctrl+O 開啟（拖動頂欄可調整高度）",
                "Filmstrip ready · Drop files/folders or press Ctrl+O (drag top bar to resize)",
                "フィルムストリップ準備完了 · ファイルをドロップまたは Ctrl+O で開く",
                "필름스트립 준비됨 · 파일/폴더를 드롭하거나 Ctrl+O로 열기",
                "Filmstreifen bereit · Dateien ablegen oder Strg+O drücken",
                "Pellicule prête · Déposez des fichiers ou appuyez sur Ctrl+O",
                "Tira lista · Arrastre archivos o pulse Ctrl+O para abrir",
                "Лента готова · Перетащите файлы или нажмите Ctrl+O",
                "Tira pronta · Arraste arquivos ou pressione Ctrl+O",
                "Pellicola pronta · Trascina file o premi Ctrl+O",
                "Dải ảnh sẵn sàng · Kéo thả tệp hoặc nhấn Ctrl+O",
                "شريط الصور جاهز · اسحب الملفات أو اضغط Ctrl+O للفتح",
                "แถบฟิล์มพร้อมแล้ว · ลากไฟล์มาวางหรือกด Ctrl+O เพื่อเปิด",
                "Filmstrip siap · Seret file/folder atau tekan Ctrl+O",
                "Film şeridi hazır · Dosya bırakın veya Ctrl+O'ya basın",
                "Pasek gotowy · Upuść pliki lub naciśnij Ctrl+O",
                "Filmstrip gereed · Sleep bestanden of druk op Ctrl+O",
                "Стрічка готова · Перетягніть файли або натисніть Ctrl+O",
                "फ़िल्मस्ट्रिप तैयार · फ़ाइलें छोड़ें या Ctrl+O दबाएं",
            ]),
            "empty_hint" => self.pick([
                "拖入任意图片 / RAW / 视频 / PDF / 3D 模型，或按 Ctrl+O 打开",
                "拖入任意圖片 / RAW / 影片 / PDF / 3D 模型，或按 Ctrl+O 開啟",
                "Drop any Image / RAW / Video / PDF / 3D Model, or press Ctrl+O to open",
                "画像 / RAW / 動画 / PDF / 3D をドロップ、または Ctrl+O で開く",
                "이미지 / RAW / 비디오 / PDF / 3D 모델을 드롭하거나 Ctrl+O로 열기",
                "Bild / RAW / Video / PDF / 3D ablegen oder Strg+O drücken",
                "Déposez Image / RAW / Vidéo / PDF / 3D ou appuyez sur Ctrl+O",
                "Suelte Imagen / RAW / Vídeo / PDF / 3D o pulse Ctrl+O",
                "Перетащите фото / RAW / видео / PDF / 3D или нажмите Ctrl+O",
                "Solte Imagem / RAW / Vídeo / PDF / 3D ou pressione Ctrl+O",
                "Trascina Immagine / RAW / Video / PDF / 3D o premi Ctrl+O",
                "Thả Ảnh / RAW / Video / PDF / 3D hoặc nhấn Ctrl+O để mở",
                "اسحب صورة / RAW / فيديو / PDF / 3D أو اضغط Ctrl+O للفتح",
                "วางรูปภาพ / RAW / วิดีโอ / PDF / 3D หรือกด Ctrl+O เพื่อเปิด",
                "Seret Gambar / RAW / Video / PDF / 3D atau tekan Ctrl+O",
                "Görsel / RAW / Video / PDF / 3D bırakın veya Ctrl+O'ya basın",
                "Upuść obraz / RAW / wideo / PDF / 3D lub naciśnij Ctrl+O",
                "Sleep Afbeelding / RAW / Video / PDF / 3D of druk op Ctrl+O",
                "Перетягніть фото / RAW / відео / PDF / 3D або натисніть Ctrl+O",
                "कोई भी इमेज / RAW / वीडियो / PDF / 3D छोड़ें या Ctrl+O दबाएं",
            ]),
            // ── Context Menu & Modes (Video / 3D / PDF) ──
            "ctx_reveal" => self.pick([
                "在文件夹中显示", "在資料夾中顯示", "Reveal in Folder", "フォルダで表示", "폴더에서 보기",
                "Im Ordner zeigen", "Afficher dans le dossier", "Mostrar en carpeta", "Показать в папке", "Mostrar na pasta",
                "Mostra nella cartella", "Hiển thị trong thư mục", "إظهار في المجلد", "แสดงในโฟลเดอร์", "Tampilkan di Folder",
                "Klasörde Göster", "Pokaż w folderze", "Toon in map", "Показати в папці", "फ़ोल्डर में दिखाएं",
            ]),
            "ctx_copy_path" => self.pick([
                "复制文件路径", "複製檔案路徑", "Copy File Path", "パスをコピー", "파일 경로 복사",
                "Pfad kopieren", "Copier le chemin", "Copiar ruta", "Копировать путь", "Copiar caminho",
                "Copia percorso", "Sao chép đường dẫn", "نسخ مسار الملف", "คัดลอกเส้นทาง", "Salin Lokasi File",
                "Dosya Yolunu Kopyala", "Kopiuj ścieżkę", "Kopieer pad", "Копіювати шлях", "फ़ाइल पथ कॉपी करें",
            ]),
            "ctx_fit" => self.pick([
                "适合窗口 (F)", "符合視窗 (F)", "Fit Window (F)", "画面に合わせる (F)", "창에 맞춤 (F)",
                "Einpassen (F)", "Ajuster fenêtre (F)", "Ajustar ventana (F)", "Вписать в окно (F)", "Ajustar janela (F)",
                "Adatta finestra (F)", "Vừa khung (F)", "ملاءمة النافذة (F)", "พอดีหน้าต่าง (F)", "Pas Layar (F)",
                "Pencereye Sığdır (F)", "Dopasuj okno (F)", "Passend maken (F)", "Вписати у вікно (F)", "विंडो में फिट (F)",
            ]),
            "ctx_100" => self.pick([
                "100% 原始像素 (1:1)", "100% 原始像素 (1:1)", "100% Actual Pixels (1:1)", "100% 実寸 (1:1)", "100% 원본 픽셀 (1:1)",
                "100% Originalgröße (1:1)", "100% Pixels réels (1:1)", "100% Píxeles reales (1:1)", "100% Оригинал (1:1)", "100% Pixels reais (1:1)",
                "100% Pixel reali (1:1)", "100% Điểm ảnh gốc (1:1)", "100% بكسل أصلي (1:1)", "100% พิกเซลจริง (1:1)", "100% Piksel Asli (1:1)",
                "100% Gerçek Piksel (1:1)", "100% Oryginał (1:1)", "100% Ware grootte (1:1)", "100% Оригінал (1:1)", "100% वास्तविक पिक्सेल",
            ]),
            "ctx_rot_cw" => self.pick([
                "顺时针旋转 90° (R)", "順時針旋轉 90° (R)", "Rotate 90° CW (R)", "右へ 90° 回転 (R)", "시계방향 90° 회전 (R)",
                "90° rechts drehen (R)", "Pivoter 90° horaire (R)", "Girar 90° der. (R)", "Повернуть 90° (R)", "Girar 90° hor. (R)",
                "Ruota 90° orario (R)", "Xoay phải 90° (R)", "تدوير 90° يميناً (R)", "หมุนขวา 90° (R)", "Putar 90° Kanan (R)",
                "90° Saat Yönü (R)", "Obróć 90° w prawo (R)", "90° rechtsom (R)", "Повернути 90° (R)", "90° दाएं घुमाएं (R)",
            ]),
            "ctx_info" => self.pick([
                "完整图片详情", "完整圖片詳情", "Full Image Details", "詳細情報", "전체 이미지 정보",
                "Bilddetails", "Infos complètes", "Detalles completos", "Все параметры", "Detalhes completos",
                "Dettagli completi", "Chi tiết ảnh", "تفاصيل الصورة الكاملة", "รายละเอียดทั้งหมด", "Detail Lengkap",
                "Tam Görsel Ayrıntısı", "Pełne informacje", "Alle details", "Повна інформація", "पूर्ण छवि विवरण",
            ]),
            "ctx_remove" => self.pick([
                "从列表移除", "從列表移除", "Remove from List", "リストから削除", "목록에서 제거",
                "Aus Liste entfernen", "Retirer de la liste", "Quitar de la lista", "Удалить из списка", "Remover da lista",
                "Rimuovi dall'elenco", "Xóa khỏi danh sách", "إزالة من القائمة", "ลบออกจากรายการ", "Hapus dari Daftar",
                "Listeden Kaldır", "Usuń z listy", "Verwijder uit lijst", "Видалити зі списку", "सूची से हटाएं",
            ]),
            "ctx_clear" => self.pick([
                "清空所有", "清空所有", "Clear All", "すべてクリア", "모두 지우기",
                "Alle leeren", "Tout effacer", "Borrar todo", "Очистить всё", "Limpar tudo",
                "Cancella tutto", "Xóa tất cả", "مسح الكل", "ล้างทั้งหมด", "Hapus Semua",
                "Tümünü Temizle", "Wyczyść wszystko", "Alles wissen", "Очистити все", "सभी साफ़ करें",
            ]),
            "v_hide_strip" => self.pick([
                "▾ 收起胶片条", "▾ 收起膠片條", "▾ Hide Strip", "▾ 帯を隠す", "▾ 스트립 숨김",
                "▾ Ausblenden", "▾ Masquer", "▾ Ocultar tira", "▾ Скрыть ленту", "▾ Ocultar tira",
                "▾ Nascondi", "▾ Ẩn dải ảnh", "▾ إخفاء الشريط", "▾ ซ่อนแถบ", "▾ Sembunyi",
                "▾ Şeridi Gizle", "▾ Ukryj pasek", "▾ Verberg", "▾ Сховати", "▾ पट्टी छिपाएं",
            ]),
            "v_show_strip" => self.pick([
                "▴ 展开胶片条", "▴ 展開膠片條", "▴ Show Strip", "▴ 帯を表示", "▴ 스트립 표시",
                "▴ Einblenden", "▴ Afficher", "▴ Mostrar tira", "▴ Показать ленту", "▴ Mostrar tira",
                "▴ Mostra", "▴ Hiện dải ảnh", "▴ إظهار الشريط", "▴ แสดงแถบ", "▴ Tampilkan",
                "▴ Şeridi Göster", "▴ Pokaż pasek", "▴ Toon strip", "▴ Показати", "▴ पट्टी दिखाएं",
            ]),
            "v_snap" => self.pick([
                "导出帧", "匯出影格", "Snap", "静止画", "프레임", "Foto", "Capture", "Capturar", "Кадр", "Capturar",
                "Scatto", "Xuất khung", "لقطة", "จับภาพ", "Ekspor", "Kare Al", "Zrzut", "Frame", "Кадр", "फ़्रेम",
            ]),
            "v_hw" => self.pick([
                "硬解", "硬解", "HW", "HW", "HW", "HW", "HW", "HW", "Апп.", "HW",
                "HW", "HW", "عتاد", "HW", "HW", "HW", "HW", "HW", "Ап.", "HW",
            ]),
            "v_sw" => self.pick([
                "软解", "軟解", "SW", "SW", "SW", "SW", "SW", "SW", "Прог.", "SW",
                "SW", "SW", "برمجة", "SW", "SW", "SW", "SW", "SW", "ПЗ", "SW",
            ]),
            "m3d_front" => self.pick([
                "正视", "正視", "Front", "正面", "정면", "Vorne", "Face", "Frente", "Спереди", "Frente",
                "Fronte", "Trước", "أمام", "ด้านหน้า", "Depan", "Ön", "Przód", "Voor", "Спереду", "सामने",
            ]),
            "m3d_top" => self.pick([
                "俯视", "俯視", "Top", "上面", "상단", "Oben", "Dessus", "Arriba", "Сверху", "Topo",
                "Alto", "Trên", "أعلى", "ด้านบน", "Atas", "Üst", "Góra", "Boven", "Зверху", "ऊपर",
            ]),
            "m3d_side" => self.pick([
                "侧视", "側視", "Side", "側面", "측면", "Seite", "Côté", "Lado", "Сбоку", "Lado",
                "Lato", "Cạnh", "جانب", "ด้านข้าง", "Samping", "Yan", "Bok", "Zij", "Збоку", "बगल",
            ]),
            "m3d_iso" => self.pick([
                "等轴", "等軸", "Iso", "等角", "등각", "Iso", "Iso", "Iso", "Изо", "Iso",
                "Iso", "Iso", "متساوي", "ไอโซ", "Iso", "İzo", "Izo", "Iso", "Ізо", "आइसो",
            ]),
            "m3d_wire" => self.pick([
                "线框", "線框", "Wire", "線画", "선框", "Gitter", "Fil", "Malla", "Каркас", "Arame",
                "Wire", "Lưới", "سلكي", "โครง", "Kawat", "Kafes", "Siatka", "Draad", "Каркас", "तार",
            ]),
            "m3d_spin" => self.pick([
                "自转", "自轉", "Spin", "回転", "회전", "Drehen", "Pivot", "Girar", "Вращ.", "Girar",
                "Ruota", "Xoay", "دوران", "หมุน", "Putar", "Dön", "Obrót", "Draai", "Оберт.", "घूमना",
            ]),
            "m3d_reset" => self.pick([
                "重置", "重置", "Reset", "戻す", "초기화", "Reset", "RAZ", "Rest.", "Сброс", "Reset",
                "Reset", "Đặt lại", "إعادة", "รีเซ็ต", "Reset", "Sıfırla", "Reset", "Reset", "Скид.", "रीसेट",
            ]),
            "pdf_prev" => self.pick([
                "◀ 上页", "◀ 上頁", "◀ Prev", "◀ 前頁", "◀ 이전", "◀ Zurück", "◀ Préc.", "◀ Ant.", "◀ Пред.", "◀ Ant.",
                "◀ Prec.", "◀ Trước", "◀ السابق", "◀ ก่อน", "◀ Seb.", "◀ Önceki", "◀ Poprz.", "◀ Vorige", "◀ Попер.", "◀ पिछला",
            ]),
            "pdf_next" => self.pick([
                "下页 ▶", "下頁 ▶", "Next ▶", "次頁 ▶", "다음 ▶", "Weiter ▶", "Suiv. ▶", "Sig. ▶", "След. ▶", "Próx. ▶",
                "Succ. ▶", "Sau ▶", "التالي ▶", "ถัดไป ▶", "Ber. ▶", "Sonraki ▶", "Nast. ▶", "Volg. ▶", "Далі ▶", "अगला ▶",
            ]),
            // ── Dialogs (Image Info, F1 Shortcuts, About, OSS) ──
            "dlg_info_title" => self.pick([
                "图像信息 · 完整双栏参数", "圖像資訊 · 完整雙欄參數", "Image Information · Full Metadata", "画像情報 · 全メタデータ", "이미지 정보 · 전체 메타데이터",
                "Bildinformationen · Alle Metadaten", "Informations image · Métadonnées", "Información de imagen · Metadatos", "Сведения об изображении · EXIF", "Informações da imagem · Metadados",
                "Informazioni immagine · Metadati", "Thông tin ảnh · Đầy đủ tham số", "معلومات الصورة · البيانات الكاملة", "ข้อมูลภาพ · เมทาดาทาครบถ้วน", "Informasi Gambar · Metadata Lengkap",
                "Görsel Bilgisi · Tüm Meta Veriler", "Informacje o obrazie · Pełne dane", "Afbeeldingsinfo · Alle metadata", "Відомості про зображення · EXIF", "छवि जानकारी · पूर्ण मेटाडेटा",
            ]),
            "dlg_info_hint" => self.pick([
                "滚轮可查看更多 · 支持一键复制与导出", "滾輪可查看更多 · 支援一鍵複製與匯出", "Scroll to view all · Copy or Export .txt", "スクロールで全表示 · コピー/書き出し対応", "스크롤하여 모두 보기 · 복사/내보내기 지원",
                "Scrollen für alle · Kopieren oder .txt-Export", "Défiler pour tout voir · Copier ou exporter .txt", "Desplazar para ver todo · Copiar o exportar .txt", "Прокрутка · Копировать или сохранить .txt", "Role para ver tudo · Copiar ou exportar .txt",
                "Scorri per tutto · Copia o esporta .txt", "Cuộn để xem hết · Sao chép hoặc xuất .txt", "مرّر لعرض الكل · نسخ أو تصدير .txt", "เลื่อนเพื่อดูทั้งหมด · คัดลอกหรือส่งออก .txt", "Gulir untuk semua · Salin atau Ekspor .txt",
                "Tümünü gör · Kopyala veya .txt dışa aktar", "Przewiń wszystkie · Kopiuj lub eksportuj .txt", "Scroll voor alles · Kopieer of exporteer .txt", "Прокрутка · Копіювати або зберегти .txt", "सभी देखने हेतु स्क्रॉल करें · कॉपी या .txt निर्यात",
            ]),
            "btn_copy" => self.pick([
                "复制信息", "複製資訊", "Copy", "コピー", "복사", "Kopieren", "Copier", "Copiar", "Копировать", "Copiar",
                "Copia", "Sao chép", "نسخ", "คัดลอก", "Salin", "Kopyala", "Kopiuj", "Kopieer", "Копіювати", "कॉपी करें",
            ]),
            "btn_save_txt" => self.pick([
                "保存 .txt", "儲存 .txt", "Save .txt", ".txt 保存", ".txt 저장", ".txt speichern", "Enreg. .txt", "Guardar .txt", "Сохранить .txt", "Salvar .txt",
                "Salva .txt", "Lưu .txt", "حفظ .txt", "บันทึก .txt", "Simpan .txt", ".txt Kaydet", "Zapisz .txt", "Opslaan .txt", "Зберегти .txt", ".txt सहेजें",
            ]),
            "btn_close" => self.pick([
                "关闭", "關閉", "Close", "閉じる", "닫기", "Schließen", "Fermer", "Cerrar", "Закрыть", "Fechar",
                "Chiudi", "Đóng", "إغلاق", "ปิด", "Tutup", "Kapat", "Zamknij", "Sluiten", "Закрити", "बंद करें",
            ]),
            "btn_got_it" => self.pick([
                "知道了", "知道了", "Close", "閉じる", "확인", "Schließen", "Fermer", "Cerrar", "Закрыть", "Fechar",
                "Chiudi", "Đóng", "حسناً", "ปิด", "Tutup", "Kapat", "Zamknij", "Sluiten", "Закрити", "बंद करें",
            ]),
            "dlg_sc_title" => self.pick([
                "快捷键指南 · Windows / macOS (F1)", "快捷鍵指南 · Windows / macOS (F1)", "Keyboard Shortcuts · Win / macOS (F1)", "ショートカット一覧 · Win / macOS (F1)", "단축키 안내 · Win / macOS (F1)",
                "Tastenkürzel · Win / macOS (F1)", "Raccourcis clavier · Win / macOS (F1)", "Atajos de teclado · Win / macOS (F1)", "Горячие клавиши · Win / macOS (F1)", "Atalhos de teclado · Win / macOS (F1)",
                "Scorciatoie tastiera · Win / macOS (F1)", "Hướng dẫn phím tắt · Win / macOS (F1)", "اختصارات لوحة المفاتيح · Win / macOS (F1)", "คู่มือแป้นลัด · Win / macOS (F1)", "Pintasan Keyboard · Win / macOS (F1)",
                "Klavye Kısayolları · Win / macOS (F1)", "Skróty klawiszowe · Win / macOS (F1)", "Sneltoetsen · Win / macOS (F1)", "Гарячі клавіші · Win / macOS (F1)", "कीबोर्ड शॉर्टकट · Win / macOS (F1)",
            ]),
            "sc_01" => self.pick([
                "上一张 / 下一张 / 首张 / 末张（视频逐帧）", "上一張 / 下一張 / 首張 / 末張（影片逐格）", "Prev / Next / First / Last (Video frame-step)", "前へ / 次へ / 先頭 / 末尾（動画コマ送り）", "이전 / 다음 / 처음 / 끝 (비디오 프레임)",
                "Zurück / Weiter / Erste / Letzte (Video-Frame)", "Préc. / Suiv. / Premier / Dernier (image vidéo)", "Anterior / Siguiente / Primero / Último (vídeo)", "Пред. / След. / Первый / Последний (покадрово)", "Anterior / Próximo / Primeiro / Último (vídeo)",
                "Prec. / Succ. / Primo / Ultimo (fotogramma)", "Trước / Sau / Đầu / Cuối (từng khung video)", "السابق / التالي / الأول / الأخير (إطار الفيديو)", "ก่อนหน้า / ถัดไป / แรก / สุดท้าย (ทีละเฟรม)", "Sebelumnya / Berikutnya / Awal / Akhir (Video)",
                "Önceki / Sonraki / İlk / Son (Video kare)", "Poprz. / Nast. / Pierwszy / Ostatni (klatka)", "Vorige / Volgende / Eerste / Laatste (video)", "Попер. / Далі / Перший / Останній (покадрово)", "पिछला / अगला / पहला / अंतिम (वीडियो फ्रेम)",
            ]),
            "sc_02" => self.pick([
                "以鼠标为中心 LR 渐进无损缩放", "以滑鼠為中心 LR 漸進無損縮放", "Cursor-anchored LR smooth lossless zoom", "カーソル基準の滑らかな無劣化ズーム", "커서 중심 부드러운 무손실 확대/축소",
                "Mauszentrierter verlustfreier Zoom", "Zoom sans perte centré sur le curseur", "Zoom fluido sin pérdida en el cursor", "Плавный зум без потерь от курсора", "Zoom suave sem perdas no cursor",
                "Zoom fluido senza perdita sul cursore", "Thu phóng mượt không nén tại con trỏ", "تكبير سلس بدون فقدان حول المؤشر", "ซูมลื่นไหลไม่เสียคุณภาพตามเมาส์", "Zoom halus lossless mengikuti kursor",
                "İmleç odaklı kayıpsız akıcı yakınlaştırma", "Płynny bezstratny zoom w punkcie kursora", "Vloeiende verliesvrije zoom bij cursor", "Плавний зум без втрат від курсора", "कर्सर-केंद्रित सहज लॉसलेस ज़ूम",
            ]),
            "sc_03" => self.pick([
                "平移画布 / 拖拽全景球体 / 旋转 3D 模型", "平移畫布 / 拖曳全景球體 / 旋轉 3D 模型", "Pan canvas / Orbit panorama / Rotate 3D", "キャンバス移動 / パノラマ視点 / 3D 回転", "캔버스 이동 / 파노라마 회전 / 3D 회전",
                "Verschieben / Panorama drehen / 3D rotieren", "Déplacer / Orbite panorama / Rotation 3D", "Desplazar / Orbitar panorama / Rotar 3D", "Панорамирование / Сфера 360° / Вращение 3D", "Mover tela / Orbitar panorama / Girar 3D",
                "Sposta tela / Orbita panorama / Ruota 3D", "Kéo ảnh / Xoay toàn cảnh / Xoay mô hình 3D", "تحريك اللوحة / تدوير البانوراما / تدوير 3D", "เลื่อนภาพ / หมุนพาโนรามา / หมุนโมเดล 3D", "Geser kanvas / Putar panorama / Putar 3D",
                "Kaydır / Panorama döndür / 3D çevir", "Przesuwanie / Panorama 360° / Obrót 3D", "Verplaatsen / Panorama draaien / 3D roteren", "Панорамування / Сфера 360° / Обертання 3D", "कैनवास पैन / पैनोरमा / 3D घुमाएं",
            ]),
            "sc_04" => self.pick([
                "LR 适合窗口 ↔ 记忆缩放倍率切换", "LR 符合視窗 ↔ 記憶縮放倍率切換", "Toggle LR Fit Window ↔ remembered %", "画面フィット ↔ 記憶倍率の切替", "창 맞춤 ↔ 기억된 배율 전환",
                "Einpassen ↔ gespeicherter Zoom", "Ajuster ↔ zoom mémorisé", "Ajustar ↔ porcentaje recordado", "Вписать ↔ запомненный масштаб", "Ajustar ↔ zoom memorizado",
                "Adatta ↔ zoom memorizzato", "Chuyển vừa khung ↔ tỉ lệ đã nhớ", "تبديل ملاءمة النافذة ↔ النسبة المحفوظة", "สลับพอดีหน้าต่าง ↔ อัตราซูมที่จำไว้", "Ganti Pas Layar ↔ persentase tersimpan",
                "Sığdır ↔ hatırlanan % geçişi", "Dopasuj ↔ zapamiętane powiększenie", "Passend ↔ onthouden zoompercentage", "Вписати ↔ збережений масштаб", "फिट विंडो ↔ सहेजा गया % बदलें",
            ]),
            "sc_05" => self.pick([
                "适合窗口 (Fit) / 1:1 (100% 无损像素)", "符合視窗 (Fit) / 1:1 (100% 無損像素)", "Fit Window / 1:1 (100% Lossless Pixels)", "全体表示 / 1:1 (100% 等倍ピクセル)", "창 맞춤 / 1:1 (100% 원본 픽셀)",
                "Einpassen / 1:1 (100% Originalpixel)", "Ajuster / 1:1 (100% pixels réels)", "Ajustar / 1:1 (100% píxeles reales)", "Вписать / 1:1 (100% оригинал)", "Ajustar / 1:1 (100% pixels reais)",
                "Adatta / 1:1 (100% pixel reali)", "Vừa khung / 1:1 (100% điểm ảnh gốc)", "ملاءمة النافذة / 1:1 (100% بكسل أصلي)", "พอดีหน้าต่าง / 1:1 (100% พิกเซลจริง)", "Pas Layar / 1:1 (100% Piksel Asli)",
                "Sığdır / 1:1 (100% Kayıpsız Piksel)", "Dopasuj / 1:1 (100% oryginał)", "Passend / 1:1 (100% ware grootte)", "Вписати / 1:1 (100% оригінал)", "फ़िट विंडो / 1:1 (100% लॉसलेस)",
            ]),
            "sc_06" => self.pick([
                "快速星级打分（1–5 星，按 0 消除星级）", "快速星級評分（1–5 星，按 0 清除星級）", "Star rating 1–5 (press 0 to clear stars)", "星評価 1〜5（0 で評価クリア）", "별점 평가 1–5 (0으로 별점 해제)",
                "Sternebewertung 1–5 (0 zum Löschen)", "Note 1–5 étoiles (0 pour effacer)", "Calificación 1–5 (0 para borrar)", "Рейтинг 1–5 звёзд (0 — сбросить)", "Avaliação 1–5 estrelas (0 limpa)",
                "Valutazione 1–5 stelle (0 azzera)", "Chấm điểm 1–5 sao (nhấn 0 để xóa)", "تقييم 1–5 نجوم (اضغط 0 للمسح)", "ให้คะแนน 1–5 ดาว (กด 0 เพื่อล้าง)", "Peringkat 1–5 bintang (0 hapus)",
                "1–5 yıldız puanlama (0 temizler)", "Ocena 1–5 gwiazdek (0 czyści)", "Sterren 1–5 (0 om te wissen)", "Рейтинг 1–5 зірок (0 — скинути)", "स्टार रेटिंग 1–5 (हटाने हेतु 0)",
            ]),
            "sc_07" => self.pick([
                "顺时针 / 逆时针旋转 90° / 水平 / 垂直翻转", "順時針 / 逆時針旋轉 90° / 水平 / 垂直翻轉", "Rotate CW / CCW 90° / Flip H / Flip V", "右/左 90° 回転 / 左右・上下反転", "시계/반시계 90° 회전 / 좌우·상하 반전",
                "90° rechts/links drehen / Spiegeln H/V", "Pivoter ±90° / Retourner H / V", "Girar ±90° / Voltear H / V", "Поворот ±90° / Отражение Г / В", "Girar ±90° / Espelhar H / V",
                "Ruota ±90° / Rifletti O / V", "Xoay ±90° / Lật ngang / Lật dọc", "تدوير ±90° / قلب أفقي / عمودي", "หมุน ±90° / พลิกแนวนอน / แนวตั้ง", "Putar ±90° / Balik H / V",
                "±90° Döndür / Yatay / Dikey Çevir", "Obrót ±90° / Odbicie H / V", "Draai ±90° / Spiegel H / V", "Поворот ±90° / Віддзерк. Г / В", "±90° घुमाएं / क्षैतिज / ऊर्ध्वाधर पलटें",
            ]),
            "sc_08" => self.pick([
                "切换右侧信息栏 / 底部缩略图栏 / 全景模式", "切換右側資訊欄 / 底部縮圖欄 / 全景模式", "Toggle Inspector / Filmstrip / Panorama", "インスペクタ / 帯 / パノラマ切替", "인스펙터 / 썸네일 / 파노라마 전환",
                "Inspektor / Filmstreifen / Panorama", "Inspecteur / Pellicule / Panorama", "Inspector / Tira / Panorama", "Инспектор / Лента / Панорама", "Inspetor / Tira / Panorama",
                "Ispettore / Pellicola / Panorama", "Bật/tắt Thông số / Dải ảnh / Toàn cảnh", "تبديل الفاحص / الشريط / البانوراما", "สลับแผงข้อมูล / แถบฟิล์ม / พาโนรามา", "Tampilkan Inspektor / Strip / Panorama",
                "Denetçi / Şerit / Panorama geçişi", "Inspektor / Pasek / Panorama", "Inspecteur / Filmstrip / Panorama", "Інспектор / Стрічка / Панорама", "इंस्पेक्टर / थंबनेल / पैनोरमा टॉगल",
            ]),
            "sc_09" => self.pick([
                "视频播放或暂停 / 静音切换（不自动播放）", "影片播放或暫停 / 靜音切換（不自動播放）", "Video Play/Pause / Mute (paused on load)", "動画再生・一時停止 / ミュート切替", "비디오 재생·일시정지 / 음소거 전환",
                "Video Wiedergabe/Pause / Stumm", "Vidéo Lecture/Pause / Muet", "Vídeo Reproducir/Pausar / Silenciar", "Видео Пауза/Старт / Без звука", "Vídeo Reproduzir/Pausar / Mudo",
                "Video Play/Pausa / Muto", "Phát/Tạm dừng video / Tắt tiếng", "تشغيل/إيقاف الفيديو / كتم الصوت", "เล่น/หยุดวิดีโอ / ปิดเสียง", "Putar/Jeda Video / Bisu",
                "Video Oynat/Duraklat / Sessiz", "Wideo Odtwórz/Pauza / Wycisz", "Video Afspelen/Pauze / Dempen", "Відео Пауза/Старт / Без звуку", "वीडियो चलाएं/रोकें / म्यूट",
            ]),
            "sc_10" => self.pick([
                "PDF / AI 多页文档上一页 / 下一页", "PDF / AI 多頁文件上一頁 / 下一頁", "PDF / AI Previous / Next page", "PDF / AI 前ページ / 次ページ", "PDF / AI 이전 / 다음 페이지",
                "PDF / AI Vorherige / Nächste Seite", "PDF / AI Page précédente / suivante", "PDF / AI Página anterior / siguiente", "PDF / AI Пред. / След. страница", "PDF / AI Página anterior / próxima",
                "PDF / AI Pagina prec. / succ.", "PDF / AI Trang trước / Trang sau", "PDF / AI الصفحة السابقة / التالية", "PDF / AI หน้าก่อน / หน้าถัดไป", "PDF / AI Halaman Seb. / Ber.",
                "PDF / AI Önceki / Sonraki sayfa", "PDF / AI Poprzednia / Następna strona", "PDF / AI Vorige / Volgende pagina", "PDF / AI Попер. / Наст. сторінка", "PDF / AI पिछला / अगला पृष्ठ",
            ]),
            "sc_11" => self.pick([
                "从缩略图列表移除当前项 / 撤销移除", "從縮圖列表移除目前項目 / 復原移除", "Remove from filmstrip / Undo remove", "リストから除外 / 元に戻す", "목록에서 제거 / 실행 취소",
                "Aus Liste entfernen / Rückgängig", "Retirer de la liste / Annuler", "Quitar de la lista / Deshacer", "Удалить из ленты / Отменить", "Remover da tira / Desfazer",
                "Rimuovi da pellicola / Annulla", "Xóa khỏi danh sách / Hoàn tác", "إزالة من الشريط / تراجع", "ลบออกจากแถบ / เลิกทำ", "Hapus dari strip / Urungkan",
                "Şeritten kaldır / Geri al", "Usuń z paska / Cofnij", "Verwijder uit strip / Ongedaan", "Видалити зі стрічки / Скасувати", "सूची से हटाएं / पूर्ववत करें",
            ]),
            "sc_12" => self.pick([
                "打开文件 / 关闭当前文件", "開啟檔案 / 關閉目前檔案", "Open File / Close Current File", "ファイルを開く / 閉じる", "파일 열기 / 현재 파일 닫기",
                "Datei öffnen / Aktuelle schließen", "Ouvrir / Fermer le fichier", "Abrir archivo / Cerrar actual", "Открыть файл / Закрыть текущий", "Abrir arquivo / Fechar atual",
                "Apri file / Chiudi corrente", "Mở tệp / Đóng tệp hiện tại", "فتح ملف / إغلاق الملف الحالي", "เปิดไฟล์ / ปิดไฟล์ปัจจุบัน", "Buka File / Tutup File Ini",
                "Dosya Aç / Mevcut Dosyayı Kapat", "Otwórz plik / Zamknij bieżący", "Openen / Huidig bestand sluiten", "Відкрити файл / Закрити поточний", "फ़ाइल खोलें / वर्तमान बंद करें",
            ]),
            "sc_13" => self.pick([
                "退出应用（自动记忆窗口位置与尺寸）", "結束應用（自動記憶視窗位置與尺寸）", "Quit App (remembers window layout)", "アプリ終了（ウィンドウ位置を記憶）", "앱 종료 (창 위치 및 크기 자동 기억)",
                "Beenden (merkt Fensterposition)", "Quitter (mémorise la fenêtre)", "Salir (recuerda posición y tamaño)", "Выход (запоминает размер окна)", "Sair (lembra posição da janela)",
                "Esci (ricorda posizione finestra)", "Thoát ứng dụng (nhớ vị trí cửa sổ)", "خروج من التطبيق (يحفظ موضع النافذة)", "ออกจากแอป (จำขนาดและตำแหน่งหน้าต่าง)", "Keluar (ingat posisi jendela)",
                "Uygulamadan Çık (pencereyi hatırlar)", "Zakończ (zapamiętuje układ okna)", "Afsluiten (onthoudt vensterpositie)", "Вихід (запам'ятовує вікно)", "ऐप बंद करें (विंडो लेआउट सहेजेगा)",
            ]),
            "sc_14" => self.pick([
                "输入自定义缩放百分比（6%–10000%）", "輸入自訂縮放百分比（6%–10000%）", "Type exact custom zoom (6%–10000%)", "カスタム倍率を直接入力 (6%〜10000%)", "사용자 지정 배율 입력 (6%–10000%)",
                "Exakten Zoom eingeben (6%–10000%)", "Saisir un zoom précis (6%–10000%)", "Escribir zoom exacto (6%–10000%)", "Ввести точный зум (6%–10000%)", "Digitar zoom exato (6%–10000%)",
                "Digita zoom esatto (6%–10000%)", "Nhập tỉ lệ thu phóng (6%–10000%)", "أدخل نسبة تكبير مخصصة (6%–10000%)", "พิมพ์อัตราซูมที่ต้องการ (6%–10000%)", "Ketik zoom kustom (6%–10000%)",
                "Özel yakınlaştırma yaz (6%–10000%)", "Wpisz dokładny zoom (6%–10000%)", "Typ exacte zoom (6%–10000%)", "Ввести точний зум (6%–10000%)", "कस्टम ज़ूम % टाइप करें (6%–10000%)",
            ]),
            "sc_k_wheel" => self.pick([
                "滚轮 / + / -", "滾輪 / + / -", "Wheel / + / -", "ホイール / + / -", "휠 / + / -", "Mausrad / + / -", "Molette / + / -", "Rueda / + / -", "Колесо / + / -", "Roda / + / -",
                "Rotella / + / -", "Cuộn / + / -", "العجلة / + / -", "ล้อเมาส์ / + / -", "Roda / + / -", "Tekerlek / + / -", "Kółko / + / -", "Scrollwiel / + / -", "Колесо / + / -", "व्हील / + / -",
            ]),
            "sc_k_drag" => self.pick([
                "左键拖拽", "左鍵拖曳", "Left Drag", "左ドラッグ", "좌클릭 드래그", "Links ziehen", "Glisser gauche", "Arrastre izq.", "ЛКМ перетаск.", "Arrastar esq.",
                "Trascina sx", "Kéo chuột trái", "سحب باليسار", "ลากคลิกซ้าย", "Seret Kiri", "Sol Sürükle", "Przeciągnij LPM", "Links slepen", "ЛКМ перетяг.", "बायां ड्रैग",
            ]),
            "sc_k_dbl" => self.pick([
                "F / 双击画布 / Z", "F / 雙擊畫布 / Z", "F / Double Click / Z", "F / ダブルクリック / Z", "F / 더블클릭 / Z", "F / Doppelklick / Z", "F / Double-clic / Z", "F / Doble clic / Z", "F / Дв. клик / Z", "F / Duplo clique / Z",
                "F / Doppio clic / Z", "F / Nhấp đúp / Z", "F / نقر مزدوج / Z", "F / ดับเบิลคลิก / Z", "F / Klik Ganda / Z", "F / Çift Tık / Z", "F / Podw. klik / Z", "F / Dubbelklik / Z", "F / Подв. клік / Z", "F / डबल क्लिक / Z",
            ]),
            "sc_k_num" => self.pick([
                "主键盘/小键盘 0–5", "主鍵盤/數字鍵 0–5", "Keys / Numpad 0–5", "数字 / テンキー 0–5", "숫자 / 키패드 0–5", "Ziffern / Numpad 0–5", "Touches / Pavé 0–5", "Teclas / Num 0–5", "Цифры / Numpad 0–5", "Teclas / Num 0–5",
                "Tasti / Tast. 0–5", "Phím số 0–5", "أرقام 0–5", "ปุ่มตัวเลข 0–5", "Tombol Angka 0–5", "Rakam Tuşları 0–5", "Klawisze 0–5", "Cijfers / Num 0–5", "Цифри / Numpad 0–5", "अंक / नमपैड 0–5",
            ]),
            "sc_k_zoompill" => self.pick([
                "双击顶部倍率按钮", "雙擊頂部倍率按鈕", "Double-click Zoom Pill", "倍率ボタンをダブルクリック", "배율 버튼 더블클릭", "Zoom-Feld doppelklicken", "Double-clic sur le zoom", "Doble clic en zoom", "Дв. клик по масштабу", "Duplo clique no zoom",
                "Doppio clic sullo zoom", "Nhấp đúp ô tỉ lệ", "نقر مزدوج على التكبير", "ดับเบิลคลิกปุ่มซูม", "Klik ganda tombol zoom", "Zoom düğmesine çift tık", "Podw. klik na zoom", "Dubbelklik op zoom", "Подв. клік по зуму", "ज़ूम बटन पर डबल-क्लिक",
            ]),
            // ── Full Image Info 46-Row Labels & Values ──
            "ii_name" => self.pick([
                "图片名称", "圖片名稱", "File Name", "ファイル名", "파일 이름", "Dateiname", "Nom du fichier", "Nombre archivo", "Имя файла", "Nome do arquivo",
                "Nome file", "Tên tệp", "اسم الملف", "ชื่อไฟล์", "Nama File", "Dosya Adı", "Nazwa pliku", "Bestandsnaam", "Ім'я файлу", "फ़ाइल नाम",
            ]),
            "ii_dir" => self.pick([
                "所在目录", "所在目錄", "Folder", "フォルダ", "폴더", "Ordner", "Dossier", "Carpeta", "Папка", "Pasta",
                "Cartella", "Thư mục", "المجلد", "โฟลเดอร์", "Folder", "Klasör", "Folder", "Map", "Папка", "फ़ोल्डर",
            ]),
            "ii_path" => self.pick([
                "完整路径", "完整路徑", "Full Path", "フルパス", "전체 경로", "Vollst. Pfad", "Chemin complet", "Ruta completa", "Полный путь", "Caminho completo",
                "Percorso completo", "Đường dẫn đầy đủ", "المسار الكامل", "เส้นทางเต็ม", "Lokasi Lengkap", "Tam Yol", "Pełna ścieżka", "Volledig pad", "Повний шлях", "पूर्ण पथ",
            ]),
            "ii_comp" => self.pick([
                "压缩比 / 展开", "壓縮比 / 展開", "Compression", "圧縮率", "압축률", "Kompression", "Compression", "Compresión", "Сжатие", "Compressão",
                "Compressione", "Tỉ lệ nén", "الضغط", "อัตราบีบอัด", "Kompresi", "Sıkıştırma", "Kompresja", "Compressie", "Стиснення", "संपीड़न",
            ]),
            "ii_total_px" => self.pick([
                "总像素数", "總像素數", "Total Pixels", "総画素数", "총 픽셀", "Gesamtpixel", "Pixels totaux", "Píxeles totales", "Всего пикселей", "Total de pixels",
                "Pixel totali", "Tổng điểm ảnh", "إجمالي البكسل", "พิกเซลทั้งหมด", "Total Piksel", "Toplam Piksel", "Liczba pikseli", "Totaal pixels", "Всього пікселів", "कुल पिक्सेल",
            ]),
            "ii_ratio" => self.pick([
                "画面比例", "畫面比例", "Aspect Ratio", "アスペクト比", "화면 비율", "Seitenverh.", "Format image", "Relación aspecto", "Соотношение", "Proporção",
                "Proporzioni", "Tỉ lệ khung", "نسبة العرض", "อัตราส่วนภาพ", "Rasio Aspek", "En-Boy Oranı", "Proporcje", "Beeldverh.", "Співвідношення", "पहलू अनुपात",
            ]),
            "ii_print" => self.pick([
                "冲印尺寸 @300", "沖印尺寸 @300", "Print @300DPI", "印刷サイズ @300", "인쇄 @300DPI", "Druck @300DPI", "Impr. @300DPI", "Impr. @300DPI", "Печать @300DPI", "Impr. @300DPI",
                "Stampa @300DPI", "In @300DPI", "طباعة @300DPI", "พิมพ์ @300DPI", "Cetak @300DPI", "Baskı @300DPI", "Druk @300DPI", "Afdruk @300DPI", "Друк @300DPI", "प्रिंट @300DPI",
            ]),
            "ii_tex" => self.pick([
                "GPU 纹理画幅", "GPU 紋理畫幅", "GPU Texture", "GPUテクスチャ", "GPU 텍스처", "GPU-Textur", "Texture GPU", "Textura GPU", "Текстура GPU", "Textura GPU",
                "Texture GPU", "Kết cấu GPU", "نسيج GPU", "เท็กซ์เจอร์ GPU", "Tekstur GPU", "GPU Dokusu", "Tekstura GPU", "GPU-textuur", "Текстура GPU", "GPU टेक्सचर",
            ]),
            "ii_access" => self.pick([
                "文件权限", "檔案權限", "File Access", "アクセス権", "파일 권한", "Dateizugriff", "Accès fichier", "Acceso archivo", "Доступ к файлу", "Acesso arquivo",
                "Accesso file", "Quyền tệp", "صلاحية الملف", "สิทธิ์ไฟล์", "Akses File", "Dosya Erişimi", "Dostęp pliku", "Bestandstoegang", "Доступ до файлу", "फ़ाइल एक्सेस",
            ]),
            "ii_created" => self.pick([
                "创建时间", "建立時間", "Created", "作成日時", "생성 일시", "Erstellt", "Créé le", "Creado", "Создан", "Criado em",
                "Creato il", "Ngày tạo", "تاريخ الإنشاء", "สร้างเมื่อ", "Dibuat", "Oluşturulma", "Utworzono", "Aangemaakt", "Створено", "बनाया गया",
            ]),
            "ii_modified" => self.pick([
                "修改时间", "修改時間", "Modified", "更新日時", "수정 일시", "Geändert", "Modifié le", "Modificado", "Изменён", "Modificado",
                "Modificato", "Ngày sửa", "تاريخ التعديل", "แก้ไขเมื่อ", "Diubah", "Değiştirilme", "Zmodyfikowano", "Gewijzigd", "Змінено", "संशोधित",
            ]),
            "ii_digitized" => self.pick([
                "数字化时间", "數位化時間", "Digitized", "デジタル化", "디지털화", "Digitalisiert", "Numérisé le", "Digitalizado", "Оцифрован", "Digitalizado",
                "Digitalizzato", "Số hóa", "تاريخ الرقمنة", "แปลงดิจิทัล", "Didigitalkan", "Dijitalleştirme", "Zdigitalizowano", "Gedigitaliseerd", "Оцифровано", "डिजिटाइज़्ड",
            ]),
            "ii_f35" => self.pick([
                "等效 35mm 焦距", "等效 35mm 焦距", "35mm Equiv.", "35mm 換算", "35mm 환산", "35mm Äquiv.", "Équiv. 35mm", "Equiv. 35mm", "Экв. 35мм", "Equiv. 35mm",
                "Equiv. 35mm", "Quy đổi 35mm", "مكافئ 35مم", "เทียบเท่า 35mm", "Setara 35mm", "35mm Eşdeğeri", "Odpow. 35mm", "35mm equiv.", "Екв. 35мм", "35mm समतुल्य",
            ]),
            "ii_max_ap" => self.pick([
                "镜头最大光圈", "鏡頭最大光圈", "Max Aperture", "開放F値", "최대 조리개", "Max. Blende", "Ouverture max", "Apertura máx.", "Макс. диафрагма", "Abertura máx.",
                "Diaframma max", "Khẩu tối đa", "أقصى فتحة", "รูรับแสงกว้างสุด", "Bukaan Maks", "Maks. Diyafram", "Maks. przysłona", "Max. diafragma", "Макс. діафрагма", "अधिकतम अपर्चर",
            ]),
            "ii_ev" => self.pick([
                "曝光补偿", "曝光補償", "Exposure Bias", "露出補正", "노출 보정", "Bel.-Korrektur", "Corr. expo.", "Comp. expos.", "Экспокоррекция", "Comp. exposição",
                "Comp. espos.", "Bù phơi sáng", "تعويض التعريض", "ชดเชยแสง", "Kompensasi EV", "Pozlama Telafisi", "Korekta eksp.", "Bel.-compens.", "Експокорекція", "एक्सपोज़र बायस",
            ]),
            "ii_wb" => self.pick([
                "白平衡模式", "白平衡模式", "White Balance", "ホワイトバランス", "화이트 밸런스", "Weißabgleich", "Balance blancs", "Balance blancos", "Баланс белого", "Balanço brancos",
                "Bilanc. bianco", "Cân bằng trắng", "توازن الأبيض", "สมดุลแสงขาว", "White Balance", "Beyaz Dengesi", "Balans bieli", "Witbalans", "Баланс білого", "व्हाइट बैलेंस",
            ]),
            "ii_exp_mode" => self.pick([
                "曝光模式", "曝光模式", "Exposure Mode", "露出方式", "노출 모드", "Bel.-Modus", "Mode d'expo.", "Modo expos.", "Режим экспоз.", "Modo exposição",
                "Modo espos.", "Chế độ phơi sáng", "وضع التعريض", "โหมดวัดแสง", "Mode Eksposur", "Pozlama Modu", "Tryb ekspozycji", "Bel.-modus", "Режим експоз.", "एक्सपोज़र मोड",
            ]),
            "ii_orient" => self.pick([
                "图像方向", "圖像方向", "Orientation", "向き", "방향", "Ausrichtung", "Orientation", "Orientación", "Ориентация", "Orientação",
                "Orientamento", "Hướng ảnh", "الاتجاه", "การวางแนว", "Orientasi", "Yönelim", "Orientacja", "Oriëntatie", "Орієнтація", "अभिविन्यास",
            ]),
            "ii_contrast" => self.pick([
                "对比度", "對比度", "Contrast", "コントラスト", "대비", "Kontrast", "Contraste", "Contraste", "Контраст", "Contraste",
                "Contrasto", "Tương phản", "التباين", "คอนทราสต์", "Kontras", "Kontrast", "Kontrast", "Contrast", "Контраст", "कॉन्ट्रास्ट",
            ]),
            "ii_sat" => self.pick([
                "饱和度", "飽和度", "Saturation", "彩度", "채도", "Sättigung", "Saturation", "Saturación", "Насыщенность", "Saturação",
                "Saturazione", "Độ bão hòa", "التشبع", "ความอิ่มสี", "Saturasi", "Doygunluk", "Nasycenie", "Verzadiging", "Насиченість", "सैचुरेशन",
            ]),
            "ii_sharp" => self.pick([
                "锐度", "銳度", "Sharpness", "シャープネス", "선명도", "Schärfe", "Netteté", "Nitidez", "Резкость", "Nitidez",
                "Nitidezza", "Độ sắc nét", "الحدة", "ความคมชัด", "Ketajaman", "Keskinlik", "Ostrość", "Scherpte", "Різкість", "शार्पनेस",
            ]),
            "ii_rw" => self.pick([
                "可读写", "可讀寫", "Read / Write", "読み書き可", "읽기/쓰기", "Lesen / Schreiben", "Lecture / Écriture", "Lectura / Escritura", "Чтение / Запись", "Leitura / Escrita",
                "Lettura / Scrittura", "Đọc / Ghi", "قراءة / كتابة", "อ่าน / เขียน", "Baca / Tulis", "Oku / Yaz", "Odczyt / Zapis", "Lezen / Schrijven", "Читання / Запис", "पढ़ें / लिखें",
            ]),
            "ii_ro" => self.pick([
                "只读", "唯讀", "Read-Only", "読み取り専用", "읽기 전용", "Schreibgeschützt", "Lecture seule", "Solo lectura", "Только чтение", "Somente leitura",
                "Sola lettura", "Chỉ đọc", "للقراءة فقط", "อ่านอย่างเดียว", "Hanya Baca", "Salt Okunur", "Tylko odczyt", "Alleen-lezen", "Тільки читання", "केवल पढ़ने योग्य",
            ]),
            "ii_1to1" => self.pick([
                "1:1 原始像素", "1:1 原始像素", "1:1 Original", "1:1 オリジナル", "1:1 원본", "1:1 Original", "1:1 Original", "1:1 Original", "1:1 Оригинал", "1:1 Original",
                "1:1 Originale", "1:1 Gốc", "1:1 أصلي", "1:1 ต้นฉบับ", "1:1 Asli", "1:1 Orijinal", "1:1 Oryginał", "1:1 Origineel", "1:1 Оригінал", "1:1 मूल",
            ]),
            "ii_pyramid" => self.pick([
                "流式金字塔/ROI", "流式金字塔/ROI", "Streaming Pyramid", "ストリーム階層", "스트리밍 피라미드", "Streaming-Pyramide", "Pyramide flux", "Pirámide ROI", "Пирамида тайлов", "Pirâmide ROI",
                "Piramide tile", "Kim tự tháp ROI", "هرم التدفق/ROI", "พีระมิดสตรีม", "Piramida ROI", "Akış Piramidi", "Piramida kafelków", "Streaming-piramide", "Піраміда тайлів", "स्ट्रीमिंग पिरामिड",
            ]),
            // ── About & OSS Modals ──
            "about_desc" => self.pick([
                "玖九查看器是一款轻量、免费、打开即用的全能看图与文件预览工具，严格只看不改，绝不修改或损坏您的原始文件。\n\n• 照片与相机原片：支持日常照片、动图、百兆像素超大图、24GB PSB 与 450+ 相机 RAW 原图（支持 RAW 还原与内嵌预览秒切换），色彩真实不偏色。\n• 4K/8K 视频与图纸模型：无需安装大型专业软件，即可直接播放 MKV/HEVC/MP4 高清 HDR 视频（支持单帧导出 PNG、倍速与缩放平移），查看 CAD 图纸 (DWG/DXF)、3D 模型 (3MF/STL/OBJ/GLB) 以及 PDF/PPT/Markdown 文档。\n• 全景与审片辅助：支持 360° 全景沉浸浏览、HDR 显示自动适配、直方图/波形图/伪色曝光监看，以及星级打分快速挑片。\n• 轻巧省心：启动秒开、内存占用极低、支持 20 种界面语言、无广告无联网，专注于纯粹流畅的本地浏览体验。",
                "玖九查看器是一款輕量、免費、打開即用的全能看圖與檔案預覽工具，嚴格只看不改，絕不修改或損壞您的原始檔案。\n\n• 照片與相機原片：支援日常照片、動圖、百兆像素超大圖、24GB PSB 與 450+ 相機 RAW 原圖（支援 RAW 還原與內嵌預覽秒切換），色彩真實不偏色。\n• 4K/8K 影片與圖紙模型：無需安裝大型專業軟體，即可直接播放 MKV/HEVC/MP4 高清 HDR 影片（支援單幀匯出 PNG、倍速與縮放平移），查看 CAD 圖紙 (DWG/DXF)、3D 模型 (3MF/STL/OBJ/GLB) 以及 PDF/PPT/Markdown 文件。\n• 全景與審片輔助：支援 360° 全景沉浸瀏覽、HDR 顯示自動適配、直方圖/波形圖/偽色曝光監看，以及星級打分快速挑片。\n• 輕巧省心：啟動秒開、記憶體佔用極低、支援 20 種介面語言、無廣告無聯網，專注於純粹流暢的本地瀏覽體驗。",
                "Jojiu Viewer is a fast, free, all-in-one viewer for photos, videos, CAD drawings, 3D models, and documents. Strictly read-only — it never alters your original files.\n\n• Photos & Camera RAW: Opens everyday photos, animations, gigapixel images, 24GB PSB, and 450+ camera RAW formats with accurate color and instant preview/develop switching.\n• 4K/8K Video, CAD & 3D: Play MKV/HEVC/MP4 HDR videos (with PNG frame export, speed & zoom/pan), inspect DWG/DXF drawings, orbit 3D meshes (3MF/STL/OBJ/GLB), and read PDF/PPTX/Markdown without heavy suites.\n• Panoramas & Review Tools: Includes 360° panorama modes, live HDR display adaptation, histogram/waveform/false-color scopes, and persistent star ratings.\n• Clean & Offline: Launches instantly with minimal memory, 20 UI languages, zero ads, and zero background network activity.",
                "プロ仕様 100% Pure Rust マルチモーダル無劣化ビューアー（Win10/11 D3D11/Direct2D · macOS Metal/CoreText · GPL-3.0-or-later）。\n\n主な特長：\n• 超省メモリ設計（256×256 タイルピラミッド＋自動削除NVMeキャッシュ・Google Material アイコン）\n• 放送品質カラー管理（16-bit＋GPU 65³ 3D LUT＋システムICC/真10・16-bit HDRライブ同期）\n• 独立GPU加速：D3D11ハードウェア3D（STL/3MF/OBJ/GLB/PLY）＆2D CAD（DWG/DXF）120-240FPS描画\n• 454+カメラRAW/DNG、24.6GB PSB、4K/8K動画（MKV/HEVC/画質切替/リアルタイム波形）、PDF/PPTX/ICNS、360°パノラマ対応",
                "전문가용 100% Pure Rust 멀티모달 무손실 뷰어 (Win10/11 D3D11/Direct2D · macOS Metal/CoreText · GPL-3.0-or-later).\n\n핵심 기능:\n• 초저메모리 아키텍처 (256×256 무손실 타일 피라미드 + NVMe 캐시 + Google Material 아이콘)\n• 방송급 컬러 파이프라인 (16-bit + GPU 65³ 3D LUT + OS ICC 및 10/16-bit HDR 실시간 동기화)\n• 외장 GPU 가속: D3D11 하드웨어 3D (STL/3MF/OBJ/GLB/PLY) 및 2D CAD (DWG/DXF) 120–240 FPS\n• 454+ 카메라 RAW/DNG, 24.6GB PSB, 4K/8K 비디오 (MKV/HEVC/화질 전환/실시간 스코프), PDF/PPTX/ICNS & 360° 파노라마",
                "Professioneller 100% Pure-Rust verlustfreier Bild- & RAW-Viewer (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nHighlights:\n• Extrem geringer RAM-Verbrauch (256×256 Kachelpyramide + NVMe-Auslagerung)\n• 100% verlustfreie Pixel + 16-Bit-Texturen + GPU 65³ 3D-LUT ICC-Farbmanagement\n• Echtes 10-Bit / 16-Bit HDR (scRGB/EDR) sowie GPU-TPDF-Dithering auf 8-Bit-Monitoren\n• Unterstützt 454+ RAW/DNG-Kameras, 151MP JPG/PNG, 24,6GB PSB und 360°-Panoramen",
                "Visionneuse d'images et RAW sans perte 100% Pure Rust (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nPoints forts :\n• Empreinte mémoire ultra-faible (pyramide de tuiles 256×256 + cache NVMe éphémère)\n• Pixels 100% sans perte + textures 16 bits + étalonnage ICC GPU 3D LUT 65³\n• Sortie HDR 10/16 bits (scRGB/EDR) avec tramage GPU TPDF sur écrans 8 bits\n• Prend en charge 454+ RAW/DNG, JPG/PNG 151MP, PSB 24,6 Go et panoramas 360°",
                "Visor profesional de imágenes y RAW sin pérdida 100% Pure Rust (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nDestacados:\n• Memoria ultrabaja (pirámide de teselas 256×256 + caché NVMe temporal)\n• Píxeles 100% sin pérdida + texturas 16 bits + calibración ICC GPU 3D LUT 65³\n• Salida HDR real de 10/16 bits (scRGB/EDR) y tramado TPDF en pantallas de 8 bits\n• Compatible con 454+ RAW/DNG, JPG/PNG 151MP, PSB 24,6 GB y panoramas 360°",
                "Профессиональный 100% Pure-Rust просмотрщик фото и RAW без потерь (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nКлючевые возможности:\n• Сверхнизкое потребление ОЗУ (тайловая пирамида 256×256 + временный NVMe-кеш)\n• 100% оригинальные пиксели + 16-бит текстуры + GPU 65³ 3D LUT ICC калибровка\n• Честный 10/16-бит HDR (scRGB/EDR) вывод и GPU TPDF дизеринг на 8-бит экранах\n• Поддержка 454+ камер RAW/DNG, 151MP JPG/PNG, 24.6GB PSB и панорам 360°",
                "Visualizador profissional de imagens e RAW sem perdas 100% Pure Rust (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nDestaques:\n• Uso ultrabaixo de RAM (pirâmide de blocos 256×256 + cache NVMe temporário)\n• Pixels 100% sem perdas + texturas 16 bits + calibração ICC GPU 3D LUT 65³\n• Saída HDR 10/16 bits (scRGB/EDR) com dithering TPDF em telas de 8 bits\n• Suporta 454+ RAW/DNG, JPG/PNG 151MP, PSB 24,6 GB e panoramas 360°",
                "Visualizzatore professionale immagini e RAW lossless 100% Pure Rust (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nCaratteristiche:\n• Consumo RAM bassissimo (piramide tile 256×256 + archivio NVMe temporaneo)\n• Pixel 100% lossless + texture 16-bit + calibrazione ICC GPU 3D LUT 65³\n• Output HDR 10/16-bit (scRGB/EDR) con dithering TPDF su schermi 8-bit\n• Supporta 454+ RAW/DNG, JPG/PNG 151MP, PSB 24,6 GB e panorami 360°",
                "Trình xem ảnh & RAW không nén 100% Pure Rust (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nĐiểm nổi bật:\n• Siêu tiết kiệm RAM (kim tự tháp ô 256×256 + bộ đệm NVMe tự dọn)\n• Điểm ảnh gốc 100% + kết cấu 16-bit + hiệu chuẩn màu ICC GPU 3D LUT 65³\n• Xuất HDR 10/16-bit thật (scRGB/EDR) cùng khử dải màu GPU TPDF trên màn 8-bit\n• Hỗ trợ 454+ RAW/DNG, JPG/PNG 151MP, PSB 24.6GB và ảnh toàn cảnh 360°",
                "عارض صور وملفات RAW احترافي بدون فقدان 100% بلغة Rust (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nأبرز المزايا:\n• استهلاك ذاكرة منخفض للغاية (هرم بلاطات 256×256 + تخزين NVMe مؤقت)\n• بكسل أصلي 100% + نسيج 16-بت + معايرة ألوان ICC عبر GPU 3D LUT 65³\n• إخراج HDR حقيقي 10/16-بت (scRGB/EDR) مع تنعيم TPDF لشاشات 8-بت\n• يدعم أكثر من 454 كاميرا RAW/DNG وصور 151MP وملفات PSB بحجم 24.6GB وبانوراما 360°",
                "โปรแกรมดูภาพและ RAW ระดับมืออาชีพ 100% Pure Rust (Win10/11 D3D11/Direct2D · macOS Metal/CoreText)\n\nจุดเด่น:\n• ใช้แรมต่ำมาก (พีระมิดไทล์ 256×256 + แคช NVMe ลบอัตโนมัติ)\n• พิกเซลต้นฉบับ 100% + เท็กซ์เจอร์ 16-bit + ปรับสี ICC ผ่าน GPU 65³ 3D LUT\n• เอาต์พุต 10/16-bit HDR (scRGB/EDR) พร้อม GPU TPDF Dither บนจอ 8-bit\n• รองรับกล้อง RAW/DNG กว่า 454 รุ่น, JPG/PNG 151MP, PSB 24.6GB และพาโนรามา 360°",
                "Penampil Gambar & RAW Lossless Profesional 100% Pure Rust (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nKeunggulan:\n• Arsitektur RAM super rendah (piramida ubin 256×256 + cache NVMe otomatis)\n• Piksel asli 100% lossless + tekstur 16-bit + kalibrasi warna ICC GPU 65³ 3D LUT\n• Output HDR 10/16-bit sejati (scRGB/EDR) dengan dithering TPDF pada layar 8-bit\n• Mendukung 454+ kamera RAW/DNG, JPG/PNG 151MP, PSB 24,6GB, dan panorama 360°",
                "Profesyonel %100 Saf Rust Kayıpsız Görsel ve RAW Görüntüleyici (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nÖne Çıkanlar:\n• Ultra düşük RAM mimarisi (256×256 kayıpsız karo piramidi + NVMe önbellek)\n• %100 kayıpsız piksel + 16-bit doku + GPU 65³ 3D LUT ICC renk kalibrasyonu\n• Gerçek 10/16-bit HDR (scRGB/EDR) çıkışı ve 8-bit ekranlarda GPU TPDF dithering\n• 454+ kamera RAW/DNG, 151MP JPG/PNG, 24.6GB PSB ve 360° panorama desteği",
                "Profesjonalna bezstratna przeglądarka obrazów i RAW 100% Pure Rust (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nZalety:\n• Bardzo niskie zużycie RAM (piramida kafelków 256×256 + pamięć NVMe)\n• 100% oryginalne piksele + tekstury 16-bit + kalibracja ICC GPU 65³ 3D LUT\n• Prawdziwe 10/16-bit HDR (scRGB/EDR) i dithering TPDF na ekranach 8-bit\n• Obsługa 454+ aparatów RAW/DNG, 151MP JPG/PNG, 24,6GB PSB i panoram 360°",
                "Professionele 100% Pure-Rust verliesvrije beeld- en RAW-viewer (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nKenmerken:\n• Ultralaag RAM-gebruik (256×256 tegelpiramide + tijdelijke NVMe-opslag)\n• 100% originele pixels + 16-bit texturen + GPU 65³ 3D LUT ICC-kalibratie\n• Echt 10/16-bit HDR (scRGB/EDR) met GPU TPDF-dithering op 8-bit schermen\n• Ondersteunt 454+ RAW/DNG-camera's, 151MP JPG/PNG, 24,6GB PSB en 360°-panorama's",
                "Професійний 100% Pure-Rust переглядач фото та RAW без втрат (Win10/11 D3D11/Direct2D · macOS Metal/CoreText).\n\nОсобливості:\n• Наднизьке споживання ОЗП (тайлова піраміда 256×256 + тимчасовий NVMe-кеш)\n• 100% оригінальні пікселі + 16-біт текстури + GPU 65³ 3D LUT ICC калібрування\n• Справжній 10/16-біт HDR (scRGB/EDR) вивід та GPU TPDF дизеринг на 8-біт екранах\n• Підтримка 454+ камер RAW/DNG, 151MP JPG/PNG, 24.6GB PSB та панорам 360°",
                "प्रोफेशनल 100% Pure-Rust लॉसलेस इमेज और RAW व्यूअर (Win10/11 D3D11/Direct2D · macOS Metal/CoreText)।\n\nमुख्य विशेषताएं:\n• अल्ट्रा-लो RAM आर्किटेक्चर (256×256 टाइल पिरामिड + ऑटो-क्लीन NVMe स्टोरेज)\n• 100% लॉसलेस मूल पिक्सेल + 16-बिट टेक्सचर + GPU 65³ 3D LUT ICC कलर कैलिब्रेशन\n• असली 10/16-बिट HDR (scRGB/EDR) आउटपुट व 8-बिट स्क्रीन पर GPU TPDF डिथरिंग\n• 454+ कैमरा RAW/DNG, 151MP JPG/PNG, 24.6GB PSB और 360° पैनोरमा समर्थन",
            ]),
            "oss_title_fmt" => self.pick([
                "开源软件声明", "開源軟體聲明", "Open-Source Software Notices", "オープンソースライセンス", "오픈소스 소프트웨어 공지",
                "Open-Source-Hinweise", "Licences open source", "Avisos de código abierto", "Лицензии открытого ПО", "Avisos de código aberto",
                "Avvisi open source", "Thông báo mã nguồn mở", "إشعارات البرمجيات مفتوحة المصدر", "ประกาศซอฟต์แวร์โอเพนซอร์ส", "Pemberitahuan Sumber Terbuka",
                "Açık Kaynak Yazılım Bildirimleri", "Licencje open source", "Open-source softwaremeldingen", "Ліцензії відкритого ПЗ", "ओपन-सोर्स सॉफ़्टवेयर सूचनाएं",
            ]),
            "oss_hp" => self.pick([
                "项目主页 ↗", "專案主頁 ↗", "Homepage ↗", "公式サイト ↗", "홈페이지 ↗", "Webseite ↗", "Site web ↗", "Sitio web ↗", "Сайт ↗", "Site ↗",
                "Sito web ↗", "Trang chủ ↗", "الموقع ↗", "เว็บไซต์ ↗", "Beranda ↗", "Ana Sayfa ↗", "Strona ↗", "Website ↗", "Сайт ↗", "वेबसाइट ↗",
            ]),
            "oss_full_lic" => self.pick([
                "官方许可证全文 ↗", "官方授權全文 ↗", "Full License ↗", "ライセンス全文 ↗", "라이선스 전문 ↗", "Vollst. Lizenz ↗", "Licence complète ↗", "Licencia completa ↗", "Текст лицензии ↗", "Licença completa ↗",
                "Licenza completa ↗", "Giấy phép đầy đủ ↗", "نص الرخصة ↗", "สัญญาอนุญาต ↗", "Lisensi Penuh ↗", "Tam Lisans ↗", "Pełna licencja ↗", "Volledige licentie ↗", "Текст ліцензії ↗", "पूर्ण लाइसेंस ↗",
            ]),
            "oss_lic_hdr" => self.pick([
                "通用开源许可证声明与官方全文链接", "通用開源授權聲明與官方全文連結", "License Notices & Official Full Texts", "ライセンス声明と公式全文リンク", "라이선스 공지 및 공식 전문 링크",
                "Lizenzhinweise & offizielle Volltexte", "Licences et textes officiels complets", "Avisos de licencia y textos oficiales", "Тексты лицензий и официальные ссылки", "Avisos de licença e textos oficiais",
                "Avvisi di licenza e testi ufficiali", "Thông báo giấy phép & liên kết chính thức", "إشعارات التراخيص والنصوص الرسمية", "ข้อความสัญญาอนุญาตและลิงก์ทางการ", "Lisensi & Tautan Teks Resmi",
                "Lisans Bildirimleri ve Resmi Metinler", "Informacje o licencjach i pełne teksty", "Licentiemeldingen & officiële teksten", "Ліцензії та офіційні повні тексти", "लाइसेंस सूचनाएं और आधिकारिक पाठ",
            ]),
            "oss_hint" => self.pick([
                "滚轮上下滚动 · 点击蓝色/绿色链接跳转官网", "滾輪上下捲動 · 點擊藍色/綠色連結跳轉官網", "Scroll to browse · Click links to open in browser", "スクロールで閲覧・リンククリックで開く", "스크롤하여 보기 · 링크 클릭 시 브라우저 열림",
                "Scrollen zum Lesen · Links öffnen im Browser", "Défiler · Cliquer sur un lien pour l'ouvrir", "Desplazar · Clic en enlaces para abrir", "Прокрутка · Клик по ссылке откроет сайт", "Role · Clique nos links para abrir",
                "Scorri · Clicca sui link per aprire", "Cuộn để xem · Nhấp liên kết để mở", "مرّر للتصفح · انقر على الروابط للفتح", "เลื่อนดู · คลิกลิงก์เพื่อเปิดในเบราว์เซอร์", "Gulir · Klik tautan untuk membuka",
                "Kaydırın · Tarayıcıda açmak için tıklayın", "Przewiń · Kliknij link, aby otworzyć", "Scroll · Klik op links om te openen", "Прокрутка · Клік відкриє посилання", "ब्राउज़ करें · खोलने हेतु लिंक पर क्लिक करें",
            ]),
            "oss_copy_btn" => self.pick([
                "复制全部声明", "複製全部聲明", "Copy Notices", "全文コピー", "전체 복사", "Alle kopieren", "Tout copier", "Copiar avisos", "Копировать все", "Copiar avisos",
                "Copia avvisi", "Sao chép hết", "نسخ الإشعارات", "คัดลอกทั้งหมด", "Salin Semua", "Tümünü Kopyala", "Kopiuj wszystko", "Kopieer alles", "Копіювати все", "सभी कॉपी करें",
            ]),
            // ── Dynamic EXIF / Codec Localization Tokens ──
            "meta_raw_sensor" => self.pick([
                "RAW 原始数据 (100% 传感器)", "RAW 原始數據 (100% 感測器)", "RAW Sensor (100%)", "RAW生データ (100%)", "RAW 원본 센서 (100%)",
                "RAW-Sensor (100%)", "Capteur RAW (100%)", "Sensor RAW (100%)", "RAW сенсор (100%)", "Sensor RAW (100%)",
                "Sensore RAW (100%)", "Cảm biến RAW (100%)", "مستشعر RAW (100%)", "เซ็นเซอร์ RAW (100%)", "Sensor RAW (100%)",
                "RAW Sensör (100%)", "Matryca RAW (100%)", "RAW-sensor (100%)", "RAW сенсор (100%)", "RAW सेंसर (100%)",
            ]),
            "meta_raw_gpu" => self.pick([
                "RAW 原始数据 (GPU RCD)", "RAW 原始數據 (GPU RCD)", "RAW Data (GPU RCD)", "RAW生データ (GPU RCD)", "RAW 원본 (GPU RCD)",
                "RAW-Daten (GPU RCD)", "Données RAW (GPU RCD)", "Datos RAW (GPU RCD)", "RAW (GPU RCD)", "Dados RAW (GPU RCD)",
                "Dati RAW (GPU RCD)", "Dữ liệu RAW (GPU RCD)", "بيانات RAW (GPU RCD)", "ข้อมูล RAW (GPU RCD)", "Data RAW (GPU RCD)",
                "RAW Verisi (GPU RCD)", "Dane RAW (GPU RCD)", "RAW-data (GPU RCD)", "RAW (GPU RCD)", "RAW डेटा (GPU RCD)",
            ]),
            "meta_raw_short" => self.pick([
                "RAW 原始数据", "RAW 原始數據", "RAW Data", "RAW生データ", "RAW 원본", "RAW-Daten", "Données RAW", "Datos RAW", "RAW данные", "Dados RAW",
                "Dati RAW", "Dữ liệu RAW", "بيانات RAW", "ข้อมูล RAW", "Data RAW", "RAW Verisi", "Dane RAW", "RAW-data", "RAW дані", "RAW डेटा",
            ]),
            "meta_rapid_preview" => self.pick([
                "高速连切预览", "高速連切預覽", "Rapid Preview", "高速プレビュー", "고속 미리보기", "Schnellvorschau", "Aperçu rapide", "Vista rápida", "Быстрый предпр.", "Prévia rápida",
                "Anteprima rapida", "Xem nhanh", "معاينة سريعة", "พรีวิวเร็ว", "Pratinjau Cepat", "Hızlı Önizleme", "Szybki podgląd", "Snelle weergave", "Швидкий перегляд", "त्वरित प्रीव्यू",
            ]),
            "meta_srgb_default" => self.pick([
                "sRGB IEC61966-2.1 (默认)", "sRGB IEC61966-2.1 (預設)", "sRGB (Default)", "sRGB (標準)", "sRGB (기본)", "sRGB (Standard)", "sRGB (Défaut)", "sRGB (Predet.)", "sRGB (По умолч.)", "sRGB (Padrão)",
                "sRGB (Predef.)", "sRGB (Mặc định)", "sRGB (افتراضي)", "sRGB (ค่าเริ่มต้น)", "sRGB (Default)", "sRGB (Varsayılan)", "sRGB (Domyślny)", "sRGB (Standaard)", "sRGB (Станд.)", "sRGB (डिफ़ॉल्ट)",
            ]),
            "meta_flash_off_compulsory" => self.pick([
                "未闪光（强制关闭）", "未閃光（強制關閉）", "Off (Compulsory)", "発光禁止", "발광 안 함(강제)", "Aus (Erzwungen)", "Désactivé (forcé)", "Apagado (forzado)", "Выкл. (принуд.)", "Deslig. (forçado)",
                "Spento (forzato)", "Không đánh đèn", "بدون فلاش (إجباري)", "ไม่ใช้แฟลช (บังคับปิด)", "Mati (Paksa)", "Kapalı (Zorunlu)", "Wył. (wymuszone)", "Uit (geforceerd)", "Вимк. (примус.)", "फ़्लैश बंद (अनिवार्य)",
            ]),
            "meta_flash_off" => self.pick([
                "未闪光", "未閃光", "Did not fire", "発光なし", "발광 안 함", "Nicht ausgelöst", "Non déclenché", "Sin flash", "Не сработала", "Não disparou",
                "Non scattato", "Không flash", "لم يعمل", "ไม่ยิงแฟลช", "Tidak menyala", "Patlamadı", "Bez błysku", "Niet geflitst", "Не спрацював", "फ़्लैश नहीं चला",
            ]),
            "meta_flash_on" => self.pick([
                "强制闪光", "強制閃光", "On (Compulsory)", "強制発光", "강제 발광", "Ein (Erzwungen)", "Activé (forcé)", "Encendido (forz.)", "Вкл. (принуд.)", "Ligado (forçado)",
                "Acceso (forzato)", "Đèn bật", "تشغيل (إجباري)", "บังคับเปิดแฟลช", "Nyala (Paksa)", "Açık (Zorunlu)", "Wł. (wymuszone)", "Aan (geforceerd)", "Увімк. (примус.)", "फ़्लैश चालू (अनिवार्य)",
            ]),
            "meta_flash_fired" => self.pick([
                "闪光", "閃光", "Fired", "発光", "발광", "Ausgelöst", "Déclenché", "Disparado", "Сработала", "Disparou",
                "Scattato", "Có flash", "تم التشغيل", "ยิงแฟลช", "Menyala", "Patladı", "Błysk", "Geflitst", "Спрацював", "फ़्लैश चला",
            ]),
            "meta_meter_center" => self.pick([
                "中央重点测光", "中央重點測光", "Center-Weighted", "中央部重点測光", "중앙 중점 측광", "Mittenbetont", "Pondérée centrale", "Ponderada centro", "Центр.-взвеш.", "Ponderada centro",
                "Media ponderata", "Đo sáng trung tâm", "موزون بالمركز", "วัดแสงหนักกลาง", "Berpusat Tengah", "Merkez Ağırlıklı", "Centralnie ważony", "Centrumgericht", "Центр.-зваж.", "केंद्र-भारित",
            ]),
            "meta_meter_pattern" => self.pick([
                "评价测光", "評價測光", "Multi-Segment", "評価測光", "평가 측광", "Mehrfeld", "Évaluative", "Evaluativa", "Матричный", "Matricial",
                "Valutativa", "Đa vùng", "متعدد الأجزاء", "วัดแสงเฉลี่ย", "Multi-Segmen", "Çoklu Ölçüm", "Matrycowy", "Meervlaks", "Матричний", "मल्टी-सेगमेंट",
            ]),
            "meta_meter_spot" => self.pick([
                "点测光", "點測光", "Spot", "スポット測光", "스팟 측광", "Spot", "Spot", "Puntual", "Точечный", "Pontual",
                "Spot", "Đo điểm", "نقطي", "วัดแสงเฉพาะจุด", "Spot", "Nokta", "Punktowy", "Spot", "Точковий", "स्पॉट",
            ]),
            "meta_meter_partial" => self.pick([
                "局部测光", "局部測光", "Partial", "部分測光", "부분 측광", "Selektiv", "Partielle", "Parcial", "Частичный", "Parcial",
                "Parziale", "Cục bộ", "جزئي", "วัดแสงบางส่วน", "Parsial", "Kısmi", "Częściowy", "Deelmeting", "Частковий", "आंशिक",
            ]),
            "meta_prog_ap" => self.pick([
                "光圈优先", "光圈優先", "Aperture Priority", "絞り優先", "조리개 우선", "Zeitautomatik", "Priorité ouvert.", "Prior. apertura", "Приоритет диафр.", "Prior. abertura",
                "Priorità diafr.", "Ưu tiên khẩu", "أولوية الفتحة", "เน้นรูรับแสง", "Prioritas Bukaan", "Diyafram Önc.", "Priorytet przys.", "Diafragmav.", "Пріор. діафр.", "अपर्चर प्राथमिकता",
            ]),
            "meta_prog_tv" => self.pick([
                "快门优先", "快門優先", "Shutter Priority", "シャッター優先", "셔터 우선", "Blendenautom.", "Priorité vitesse", "Prior. obtur.", "Приоритет выд.", "Prior. obtur.",
                "Priorità tempi", "Ưu tiên tốc", "أولوية الغالق", "เน้นชัตเตอร์", "Prioritas Rana", "Enstantane Önc.", "Priorytet mig.", "Sluitertijdv.", "Пріор. витр.", "शटर प्राथमिकता",
            ]),
            "meta_prog_auto" => self.pick([
                "程序自动", "程式自動", "Program AE", "プログラムAE", "프로그램 자동", "Programmautom.", "Programme AE", "Programa AE", "Программный", "Programa AE",
                "Programma AE", "Tự động (P)", "برنامج تلقائي", "โปรแกรมอัตโนมัติ", "Program AE", "Program AE", "Program AE", "Programma AE", "Програмний", "प्रोग्राम AE",
            ]),
            "meta_manual" => self.pick([
                "手动", "手動", "Manual", "マニュアル", "수동", "Manuell", "Manuel", "Manual", "Ручной", "Manual",
                "Manuale", "Thủ công", "يدوي", "แมนนวล", "Manual", "Manuel", "Ręczny", "Handmatig", "Ручний", "मैनुअल",
            ]),
            "meta_auto" => self.pick([
                "自动", "自動", "Auto", "オート", "자동", "Auto", "Auto", "Auto", "Авто", "Auto",
                "Auto", "Tự động", "تلقائي", "อัตโนมัติ", "Otomatis", "Otomatik", "Auto", "Auto", "Авто", "ऑटो",
            ]),
            "meta_orient_normal" => self.pick([
                "正常 (0°)", "正常 (0°)", "Normal (0°)", "標準 (0°)", "정상 (0°)", "Normal (0°)", "Normal (0°)", "Normal (0°)", "Обычная (0°)", "Normal (0°)",
                "Normale (0°)", "Bình thường (0°)", "عادي (0°)", "ปกติ (0°)", "Normal (0°)", "Normal (0°)", "Normalna (0°)", "Normaal (0°)", "Звичайна (0°)", "सामान्य (0°)",
            ]),
            "meta_orient_cw90" => self.pick([
                "顺时针 90°", "順時針 90°", "90° CW", "右 90°", "시계 90°", "90° rechts", "90° horaire", "90° der.", "90° по час.", "90° hor.",
                "90° orario", "90° phải", "90° يمين", "ขวา 90°", "90° Kanan", "90° Saat Yönü", "90° w prawo", "90° rechtsom", "90° за год.", "90° दाएं",
            ]),
            "meta_orient_ccw90" => self.pick([
                "逆时针 90°", "逆時針 90°", "90° CCW", "左 90°", "반시계 90°", "90° links", "90° antihor.", "90° izq.", "90° против час.", "90° anti-hor.",
                "90° antior.", "90° trái", "90° يسار", "ซ้าย 90°", "90° Kiri", "90° Ters Yön", "90° w lewo", "90° linksom", "90° проти год.", "90° बाएं",
            ]),
            "meta_orient_180" => self.pick([
                "旋转 180°", "旋轉 180°", "180°", "180°回転", "180° 회전", "180°", "180°", "180°", "180°", "180°",
                "180°", "Xoay 180°", "180°", "180°", "180°", "180°", "180°", "180°", "180°", "180°",
            ]),
            "meta_flip_h" => self.pick([
                "水平翻转", "水平翻轉", "Flip H", "左右反転", "좌우 반전", "Spiegeln H", "Miroir H", "Voltear H", "Отраж. Г", "Espelhar H",
                "Rifletti O", "Lật ngang", "قلب أفقي", "พลิกแนวนอน", "Balik H", "Yatay Çevir", "Odbicie H", "Spiegel H", "Віддзерк. Г", "क्षैतिज पलटें",
            ]),
            "meta_flip_v" => self.pick([
                "垂直翻转", "垂直翻轉", "Flip V", "上下反転", "상하 반전", "Spiegeln V", "Miroir V", "Voltear V", "Отраж. В", "Espelhar V",
                "Rifletti V", "Lật dọc", "قلب عمودي", "พลิกแนวตั้ง", "Balik V", "Dikey Çevir", "Odbicie V", "Spiegel V", "Віддзерк. В", "ऊर्ध्वाधर पलटें",
            ]),
            "meta_standard" => self.pick([
                "标准", "標準", "Standard", "標準", "표준", "Standard", "Standard", "Estándar", "Стандарт", "Padrão",
                "Standard", "Tiêu chuẩn", "قياسي", "มาตรฐาน", "Standar", "Standart", "Standard", "Standaard", "Стандарт", "मानक",
            ]),
            "meta_landscape" => self.pick([
                "风景", "風景", "Landscape", "風景", "풍경", "Landschaft", "Paysage", "Paisaje", "Пейзаж", "Paisagem",
                "Paesaggio", "Phong cảnh", "مناظر طبيعية", "ทิวทัศน์", "Pemandangan", "Manzara", "Krajobraz", "Landschap", "Пейзаж", "परिदृश्य",
            ]),
            "meta_portrait" => self.pick([
                "人像", "人像", "Portrait", "ポートレート", "인물", "Porträt", "Portrait", "Retrato", "Портрет", "Retrato",
                "Ritratto", "Chân dung", "بورتريه", "บุคคล", "Potret", "Portre", "Portret", "Portret", "Портрет", "पोर्ट्रेट",
            ]),
            "meta_night" => self.pick([
                "夜景", "夜景", "Night", "夜景", "야경", "Nacht", "Nuit", "Nocturno", "Ночь", "Noturno",
                "Notturno", "Cảnh đêm", "ليلي", "กลางคืน", "Malam", "Gece", "Noc", "Nacht", "Ніч", "रात्रि",
            ]),
            "meta_raw_approx" => self.pick([
                "原图约", "原圖約", "Raw ~", "展開約", "원본 약", "Roh ~", "Brut ~", "Bruto ~", "Исх. ~", "Bruto ~",
                "Grezzo ~", "Gốc ~", "أصلي ~", "ดิบ ~", "Asli ~", "Ham ~", "Surowy ~", "Ruw ~", "Вих. ~", "मूल ~",
            ]),
            "meta_sec_suffix" => self.pick([
                " 秒", " 秒", " s", " 秒", " 초", " s", " s", " s", " с", " s",
                " s", " giây", " ث", " วิ", " dtk", " sn", " s", " s", " с", " से.",
            ]),
            "meta_default_paren" => self.pick([
                "(默认)", "(預設)", "(Default)", "(標準)", "(기본)", "(Standard)", "(Défaut)", "(Predet.)", "(По умолч.)", "(Padrão)",
                "(Predef.)", "(Mặc định)", "(افتراضي)", "(เริ่มต้น)", "(Default)", "(Varsayılan)", "(Domyślny)", "(Standaard)", "(Станд.)", "(डिफ़ॉल्ट)",
            ]),
            _ => key,
        }
    }
}
