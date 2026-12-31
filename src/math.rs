//! Local math typesetting. Only rasterize bounded equations on the preview worker.
use std::{ops::Range, sync::LazyLock};

use eframe::egui::{Color32, ColorImage, Context, Vec2};
use latex_rust::{Color, Dim, MathFont, MathStyle, ParseOptions, PngOptions};

use crate::preview::{Preview, PreviewCache};

const MAX_EQUATIONS: usize = 64;
static FONT: LazyLock<Option<MathFont>> = LazyLock::new(|| MathFont::stix_two_math().ok());

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Formula {
    latex: String,
    display: bool,
    ink: Color32,
}

pub type Equation = Preview<Formula>;
pub type Equations = PreviewCache<Formula>;

impl Equation {
    pub fn new(range: Range<usize>, latex: &str, display: bool, ink: Color32) -> Option<Self> {
        let latex = latex.trim();
        if latex.is_empty() || latex.len() > 4096 {
            return None;
        }
        Some(Self {
            range,
            target: Formula {
                latex: latex.to_owned(),
                display,
                ink,
            },
            texture: None,
        })
    }

    pub fn size(&self, width: f32, caret: Option<usize>) -> Option<Vec2> {
        if caret.is_some_and(|i| self.range.start < i && i < self.range.end) {
            return None;
        }
        let size = self.texture.as_ref()?.resolution_vec2() * 0.5;
        let scale = ((width - 4.0) / size.x).min(1.0);
        (scale > 0.0).then_some(size * scale)
    }
}

impl Equations {
    pub fn update(&mut self, ctx: &Context, equations: &mut [Equation]) -> bool {
        self.load(ctx, equations, MAX_EQUATIONS, |target| {
            let formula = target.clone();
            Some(move || formula.render())
        })
    }
}

impl Formula {
    pub fn is_display(&self) -> bool {
        self.display
    }

    fn render(&self) -> Option<ColorImage> {
        let font = FONT.as_ref()?;
        let mut parser = ParseOptions::default();
        parser.max_depth = 48;
        parser.unicode_symbols = true;
        let (ast, _) = latex_rust::parse_with_options(&self.latex, &parser).ok()?;
        let (style, size) = if self.display {
            (MathStyle::Display, 21)
        } else {
            (MathStyle::Text, 18)
        };
        let options = PngOptions {
            font_size_pt: Dim::from_i64(size),
            color: Color::rgb(self.ink.r(), self.ink.g(), self.ink.b()),
            ..Default::default()
        };
        let tree =
            latex_rust::layout_with_em_size_pt(&ast, font, style, &options.font_size_pt).ok()?;
        // At 144 dpi there are two pixels per point. Check before the rasterizer
        // allocates a surface, including explicit dimensions supplied in TeX.
        let pixels = Dim::from_i64(size * 2);
        let w = (&tree.width * &pixels).ceil_to_u32().ok()?;
        let h = ((&tree.height + &tree.depth) * pixels).ceil_to_u32().ok()?;
        if w == 0 || h == 0 || w > 2048 || h > 512 || w * h > 262_144 {
            return None;
        }
        let png = latex_rust::render_png(&tree, font, &options).ok()?;
        let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .ok()?
            .into_rgba8();
        Some(ColorImage::from_rgba_unmultiplied(
            [w as usize, h as usize],
            &image,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_use_local_glyphs_and_bound_the_raster() {
        let render = |latex: &str, display| {
            Equation::new(0..latex.len(), latex, display, Color32::WHITE)
                .and_then(|eq| eq.target.render())
        };
        let inline = render("x^2", false).unwrap();
        let fraction = render(r"\frac{1}{2}", true).unwrap();
        assert!(fraction.height() > inline.height());
        assert!(inline.pixels().iter().any(|p| p.a() > 0));
        for invalid in [
            "",
            r"\frac{",
            r"\unsupportedcommand",
            r"\rule{999999pt}{2pt}",
            &"a".repeat(4097),
        ] {
            assert!(render(invalid, false).is_none(), "{invalid}");
        }
    }
}
