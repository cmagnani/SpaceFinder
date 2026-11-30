use crate::i18n::Translations;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Margin, Shadow, Stroke,
    Visuals,
};
use serde::{Deserialize, Serialize};
use spacefinder_core::{FileTree, LayoutRect, NodeId};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Load native Linux system fonts via `fc-match` (with standard fallback paths)
/// so we don't have to embed ~1.2 MB of default fonts in the binary.
pub fn load_system_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();

    let sans_path = fc_match_font("sans-serif").or_else(|| {
        first_existing(&[
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/cantarell/Cantarell-Regular.otf",
        ])
    });

    let mono_path = fc_match_font("monospace").or_else(|| {
        first_existing(&[
            "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/liberation/LiberationMono-Regular.ttf",
        ])
    });

    if let Some(bytes) = sans_path.and_then(|p| fs::read(p).ok()) {
        fonts
            .font_data
            .insert("sys_sans".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("sys_sans".to_owned());
    }

    if let Some(bytes) = mono_path.and_then(|p| fs::read(p).ok()) {
        fonts
            .font_data
            .insert("sys_mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("sys_mono".to_owned());
        // Also use monospace as fallback for symbols if needed
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("sys_mono".to_owned());
    }

    // Fallback: if monospace wasn't found, reuse sans-serif.
    if fonts
        .families
        .get(&FontFamily::Monospace)
        .map(|v| v.is_empty())
        .unwrap_or(true)
        && fonts.font_data.contains_key("sys_sans")
    {
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("sys_sans".to_owned());
    }

    ctx.set_fonts(fonts);
}

fn fc_match_font(family: &str) -> Option<PathBuf> {
    let out = Command::new("fc-match")
        .args(["-f", "%{file}", family])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    path.is_file().then_some(path)
}

fn first_existing(paths: &[&str]) -> Option<PathBuf> {
    paths.iter().map(PathBuf::from).find(|p| p.is_file())
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ColorMode {
    /// Classic SpaceMonger 1.4 concept with modern harmonious depth palette.
    #[default]
    Depth,
    /// Grouped by file extension category.
    FileType,
    /// Heatmap by last modification time.
    Age,
}

impl ColorMode {
    pub fn short_label<'a>(self, tr: &'a Translations) -> &'a str {
        match self {
            ColorMode::Depth => &tr.color_depth,
            ColorMode::FileType => &tr.color_type,
            ColorMode::Age => &tr.color_age,
        }
    }
}

/// Design tokens for the modern SpaceFinder UI.
#[derive(Copy, Clone)]
pub struct Palette {
    pub bg_canvas: Color32,
    pub bg_panel: Color32,
    pub bg_card: Color32,
    pub bg_elevated: Color32,
    pub bg_hover: Color32,
    pub border_subtle: Color32,
    pub border_tile: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub success: Color32,
}

pub fn palette(theme: ThemeMode) -> Palette {
    match theme {
        ThemeMode::Dark => Palette {
            bg_canvas: Color32::from_rgb(13, 15, 20),
            bg_panel: Color32::from_rgb(19, 22, 30),
            bg_card: Color32::from_rgb(25, 29, 39),
            bg_elevated: Color32::from_rgb(33, 39, 52),
            bg_hover: Color32::from_rgb(43, 50, 66),
            border_subtle: Color32::from_rgb(38, 44, 58),
            border_tile: Color32::from_rgb(12, 14, 19),
            text_primary: Color32::from_rgb(236, 240, 248),
            text_muted: Color32::from_rgb(142, 152, 172),
            accent: Color32::from_rgb(99, 102, 241),      // Indigo 500
            accent_soft: Color32::from_rgb(44, 49, 88),
            danger: Color32::from_rgb(239, 68, 68),
            warning: Color32::from_rgb(245, 158, 11),
            success: Color32::from_rgb(16, 185, 129),
        },
        ThemeMode::Light => Palette {
            bg_canvas: Color32::from_rgb(241, 244, 249),
            bg_panel: Color32::from_rgb(250, 251, 253),
            bg_card: Color32::from_rgb(255, 255, 255),
            bg_elevated: Color32::from_rgb(236, 240, 247),
            bg_hover: Color32::from_rgb(225, 231, 242),
            border_subtle: Color32::from_rgb(216, 222, 233),
            border_tile: Color32::from_rgb(255, 255, 255),
            text_primary: Color32::from_rgb(22, 28, 38),
            text_muted: Color32::from_rgb(100, 112, 132),
            accent: Color32::from_rgb(79, 70, 229),       // Indigo 600
            accent_soft: Color32::from_rgb(224, 231, 255),
            danger: Color32::from_rgb(220, 38, 38),
            warning: Color32::from_rgb(217, 119, 6),
            success: Color32::from_rgb(5, 150, 105),
        },
    }
}

