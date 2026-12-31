//! Appearance is a view preference. Stored Markdown colors keep the same names.
use eframe::egui::{Color32, Ui};

pub const COLOR_NAMES: [&str; 9] = [
    "blue", "green", "orange", "red", "purple", "gray", "brown", "yellow", "pink",
];

pub struct Palette {
    pub paper: Color32,
    pub surface: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub selection: Color32,
    pub ink: Color32,
    pub secondary: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub code: Color32,
    pub code_bg: Color32,
    pub notice: Color32,
    pub notice_bg: Color32,
    pub colors: [Color32; COLOR_NAMES.len()],
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const LIGHT: Palette = Palette {
    paper: Color32::WHITE,
    surface: rgb(247, 247, 250),
    border: rgb(225, 225, 233),
    hover: rgb(234, 235, 241),
    selected: rgb(234, 231, 253),
    selection: rgb(216, 209, 255),
    ink: rgb(38, 41, 51),
    secondary: rgb(76, 79, 96),
    muted: rgb(99, 103, 121),
    accent: rgb(91, 72, 192),
    code: rgb(144, 54, 83),
    code_bg: rgb(248, 241, 244),
    notice: rgb(137, 65, 18),
    notice_bg: rgb(255, 246, 233),
    colors: [
        rgb(38, 98, 188),
        rgb(14, 119, 87),
        rgb(168, 77, 14),
        rgb(195, 47, 69),
        rgb(130, 65, 180),
        rgb(99, 103, 121),
        rgb(134, 83, 59),
        rgb(144, 104, 0),
        rgb(175, 53, 119),
    ],
};

pub const DARK: Palette = Palette {
    paper: rgb(30, 31, 36),
    surface: rgb(37, 38, 45),
    border: rgb(59, 60, 71),
    hover: rgb(49, 51, 60),
    selected: rgb(59, 53, 87),
    selection: rgb(78, 68, 128),
    ink: rgb(237, 237, 244),
    secondary: rgb(206, 207, 221),
    muted: rgb(170, 173, 194),
    accent: rgb(190, 177, 255),
    code: rgb(255, 170, 192),
    code_bg: rgb(60, 42, 52),
    notice: rgb(255, 209, 153),
    notice_bg: rgb(65, 47, 33),
    colors: [
        rgb(132, 185, 255),
        rgb(101, 215, 171),
        rgb(255, 173, 107),
        rgb(255, 139, 150),
        rgb(203, 160, 255),
        rgb(170, 173, 194),
        rgb(219, 168, 146),
        rgb(244, 202, 89),
        rgb(252, 151, 206),
    ],
};

pub fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

pub fn colors(ui: &Ui) -> &'static Palette {
    palette(ui.visuals().dark_mode)
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let luminance = |color| {
        let c = eframe::egui::Rgba::from(color);
        0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b() + 0.05
    };
    let ratio = luminance(a) / luminance(b);
    ratio.max(1.0 / ratio)
}

impl Palette {
    pub fn highlight(&self, index: usize) -> Color32 {
        self.paper.lerp_to_gamma(self.colors[index], 0.18)
    }

    // Syntax themes have their own backgrounds. Keep comments and punctuation
    // legible on the actual code surface in both appearances.
    pub fn token_color(&self, mut color: Color32) -> Color32 {
        while contrast(color, self.surface) < 4.5 {
            color = color.lerp_to_gamma(self.ink, 0.15);
        }
        color
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_editor_colors_stay_legible_in_both_themes() {
        for p in [&LIGHT, &DARK] {
            for color in [p.ink, p.secondary, p.muted, p.accent]
                .into_iter()
                .chain(p.colors)
            {
                assert!(contrast(color, p.paper) >= 4.5, "{color:?}");
            }
            assert!(contrast(p.muted, p.surface) >= 4.5);
            assert!(contrast(p.accent, p.selected) >= 4.5);
            assert!(contrast(p.code, p.code_bg) >= 4.5);
            assert!(contrast(p.notice, p.notice_bg) >= 4.5);
            assert!(contrast(p.token_color(p.surface), p.surface) >= 4.5);
        }
    }
}
