//! Static wallpaper decoding runs off the UI thread. Each visible fence
//! retains one bounded sprite, invalidated by geometry, light or source changes.
use super::AppShell;
use crate::glass::{Glass, Projection};
use gpui::{App, Context, Corners, RenderImage, canvas, prelude::*, px};
use icon_nest_domain::{FenceId, LogicalRect, MonitorSnapshot};
use icon_nest_platform::WallpaperFit;
use std::{cell::RefCell, collections::HashMap, sync::Arc};

pub(super) struct Wallpaper {
    pixels: image::RgbImage,
    aspect: f32,
    fill: bool,
}

fn load() -> Option<Wallpaper> {
    if icon_nest_platform::high_contrast_enabled() {
        return None;
    }
    let (path, fit) = icon_nest_platform::static_wallpaper()?;
    decode(std::fs::File::open(path).ok()?, fit)
}

fn decode(file: std::fs::File, fit: WallpaperFit) -> Option<Wallpaper> {
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > 48 * 1024 * 1024 {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::BufReader::new(file))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Jpeg | image::ImageFormat::Png | image::ImageFormat::Bmp)
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(144 * 1024 * 1024);
    reader.limits(limits);
    let source = reader.decode().ok()?;
    let aspect = source.width() as f32 / source.height() as f32;
    let thumbnail = source
        .thumbnail(1024.min(source.width()), 1024.min(source.height()))
        .to_rgb8();
    let pixels = image::imageops::blur(&thumbnail, 1.7);
    Some(Wallpaper {
        pixels,
        aspect,
        fill: fit == WallpaperFit::Fill,
    })
}

#[derive(Default)]
pub(super) struct Source {
    revision: u64,
    loading: bool,
    wallpaper: Option<Wallpaper>,
}

impl AppShell {
    pub(super) fn refresh_wallpaper(&mut self, cx: &mut Context<Self>) {
        let revision = icon_nest_platform::wallpaper_revision();
        if self.material.loading
            || self.material.revision == revision
            || self.bridge.state.layout.fences.is_empty()
        {
            return;
        }
        self.material.revision = revision;
        self.material.loading = true;
        self.material.wallpaper = None;
        cx.notify();
        cx.spawn(async move |shell, cx| {
            let wallpaper = cx.background_spawn(async { load() }).await;
            let _ = shell.update(cx, |shell, cx| {
                shell.material.loading = false;
                if revision == icon_nest_platform::wallpaper_revision() {
                    shell.material.wallpaper = wallpaper;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[derive(PartialEq)]
struct Key {
    glass: Glass,
    rect: LogicalRect,
    projection: Option<Projection>,
    revision: u64,
}

#[derive(Default)]
pub(super) struct Materials(RefCell<HashMap<FenceId, (Key, Arc<RenderImage>)>>);

impl Materials {
    pub fn retain(&self, shell: &AppShell) {
        self.0
            .borrow_mut()
            .retain(|id, _| shell.bridge.state.layout.fences.iter().any(|f| f.id == *id));
    }

    pub fn surface(
        &self,
        id: FenceId,
        glass: Glass,
        rect: LogicalRect,
        monitor: Option<&MonitorSnapshot>,
        source: &Source,
    ) -> impl IntoElement + use<> {
        let wallpaper = source.wallpaper.as_ref();
        let projection = wallpaper
            .zip(monitor)
            .map(|(w, m)| Projection::new(m, w.aspect, w.fill));
        let key = Key {
            glass,
            rect,
            projection,
            revision: source.revision,
        };
        let mut cache = self.0.borrow_mut();
        let sprite = if let Some((_, sprite)) = cache.get(&id).filter(|(old, _)| *old == key) {
            sprite.clone()
        } else {
            let width = (rect.width * 0.5).ceil().clamp(1.0, 384.0) as u32;
            let height = (rect.height * 0.5).ceil().clamp(1.0, 384.0) as u32;
            let pixels = image::RgbaImage::from_fn(width, height, |i, j| {
                let x = (i as f32 + 0.5) * rect.width / width as f32;
                let y = (j as f32 + 0.5) * rect.height / height as f32;
                let [r, g, b, a] = glass.pixel(rect.width, rect.height, x, y, |sx, sy| {
                    let [u, v] = projection?.uv(rect.x + sx, rect.y + sy);
                    let image = &wallpaper?.pixels;
                    let col = (u.clamp(0.0, 1.0) * (image.width() - 1) as f32).round() as u32;
                    let row = (v.clamp(0.0, 1.0) * (image.height() - 1) as f32).round() as u32;
                    Some(image.get_pixel(col, row).0)
                });
                image::Rgba([b, g, r, a])
            });
            let sprite = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
            cache.insert(id, (key, sprite.clone()));
            sprite
        };
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _cx: &mut App| {
                if window
                    .paint_image(
                        bounds,
                        bounds,
                        Corners::all(px(glass.radius)),
                        sprite,
                        0,
                        false,
                    )
                    .is_err()
                {
                    let tint = gpui::rgba(u32::from_be_bytes(glass.face[1]));
                    window.paint_quad(gpui::fill(bounds, tint).corner_radii(px(glass.radius)));
                }
            },
        )
        .absolute()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_image_pipeline_softens_a_synthetic_boundary_and_rejects_invalid_data() {
        let path = std::env::temp_dir().join(format!("nest-{}.png", FenceId::new_v4()));
        let image =
            image::RgbImage::from_fn(64, 32, |x, _| image::Rgb([if x < 32 { 0 } else { 255 }; 3]));
        image.save(&path).unwrap();
        let open = || std::fs::File::open(&path).unwrap();
        let wallpaper = decode(open(), WallpaperFit::Fill).unwrap();
        assert_eq!(wallpaper.aspect, 2.0);
        assert!(wallpaper.fill);
        assert!((1..255).contains(&wallpaper.pixels.get_pixel(31, 16).0[0]));
        std::fs::write(&path, b"invalid").unwrap();
        assert!(decode(open(), WallpaperFit::Stretch).is_none());
        std::fs::remove_file(path).unwrap();
    }
}