/// Apply our modern design system (colors, radii, spacing, typography) to egui.
pub fn apply_modern_style(ctx: &egui::Context, mode: ThemeMode) {
    let p = palette(mode);
    let mut visuals = match mode {
        ThemeMode::Dark => Visuals::dark(),
        ThemeMode::Light => Visuals::light(),
    };

    visuals.panel_fill = p.bg_panel;
    visuals.window_fill = p.bg_card;
    visuals.faint_bg_color = p.bg_elevated;
    visuals.extreme_bg_color = p.bg_canvas;
    visuals.override_text_color = Some(p.text_primary);
    visuals.hyperlink_color = p.accent;
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if mode == ThemeMode::Dark { 110 } else { 35 }),
    };
    visuals.popup_shadow = visuals.window_shadow;
    visuals.menu_corner_radius = CornerRadius::same(8);

    // Subtle, modern button & widget styling
    visuals.widgets.noninteractive.bg_fill = p.bg_panel;
    visuals.widgets.noninteractive.weak_bg_fill = p.bg_elevated;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = p.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::TRANSPARENT);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = p.bg_hover;
    visuals.widgets.hovered.weak_bg_fill = p.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.active.weak_bg_fill = p.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = p.bg_hover;
    visuals.widgets.open.weak_bg_fill = p.bg_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.window_margin = Margin::same(14);
    style.spacing.interact_size.y = 28.0;
    ctx.set_style(style);
}

/// Curated Tailwind/Radix-inspired depth palette (Dark mode).
const DEPTH_PALETTE_DARK: &[Color32] = &[
    Color32::from_rgb(30, 35, 48),  // depth 0: deep slate
    Color32::from_rgb(47, 73, 118), // depth 1: royal slate-blue
    Color32::from_rgb(38, 96, 102), // depth 2: deep teal
    Color32::from_rgb(46, 102, 74), // depth 3: emerald pine
    Color32::from_rgb(122, 92, 46), // depth 4: warm amber
    Color32::from_rgb(128, 66, 74), // depth 5: muted rose
    Color32::from_rgb(92, 66, 126), // depth 6: soft violet
    Color32::from_rgb(56, 86, 116), // depth 7: steel sky
    Color32::from_rgb(88, 78, 98),  // depth 8: mauve slate
];

/// Curated soft pastel depth palette (Light mode, modern SpaceMonger 1.4).
const DEPTH_PALETTE_LIGHT: &[Color32] = &[
    Color32::from_rgb(226, 232, 240), // depth 0: slate-200
    Color32::from_rgb(191, 219, 254), // depth 1: blue-200
    Color32::from_rgb(153, 246, 228), // depth 2: teal-200
    Color32::from_rgb(187, 247, 208), // depth 3: green-200
    Color32::from_rgb(253, 230, 138), // depth 4: amber-200
    Color32::from_rgb(254, 205, 211), // depth 5: rose-200
    Color32::from_rgb(221, 214, 254), // depth 6: violet-200
    Color32::from_rgb(186, 230, 253), // depth 7: sky-200
    Color32::from_rgb(254, 215, 170), // depth 8: orange-200
];

pub fn free_space_color(theme: ThemeMode) -> Color32 {
    match theme {
        ThemeMode::Dark => Color32::from_rgb(24, 34, 33),
        ThemeMode::Light => Color32::from_rgb(228, 240, 235),
    }
}

