//! Desktop material parameters in unpremultiplied sRGB. GPUI composites these
//! over a transparent monitor window. Coordinates are always logical pixels.
use crate::theme::{ThemePalette, readable_text_color};
use icon_nest_domain::FenceAppearance;

pub type Color = [u8; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    pub face: [Color; 2],
    pub rim: Color,
    pub high_contrast: bool,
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
                high_contrast: true,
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
        let lift = if active { 78 } else { 56 };
        let shade = if light_ink { 0 } else { 32 };
        let face = [
            [
                r.saturating_add(lift),
                g.saturating_add(lift),
                b.saturating_add(lift),
                alpha,
            ],
            [
                r.saturating_sub(shade),
                g.saturating_sub(shade),
                b.saturating_sub(shade),
                alpha,
            ],
        ];

        // Bound each background channel against white or black wallpaper.
        // Only reinforce text locally, leaving open areas at the chosen alpha.
        let opacity = f32::from(alpha) / 255.0;
        let extreme = if light_ink {
            let brightest = f32::from(r.max(g).max(b).saturating_add(lift));
            opacity * brightest + (1.0 - opacity) * 255.0
        } else {
            255.0 - opacity * f32::from(r.min(g).min(b).saturating_sub(shade))
        };
        let strength = (1.0 - 103.0 / extreme.max(1.0)).clamp(0.0, 1.0);
        let neutral = if light_ink { 0 } else { 255 };
        Self {
            face,
            rim: [238, 248, 255, if active { 188 } else { 110 }],
            high_contrast: false,
            ink,
            backing: [neutral, neutral, neutral, (strength * 255.0).ceil() as u8],
            radius,
        }
    }
}

/// Mapping from overlay-local logical pixels to a shared wallpaper thumbnail.
/// Fill crops around the monitor center. Taskbar offsets use physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    offset: [f32; 2],
    step: [f32; 2],
}

impl Projection {
    pub fn new(monitor: &icon_nest_domain::MonitorSnapshot, aspect: f32, fill: bool) -> Self {
        let bounds = monitor.bounds;
        let (w, h) = (bounds.width as f32, bounds.height as f32);
        let (dw, dh) = if fill {
            (w.max(h * aspect), h.max(w / aspect))
        } else {
            (w, h)
        };
        Self {
            offset: [
                ((monitor.work_area.x - bounds.x) as f32 + (dw - w) * 0.5) / dw,
                ((monitor.work_area.y - bounds.y) as f32 + (dh - h) * 0.5) / dh,
            ],
            step: [monitor.scale_factor / dw, monitor.scale_factor / dh],
        }
    }

    pub fn uv(self, x: f32, y: f32) -> [f32; 2] {
        [
            self.offset[0] + x * self.step[0],
            self.offset[1] + y * self.step[1],
        ]
    }
}

impl Glass {
    /// Evaluate the rounded lens in logical coordinates. The normal bends
    /// samples toward the center near the bevel, leaving the interior stable.
    /// Returns straight-alpha RGBA, including a local fallback for no source.
    pub fn pixel(
        self,
        width: f32,
        height: f32,
        x: f32,
        y: f32,
        sample: impl FnOnce(f32, f32) -> Option<[u8; 3]>,
    ) -> Color {
        let [base, dark] = self.face;
        if self.high_contrast {
            return base;
        }
        let (u, v) = (x / width, y / height);
        let (dx, dy) = (x - width * 0.5, y - height * 0.5);
        let (qx, qy) = (
            dx.abs() - width * 0.5 + self.radius,
            dy.abs() - height * 0.5 + self.radius,
        );
        let (ax, ay) = (qx.max(0.0), qy.max(0.0));
        let len = (ax * ax + ay * ay).sqrt();
        let distance = self.radius - len - qx.max(qy).min(0.0);
        let (nx, ny) = if len > 0.0 {
            (ax / len, ay / len)
        } else if qx > qy {
            (1.0, 0.0)
        } else {
            (0.0, 1.0)
        };
        let (nx, ny) = (nx * dx.signum(), ny * dy.signum());
        let depth = (height * 0.4).min(22.0);
        let edge = (1.0 - distance / depth).clamp(0.0, 1.0);
        let bend = depth * 0.65 * edge * edge;
        let light = (-0.55 * nx - 0.83 * ny).max(0.0);
        let glint = edge * edge * (0.2 + 0.8 * light);
        let sweep = (1.0 - (u * 0.58 + v - 0.32).abs() * 2.8).max(0.0);
        // Composite a single continuous title strip inside the rounded sprite.
        // Only the underlying wallpaper may vary horizontally across controls.
        let header = y < icon_nest_domain::TITLE_BAR_HEIGHT;
        let shade = if header {
            0.5
        } else {
            (0.55 * (1.0 - v) + 0.22 * sweep * sweep + glint).clamp(0.0, 1.0)
        };
        let tint = base[3] as f32 / 255.0;
        let wallpaper = if tint < 1.0 {
            sample(x - nx * bend, y - ny * bend)
        } else {
            None
        };
        // Combine the material and part of the refracted image into one
        // sprite, keeping some real desktop transmission below the tint.
        let weight = if wallpaper.is_some() {
            (1.0 - tint) * 0.78
        } else {
            0.0
        };
        let rgb = wallpaper.unwrap_or_default();
        let backing = if header {
            f32::from(self.backing[3]) / 255.0
        } else {
            0.0
        };
        let alpha = (tint + weight) * (1.0 - backing) + backing;
        let mut out = [0, 0, 0, (alpha * 255.0).round() as u8];
        for c in 0..3 {
            let color = dark[c] as f32 + (base[c] - dark[c]) as f32 * shade;
            let channel = (color * tint + rgb[c] as f32 * weight) * (1.0 - backing)
                + self.backing[c] as f32 * backing;
            out[c] = (channel / alpha.max(0.001)).round() as u8;
        }
        out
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
        assert!(glass.high_contrast);
    }
}

