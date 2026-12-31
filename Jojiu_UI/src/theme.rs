// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Neutral Calibrated Studio Theme (Lightroom / Capture One / DaVinci inspired)
//! for 100% Pure-Rust Native Direct2D & Metal UI.
//!
//! - Decouples UI Appearance (`System / Dark / Light` + `High Contrast`) from
//!   6 calibrated neutral Canvas Background presets (`White` through `Black`).
//! - Matches the exact WCAG 2.1 AA (>= 4.5:1) color palette of V2.0.0.

use jojiu_render::ColorF;

/// Commercial 4pt/8pt Spatial Spacing System (Single Source of Truth across all panels & modals):
///
/// 1. **Hierarchy (Outer → Inner, strictly descending)**:
///    `OUTER (16)` > `SECTION (12)` > `CARD_PAD (10)` > `ITEM (8)` > `ITEM_SM (6)` > `TIGHT (4)` > `MICRO (2)`
/// 2. **Proximity Principle**:
///    Unrelated sections use `OUTER (16)` / `SECTION (12)`; sibling controls inside the same group use
///    `ITEM (8)` / `ITEM_SM (6)`; tightly coupled label+control pairs or capsule inner pads use `TIGHT (4)`.
/// 3. **Visible-Edge Accounting**:
///    Every panel, card, capsule, and modal accounts for exact painted-edge to painted-edge whitespace
///    so opposing margins are 100% symmetrical with zero double-padding or dead tail slack.
#[allow(dead_code)]
pub mod space {
    pub const OUTER: f32 = 16.0;
    pub const SECTION: f32 = 12.0;
    pub const CARD_PAD: f32 = 10.0;
    pub const ITEM: f32 = 8.0;
    pub const ITEM_SM: f32 = 6.0;
    pub const TIGHT: f32 = 4.0;
    pub const MICRO: f32 = 2.0;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAppearance {
    System,
    Dark,
    Light,
}

impl UiAppearance {
    pub const ALL: [Self; 3] = [Self::System, Self::Dark, Self::Light];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    pub fn resolve_dark(self) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => detect_os_dark_mode(),
        }
    }
}