pub fn fill_color_for_rect(
    tree: &FileTree,
    lr: &LayoutRect,
    mode: ColorMode,
    theme: ThemeMode,
) -> Color32 {
    if lr.is_free_space {
        return free_space_color(theme);
    }
    let Some(id) = lr.node_id else {
        return free_space_color(theme);
    };

    match mode {
        ColorMode::Depth => {
            let pal = match theme {
                ThemeMode::Dark => DEPTH_PALETTE_DARK,
                ThemeMode::Light => DEPTH_PALETTE_LIGHT,
            };
            let base = pal[(lr.depth as usize) % pal.len()];
            if lr.is_dir {
                darken(base, if theme == ThemeMode::Dark { 0.80 } else { 0.94 })
            } else {
                base
            }
        }
        ColorMode::FileType => {
            if lr.is_dir {
                return match theme {
                    ThemeMode::Dark => Color32::from_rgb(26, 30, 40),
                    ThemeMode::Light => Color32::from_rgb(232, 236, 244),
                };
            }
            color_by_extension(tree.extension(id), theme)
        }
        ColorMode::Age => {
            if lr.is_dir {
                return match theme {
                    ThemeMode::Dark => Color32::from_rgb(26, 30, 40),
                    ThemeMode::Light => Color32::from_rgb(232, 236, 244),
                };
            }
            color_by_age(tree.node(id).mtime_secs, theme)
        }
    }
}

pub fn header_color_for_dir(base: Color32, theme: ThemeMode) -> Color32 {
    match theme {
        ThemeMode::Dark => lighten(base, 1.24),
        ThemeMode::Light => darken(base, 0.91),
    }
}

pub fn text_color_for_bg(bg: Color32) -> Color32 {
    let luma = 0.299 * (bg.r() as f32) + 0.587 * (bg.g() as f32) + 0.114 * (bg.b() as f32);
    if luma > 152.0 {
        Color32::from_rgb(18, 24, 34)
    } else {
        Color32::from_rgb(241, 245, 252)
    }
}

pub fn muted_text_color_for_bg(bg: Color32) -> Color32 {
    let luma = 0.299 * (bg.r() as f32) + 0.587 * (bg.g() as f32) + 0.114 * (bg.b() as f32);
    if luma > 152.0 {
        Color32::from_rgba_unmultiplied(18, 24, 34, 175)
    } else {
        Color32::from_rgba_unmultiplied(241, 245, 252, 180)
    }
}

fn color_by_extension(ext: Option<&str>, theme: ThemeMode) -> Color32 {
    let ext = ext.unwrap_or("").to_ascii_lowercase();
    let (dark, light) = match ext.as_str() {
        // Video (rose)
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "flv" | "wmv" | "m4v" => (
            Color32::from_rgb(159, 54, 96),
            Color32::from_rgb(253, 164, 175),
        ),
        // Audio (violet)
        "mp3" | "flac" | "wav" | "ogg" | "opus" | "aac" | "m4a" => (
            Color32::from_rgb(112, 68, 168),
            Color32::from_rgb(216, 180, 254),
        ),
        // Images (cyan/sky)
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "tiff" | "psd" | "xcf" | "raw" => (
            Color32::from_rgb(36, 118, 146),
            Color32::from_rgb(165, 243, 252),
        ),
        // Archives & Disk Images (amber)
        "zip" | "tar" | "gz" | "xz" | "zst" | "bz2" | "7z" | "rar" | "iso" | "img" | "qcow2" | "vdi" | "vmdk" => (
            Color32::from_rgb(162, 104, 36),
            Color32::from_rgb(253, 212, 132),
        ),
        // Code & Config (emerald)
        "rs" | "c" | "cpp" | "h" | "hpp" | "py" | "js" | "ts" | "tsx" | "jsx" | "go" | "java"
        | "kt" | "sh" | "json" | "toml" | "yaml" | "yml" | "xml" | "html" | "css" | "sql" => (
            Color32::from_rgb(38, 124, 86),
            Color32::from_rgb(167, 243, 208),
        ),
        // Documents (indigo/blue)
        "pdf" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "epub" => (
            Color32::from_rgb(59, 92, 168),
            Color32::from_rgb(191, 219, 254),
        ),
        // Executables / Libraries / Packages (red-coral)
        "so" | "a" | "o" | "dll" | "exe" | "appimage" | "deb" | "rpm" | "pkg" | "bin" | "wasm" => (
            Color32::from_rgb(154, 64, 64),
            Color32::from_rgb(254, 202, 202),
        ),
        // Default / Other (slate)
        _ => (
            Color32::from_rgb(68, 76, 92),
            Color32::from_rgb(203, 213, 225),
        ),
    };
    match theme {
        ThemeMode::Dark => dark,
        ThemeMode::Light => light,
    }
}