#[cfg(test)]
mod lens_tests {
    use super::*;
    use icon_nest_domain::{MonitorSnapshot, PixelRect};

    #[test]
    fn header_has_one_tint_and_alpha_across_controls() {
        for height in [36.0, 200.0] {
            for active in [false, true] {
                let glass = Glass::fence(&FenceAppearance::default(), height, active, false);
                for sample in [None, Some([255; 3]), Some([0; 3])] {
                    for y in [6.0, 18.0, 29.0] {
                        let pixel = |x| glass.pixel(320.0, height, x, y, |_, _| sample);
                        for x in [12.0, 60.0, 272.0, 298.0] {
                            assert_eq!(pixel(x), pixel(160.0));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn center_stays_registered_and_bevel_refracts_inward() {
        let glass = Glass::fence(&FenceAppearance::default(), 200.0, false, false);
        for (x, y) in [
            (160.0, 100.0),
            (1.0, 100.0),
            (319.0, 100.0),
            (160.0, 199.0),
            (5.0, 5.0),
        ] {
            let pixel = glass.pixel(320.0, 200.0, x, y, |sx, sy| {
                if x == 160.0 {
                    assert_eq!(sx, x)
                } else {
                    assert!((sx - 160.0).abs() < (x - 160.0).abs())
                }
                if y == 100.0 {
                    assert_eq!(sy, y)
                } else {
                    assert!((sy - 100.0).abs() < (y - 100.0).abs())
                }
                Some([255; 3])
            });
            let fallback = glass.pixel(320.0, 200.0, x, y, |_, _| None);
            if y >= icon_nest_domain::TITLE_BAR_HEIGHT {
                assert_eq!(fallback[3], glass.face[0][3]);
            }
            assert!(pixel[3] > fallback[3] && pixel[3] < 255);
        }
    }

    #[test]
    fn opaque_and_high_contrast_faces_do_not_sample() {
        for contrast in [true, false] {
            let a = FenceAppearance {
                opacity: if contrast { 0.4 } else { 1.0 },
                ..Default::default()
            };
            let glass = Glass::fence(&a, 36.0, false, contrast);
            let color = glass.pixel(250.0, 36.0, 60.0, 10.0, |_, _| panic!("unexpected sample"));
            assert_eq!(color[3], 255);
            if contrast {
                assert_eq!(color, [0, 0, 0, 255]);
            }
        }
    }

    #[test]
    fn fill_and_stretch_follow_negative_monitor_origin_taskbar_and_dpi() {
        let m = MonitorSnapshot {
            key: "secondary".into(),
            device_name: "display".into(),
            bounds: PixelRect::new(-1600, -300, 1600, 900),
            work_area: PixelRect::new(-1560, -270, 1560, 870),
            scale_factor: 1.5,
            is_primary: false,
        };
        for fill in [true, false] {
            let projection = Projection::new(&m, 1.0, fill);
            for (center, expected) in projection
                .uv(760.0 / 1.5, 420.0 / 1.5)
                .into_iter()
                .zip([0.5, 0.5])
            {
                assert!((center - expected).abs() < 0.0001);
            }
            let [u, v] = projection.uv(0.0, 0.0);
            assert!((u - 0.025).abs() < 0.0001);
            assert!((v - if fill { 380.0 / 1600.0 } else { 30.0 / 900.0 }).abs() < 0.0001);
        }
    }
}