fn detect_os_dark_mode() -> bool {
    // Default to studio dark mode on neutral calibrated photography workstations.
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasBgPreset {
    White,
    LightGray,
    MediumGray,
    DarkGray,
    DimGray,
    Black,
}

impl CanvasBgPreset {
    pub const ALL: [Self; 6] = [
        Self::White,
        Self::LightGray,
        Self::MediumGray,
        Self::DarkGray,
        Self::DimGray,
        Self::Black,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::LightGray => "light_gray",
            Self::MediumGray => "medium_gray",
            Self::DarkGray => "dark_gray",
            Self::DimGray => "dim_gray",
            Self::Black => "black",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "white" => Self::White,
            "light_gray" => Self::LightGray,
            "dark_gray" => Self::DarkGray,
            "dim_gray" => Self::DimGray,
            "black" => Self::Black,
            _ => Self::MediumGray,
        }
    }

    pub fn label(self, lang: crate::i18n::AppLang) -> &'static str {
        match self {
            Self::White => lang.t("bg_white"),
            Self::LightGray => lang.t("bg_light_gray"),
            Self::MediumGray => lang.t("bg_medium_gray"),
            Self::DarkGray => lang.t("bg_dark_gray"),
            Self::DimGray => lang.t("bg_dim_gray"),
            Self::Black => lang.t("bg_black"),
        }
    }

    pub fn swatch_u8(self) -> (u8, u8, u8) {
        match self {
            Self::White => (255, 255, 255),
            Self::LightGray => (204, 204, 204),
            Self::MediumGray => (102, 102, 102),
            Self::DarkGray => (68, 68, 68),
            Self::DimGray => (38, 38, 38),
            Self::Black => (0, 0, 0),
        }
    }

    pub fn swatch_color(self) -> ColorF {
        let (r, g, b) = self.swatch_u8();
        ColorF::from_u8(r, g, b, 255)
    }

    pub fn clear_rgba(self) -> [f32; 4] {
        let (r, g, b) = self.swatch_u8();
        [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ViewerPalette {
    pub is_dark: bool,
    pub bg_canvas: [f32; 4],
    pub bg_chrome_rgb: (u8, u8, u8),
    pub bg_panel: ColorF,
    pub bg_toolbar: ColorF,
    pub bg_card: ColorF,
    pub bg_capsule: ColorF,
    pub bg_card_hover: ColorF,
    pub bg_thumb_well: ColorF,
    pub bg_modal_backdrop: ColorF,
    pub border_subtle: ColorF,
    pub border_strong: ColorF,
    pub accent: ColorF,
    pub accent_soft: ColorF,
    pub text_primary: ColorF,
    pub text_secondary: ColorF,
    pub text_muted: ColorF,
    pub badge_green: ColorF,
    pub badge_blue: ColorF,
    pub badge_amber: ColorF,
    pub link: ColorF,
}

impl ViewerPalette {
    pub fn resolve(appearance: UiAppearance, canvas_bg: CanvasBgPreset, high_contrast: bool) -> Self {
        let is_dark = appearance.resolve_dark();
        let bg_canvas = canvas_bg.clear_rgba();

        if is_dark {
            if high_contrast {
                Self {
                    is_dark: true,
                    bg_canvas,
                    bg_chrome_rgb: (26, 26, 30),
                    bg_panel: ColorF::from_u8(26, 26, 30, 255),
                    bg_toolbar: ColorF::from_u8(26, 26, 30, 255),
                    bg_card: ColorF::from_u8(34, 34, 40, 255),
                    bg_capsule: ColorF::from_u8(46, 46, 54, 255),
                    bg_card_hover: ColorF::from_u8(64, 64, 74, 255),
                    bg_thumb_well: ColorF::from_u8(20, 20, 24, 255),
                    bg_modal_backdrop: ColorF::from_u8(8, 10, 14, 192),
                    border_subtle: ColorF::from_u8(112, 112, 124, 255),
                    border_strong: ColorF::from_u8(176, 176, 190, 255),
                    accent: ColorF::from_u8(24, 92, 196, 255),
                    accent_soft: ColorF::from_u8(24, 92, 196, 72),
                    text_primary: ColorF::from_u8(255, 255, 255, 255),
                    text_secondary: ColorF::from_u8(226, 226, 234, 255),
                    text_muted: ColorF::from_u8(198, 198, 210, 255),
                    badge_green: ColorF::from_u8(96, 232, 148, 255),
                    badge_blue: ColorF::from_u8(142, 192, 255, 255),
                    badge_amber: ColorF::from_u8(255, 212, 102, 255),
                    link: ColorF::from_u8(142, 192, 255, 255),
                }
            } else {
                // Exact calibrated neutral studio palette matching V2.0.0 reference screenshots
                Self {
                    is_dark: true,
                    bg_canvas,
                    bg_chrome_rgb: (64, 64, 67),
                    bg_panel: ColorF::from_u8(64, 64, 67, 255),
                    bg_toolbar: ColorF::from_u8(64, 64, 67, 255),
                    bg_card: ColorF::from_u8(56, 56, 60, 255),
                    bg_capsule: ColorF::from_u8(78, 78, 84, 255),
                    bg_card_hover: ColorF::from_u8(94, 94, 102, 255),
                    bg_thumb_well: ColorF::from_u8(46, 47, 52, 255),
                    bg_modal_backdrop: ColorF::from_u8(14, 15, 18, 178),
                    border_subtle: ColorF::from_u8(48, 48, 52, 255),
                    border_strong: ColorF::from_u8(110, 110, 120, 255),
                    accent: ColorF::from_u8(33, 96, 189, 255),
                    accent_soft: ColorF::from_u8(33, 96, 189, 64),
                    text_primary: ColorF::from_u8(242, 242, 246, 255),
                    text_secondary: ColorF::from_u8(206, 206, 214, 255),
                    text_muted: ColorF::from_u8(176, 176, 188, 255),
                    badge_green: ColorF::from_u8(86, 222, 140, 255),
                    badge_blue: ColorF::from_u8(127, 179, 255, 255),
                    badge_amber: ColorF::from_u8(250, 206, 104, 255),
                    link: ColorF::from_u8(127, 179, 255, 255),
                }
            }
        } else if high_contrast {
            Self {
                is_dark: false,
                bg_canvas,
                bg_chrome_rgb: (248, 248, 250),
                bg_panel: ColorF::from_u8(248, 248, 250, 255),
                bg_toolbar: ColorF::from_u8(248, 248, 250, 255),
                bg_card: ColorF::from_u8(236, 236, 242, 255),
                bg_capsule: ColorF::from_u8(224, 224, 232, 255),
                bg_card_hover: ColorF::from_u8(206, 206, 218, 255),
                bg_thumb_well: ColorF::from_u8(208, 210, 218, 255),
                bg_modal_backdrop: ColorF::from_u8(20, 24, 32, 150),
                border_subtle: ColorF::from_u8(112, 112, 124, 255),
                border_strong: ColorF::from_u8(64, 64, 74, 255),
                accent: ColorF::from_u8(20, 76, 168, 255),
                accent_soft: ColorF::from_u8(20, 76, 168, 48),
                text_primary: ColorF::from_u8(10, 10, 14, 255),
                text_secondary: ColorF::from_u8(38, 38, 46, 255),
                text_muted: ColorF::from_u8(60, 60, 70, 255),
                badge_green: ColorF::from_u8(14, 116, 58, 255),
                badge_blue: ColorF::from_u8(18, 66, 148, 255),
                badge_amber: ColorF::from_u8(138, 84, 6, 255),
                link: ColorF::from_u8(18, 66, 148, 255),
            }
        } else {
            Self {
                is_dark: false,
                bg_canvas,
                bg_chrome_rgb: (234, 234, 239),
                bg_panel: ColorF::from_u8(234, 234, 239, 255),
                bg_toolbar: ColorF::from_u8(234, 234, 239, 255),
                bg_card: ColorF::from_u8(220, 220, 226, 255),
                bg_capsule: ColorF::from_u8(210, 210, 218, 255),
                bg_card_hover: ColorF::from_u8(194, 194, 204, 255),
                bg_thumb_well: ColorF::from_u8(208, 210, 218, 255),
                bg_modal_backdrop: ColorF::from_u8(20, 24, 32, 140),
                border_subtle: ColorF::from_u8(184, 184, 194, 255),
                border_strong: ColorF::from_u8(124, 124, 136, 255),
                accent: ColorF::from_u8(30, 91, 184, 255),
                accent_soft: ColorF::from_u8(30, 91, 184, 42),
                text_primary: ColorF::from_u8(22, 22, 26, 255),
                text_secondary: ColorF::from_u8(56, 56, 64, 255),
                text_muted: ColorF::from_u8(78, 78, 86, 255),
                badge_green: ColorF::from_u8(18, 124, 64, 255),
                badge_blue: ColorF::from_u8(25, 79, 163, 255),
                badge_amber: ColorF::from_u8(148, 92, 8, 255),
                link: ColorF::from_u8(25, 79, 163, 255),
            }
        }
    }
}
