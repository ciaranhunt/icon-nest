//! Desktop material parameters in unpremultiplied sRGB. GPUI composites these
//! over the transparent monitor window. No wallpaper texture is available.
use crate::theme::{ThemePalette, readable_text_color};
use icon_nest_domain::FenceAppearance;

pub type Color = [u8; 4];

#[derive(Clone, Copy, Debug)]
pub struct Glass {
    pub face: [Color; 2],
    pub rim: Color,
    pub reflection: Color,
    pub ink: Color,
    pub backing: Color,
    pub radius: f32,
}

impl Glass {
    pub fn fence(appearance: &FenceAppearance, height: f32, active: bool, contrast: bool) -> Self {
        let radius = appearance.corner_radius.min(height / 2.0);
        if contrast {
            return Self {
                face: [[0, 0, 0, 255]; 2],
                rim: [255; 4],
                reflection: [0; 4],
                ink: [255; 4],
                backing: [0, 0, 0, 255],
                radius,
            };
        }
        let palette = ThemePalette::default();
        let ink = readable_text_color(appearance, palette);
        let light_ink = ink == palette.text_primary;
        let [r, g, b] = appearance.background_rgb;
        let alpha = (appearance.opacity * 255.0).round() as u8;
        let lift = if active { 36 } else { 23 };
        let face = [
            [
                r.saturating_add(lift),
                g.saturating_add(lift),
                b.saturating_add(lift),
                alpha,
            ],
            [r, g, b, alpha],
        ];

        // Bound each background channel against white or black wallpaper.
        // Only reinforce text locally, leaving open areas at the chosen alpha.
        let opacity = f32::from(alpha) / 255.0;
        let extreme = if light_ink {
            let brightest = f32::from(r.max(g).max(b).saturating_add(lift));
            opacity * brightest + (1.0 - opacity) * 255.0
        } else {
            255.0 - opacity * f32::from(r.min(g).min(b))
        };
        let strength = (1.0 - 103.0 / extreme.max(1.0)).clamp(0.0, 1.0);
        let neutral = if light_ink { 0 } else { 255 };
        Self {
            face,
            rim: [238, 248, 255, if active { 188 } else { 110 }],
            reflection: [255, 255, 255, if active { 230 } else { 165 }],
            ink,
            backing: [neutral, neutral, neutral, (strength * 255.0).ceil() as u8],
            radius,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn over(fg: Color, bg: Color) -> Color {
        let a = f32::from(fg[3]) / 255.0;
        let mut result = [255; 4];
        for i in 0..3 {
            result[i] = (f32::from(fg[i]) * a + f32::from(bg[i]) * (1.0 - a)).round() as u8;
        }
        result
    }

    fn luminance(color: Color) -> f32 {
        let linear = color.map(|c| {
            let v = f32::from(c) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
    }

    #[test]
    fn labels_keep_contrast_over_synthetic_wallpapers() {
        for background_rgb in [
            [30, 41, 59],
            [255; 3],
            [0; 3],
            [150; 3],
            [151; 3],
            [0, 255, 0],
            [255, 0, 0],
        ] {
            for opacity in [0.1, 0.4, 0.72, 0.9, 1.0] {
                let appearance = FenceAppearance {
                    background_rgb,
                    opacity,
                    corner_radius: 32.0,
                };
                for active in [false, true] {
                    let glass = Glass::fence(&appearance, 36.0, active, false);
                    assert_eq!(glass.radius, 18.0);
                    for face in glass.face {
                        let dark = over(face, [0; 4]);
                        let light = over(face, [255; 4]);
                        assert_eq!(dark == light, opacity == 1.0);
                        for bg in [dark, light] {
                            let a = luminance(glass.ink);
                            let b = luminance(over(glass.backing, bg));
                            assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn high_contrast_ignores_translucency_and_highlights() {
        let glass = Glass::fence(&FenceAppearance::default(), 200.0, true, true);
        assert_eq!(glass.face, [[0, 0, 0, 255]; 2]);
        assert_eq!(glass.rim, glass.ink);
        assert_eq!(glass.reflection[3], 0);
    }
}
