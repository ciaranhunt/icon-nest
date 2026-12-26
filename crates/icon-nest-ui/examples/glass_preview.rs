//! Offline preview of the production lens over synthetic, geometric wallpaper.
//! Redirect stdout to an HTML file. No desktop or Shell APIs are used.
use icon_nest_domain::FenceAppearance;
use icon_nest_ui::glass::{Color, Glass};
use std::fmt::Write;

fn css([r, g, b, a]: Color) -> String {
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

// Softened diagonal bands stand in for the prefiltered wallpaper thumbnail.
fn wallpaper(x: f32, y: f32, dark: bool, soft: f32) -> Color {
    let colors = if dark {
        [
            [13., 21., 54.],
            [67., 55., 151.],
            [35., 132., 174.],
            [18., 28., 64.],
        ]
    } else {
        [
            [184., 223., 255.],
            [117., 159., 224.],
            [255., 225., 173.],
            [254., 155., 141.],
        ]
    };
    let t = (x + y * 0.56) % 380.;
    let stops = [0., 148., 152., 288., 380.];
    let mut out = [255; 4];
    for (i, c) in out[..3].iter_mut().enumerate() {
        let a = colors[0][i] + (colors[1][i] - colors[0][i]) * (t / stops[1]).min(1.);
        let b =
            colors[2][i] + (colors[3][i] - colors[2][i]) * ((t - stops[2]) / 136.).clamp(0., 1.);
        let edge = ((t - 150.) / soft + 0.5).clamp(0., 1.);
        let fade = ((t - stops[3]) / 92.).clamp(0., 1.);
        *c = ((a + (b - a) * edge) * (1. - fade) + colors[0][i] * fade) as u8;
    }
    out
}

fn canvas(w: usize, h: usize, pixel: impl Fn(f32, f32) -> Color) {
    let mut data = String::with_capacity(w * h * 8);
    for y in 0..h {
        for x in 0..w {
            write!(
                data,
                "{:08x}",
                u32::from_be_bytes(pixel(x as f32 + 0.5, y as f32 + 0.5))
            )
            .unwrap();
        }
    }
    println!(r#"<canvas width="{w}" height="{h}"></canvas><script>paint("{data}")</script>"#);
}

fn main() {
    const HEADER: &str = r#"<!doctype html><meta charset="utf-8"><title>Icon Nest · 分区材质</title>
<style>
*{box-sizing:border-box}body{margin:0;background:#111621;color:#eff5ff;font:14px 'Noto Sans CJK SC',sans-serif}
header{display:flex;justify-content:space-between;align-items:center;height:64px;padding:0 36px}
strong{font-size:20px}small{color:#b7c4dd}main{display:flex}section{position:relative;width:480px;height:612px;padding:36px}
canvas{position:absolute;inset:0;width:100%;height:100%}
article{position:relative;width:408px;height:148px;margin-bottom:20px;color:var(--ink);border-radius:var(--radius);overflow:hidden}
h3{position:absolute;inset:3px 10px auto;margin:0;text-align:center;font:600 13px/30px 'Noto Sans CJK SC';background:var(--title);border-radius:14px}
b{position:absolute;top:3px;padding:0 6px;line-height:24px;border-radius:10px;background:var(--label);font-size:12px}
.left{left:0}.right{right:0}nav{display:flex;position:absolute;top:52px;left:12px;gap:10px}
div{text-align:center;width:88px}i{display:block;margin:0 auto 3px;width:48px;background:#475569;border-radius:7px;color:white;font:22px/48px sans-serif}
span{padding:1px 4px;background:var(--label);font:12px/16px 'Noto Sans CJK SC';border-radius:4px}
article:last-child{height:36px}
</style>
<script>function paint(data){const c=document.currentScript.previousElementSibling;
const bytes=new Uint8ClampedArray(data.length/2);
for(let i=0;i<bytes.length;i++)bytes[i]=parseInt(data.slice(i*2,i*2+2),16);
c.getContext("2d").putImageData(new ImageData(bytes,c.width,c.height),0,0)}</script>
<header><strong>Icon Nest　分区材质</strong><small>深浅合成壁纸 · Rust 取样预览 · 非 Windows 实拍</small></header><main>"#;
    println!("{HEADER}");
    for dark in [false, true] {
        println!("<section>");
        canvas(480, 612, |x, y| wallpaper(x, y, dark, 1.));
        for (index, (name, opacity, active, source, contrast)) in [
            ("工作区 · 折射 40%", 0.40, true, true, false),
            ("资料库 · 折射 72%", 0.72, false, true, false),
            ("资料库 · 无壁纸取样 72%", 0.72, false, false, false),
            ("归档 · 高对比度", 0.72, false, false, true),
        ]
        .into_iter()
        .enumerate()
        {
            let height = if contrast { 36 } else { 148 };
            let g = Glass::fence(
                &FenceAppearance {
                    opacity,
                    corner_radius: 24.,
                    ..Default::default()
                },
                height as f32,
                active,
                contrast,
            );
            let mut title = g.backing;
            title[3] = title[3].max(32);
            println!(
                r#"<article style="--radius:{}px;--ink:{};--label:{};--title:{}">"#,
                g.radius,
                css(g.ink),
                css(g.backing),
                css(title)
            );
            canvas(204, height / 2, |x, y| {
                g.pixel(408., height as f32, x * 2., y * 2., |sx, sy| {
                    source.then(|| {
                        let [r, g, b, _] =
                            wallpaper(36. + sx, 36. + index as f32 * 168. + sy, dark, 16.);
                        [r, g, b]
                    })
                })
            });
            println!(
                r#"<h3><b class="left">▦ 图标</b>{name}<b class="right">⚙　{}</b></h3>"#,
                if contrast { "▸" } else { "▾" }
            );
            if !contrast {
                println!("<nav>");
                for label in ["日程", "项目清单", "设计稿", "会议记录"] {
                    println!(
                        "<div><i>{}</i><span>{label}</span></div>",
                        label.chars().next().unwrap()
                    );
                }
                println!("</nav>");
            }
            println!("</article>");
        }
        println!("</section>");
    }
    println!("</main>");
}