fn color_by_age(mtime_secs: i64, theme: ThemeMode) -> Color32 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let age_days = ((now - mtime_secs).max(0) / 86_400) as u64;

    let (dark, light) = match age_days {
        0..=1 => (
            Color32::from_rgb(28, 134, 96),
            Color32::from_rgb(167, 243, 208),
        ),
        2..=7 => (
            Color32::from_rgb(34, 118, 144),
            Color32::from_rgb(165, 243, 252),
        ),
        8..=30 => (
            Color32::from_rgb(60, 92, 162),
            Color32::from_rgb(191, 219, 254),
        ),
        31..=180 => (
            Color32::from_rgb(148, 108, 42),
            Color32::from_rgb(253, 230, 138),
        ),
        181..=365 => (
            Color32::from_rgb(156, 76, 54),
            Color32::from_rgb(254, 202, 180),
        ),
        _ => (
            Color32::from_rgb(108, 56, 78),
            Color32::from_rgb(245, 194, 212),
        ),
    };
    match theme {
        ThemeMode::Dark => dark,
        ThemeMode::Light => light,
    }
}

pub fn darken(c: Color32, factor: f32) -> Color32 {
    Color32::from_rgb(
        ((c.r() as f32) * factor).clamp(0.0, 255.0) as u8,
        ((c.g() as f32) * factor).clamp(0.0, 255.0) as u8,
        ((c.b() as f32) * factor).clamp(0.0, 255.0) as u8,
    )
}

pub fn lighten(c: Color32, factor: f32) -> Color32 {
    Color32::from_rgb(
        ((c.r() as f32) * factor).clamp(0.0, 255.0) as u8,
        ((c.g() as f32) * factor).clamp(0.0, 255.0) as u8,
        ((c.b() as f32) * factor).clamp(0.0, 255.0) as u8,
    )
}

pub fn category_legend<'a>(
    mode: ColorMode,
    theme: ThemeMode,
    tr: &'a Translations,
) -> Vec<(&'a str, Color32)> {
    match mode {
        ColorMode::Depth => Vec::new(),
        ColorMode::FileType => vec![
            (&tr.legend_video, color_by_extension(Some("mp4"), theme)),
            (&tr.legend_audio, color_by_extension(Some("mp3"), theme)),
            (&tr.legend_images, color_by_extension(Some("png"), theme)),
            (&tr.legend_archives, color_by_extension(Some("zip"), theme)),
            (&tr.legend_code, color_by_extension(Some("rs"), theme)),
            (&tr.legend_docs, color_by_extension(Some("pdf"), theme)),
            (&tr.legend_binaries, color_by_extension(Some("so"), theme)),
            (&tr.legend_other, color_by_extension(None, theme)),
        ],
        ColorMode::Age => {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            vec![
                (&tr.legend_age_24h, color_by_age(now, theme)),
                (&tr.legend_age_7d, color_by_age(now - 3 * 86_400, theme)),
                (&tr.legend_age_30d, color_by_age(now - 15 * 86_400, theme)),
                (&tr.legend_age_6m, color_by_age(now - 90 * 86_400, theme)),
                (&tr.legend_age_1y, color_by_age(now - 240 * 86_400, theme)),
                (&tr.legend_age_old, color_by_age(now - 500 * 86_400, theme)),
            ]
        }
    }
}

pub fn is_node_in_set(id: Option<NodeId>, set: &std::collections::HashSet<NodeId>) -> bool {
    id.map(|nid| set.contains(&nid)).unwrap_or(false)
}
