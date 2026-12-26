//! Offline material swatches. Redirect stdout to an HTML file and open locally.
//! This intentionally uses synthetic backgrounds and no desktop or Shell APIs.
use icon_nest_domain::FenceAppearance;
use icon_nest_ui::glass::{Color, Glass};

fn css([r, g, b, a]: Color) -> String {
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

fn main() {
    const HEADER: &str = r#"<!doctype html><meta charset="utf-8"><title>Icon Nest · 材质预览</title>
<style>
*{box-sizing:border-box}
body{margin:0;background:#111621;color:#eff5ff;font:14px 'Noto Sans CJK SC',sans-serif}
header{display:flex;justify-content:space-between;align-items:center;padding:22px 36px}
strong{font-size:20px}small{color:#b7c4dd;font-size:13px}
main{display:flex}section{flex:1;padding:42px 36px;display:grid;gap:24px;justify-content:center}
section:first-child{background:radial-gradient(ellipse at 90% 16%,#ffd4aa,transparent 57%),linear-gradient(132deg,#d3ebff 23%,#93b6e3 50%,#fff1d2 51%,#ffc7a6)}
section:last-child{background:radial-gradient(ellipse at 0% 5%,#365788,transparent 60%),linear-gradient(132deg,#101631 23%,#303483 50%,#276586 51%,#0b1327)}
article{position:relative;width:376px;height:156px;background:linear-gradient(148deg,var(--a),var(--b));color:var(--ink);border-radius:var(--radius);box-shadow:inset 0 0 0 1px var(--rim),0 8px 15px #0002}
article:before,article:after{content:"";position:absolute;left:var(--radius);right:var(--radius);height:1px;top:1px;background:linear-gradient(90deg,var(--shine),transparent)}
article:after{top:auto;bottom:1px;transform:rotate(180deg)}
h3{position:absolute;inset:3px 3px auto;margin:0;text-align:center;font-size:13px;line-height:30px;background:var(--title);border-radius:min(15px,calc(var(--radius) - 3px))}
b{position:absolute;right:5px;top:3px;width:24px;line-height:22px;border-radius:50%;border:1px solid var(--rim);background:var(--label)}
nav{display:flex;position:absolute;top:52px;left:12px}
div{text-align:center;width:88px}
i{display:block;margin:0 auto 2px;width:48px;line-height:46px;background:#475569;border:1px solid #94a3b8;border-radius:6px;color:#e2e8f0;font:20px/46px sans-serif}
span{display:inline-block;padding:0 3px;background:var(--label);font:11px/14px 'Noto Sans CJK SC',sans-serif;border-radius:4px}
article:not(:last-child){box-shadow:inset 0 0 0 1px var(--rim),inset 0 0 0 2px #ffffff39,inset 0 0 0 3px #08173425,0 8px 15px #0002}
article:last-child{height:36px;box-shadow:inset 0 0 0 1px white}
</style>
<header><strong>Icon Nest　分区材质</strong><small>合成壁纸 · 浏览器示意图 · 非 Windows 实拍</small></header><main>"#;
    println!("{HEADER}");
    for _ in 0..2 {
        println!("<section>");
        for (name, opacity, corner_radius, active, contrast) in [
            ("工作区　·　默认 72%", 0.72, 12.0, false, false),
            ("参考资料　·　悬停 40%", 0.40, 24.0, true, false),
            ("归档　·　高对比度", 0.72, 24.0, false, true),
        ] {
            let appearance = FenceAppearance {
                opacity,
                corner_radius,
                ..Default::default()
            };
            let g = Glass::fence(
                &appearance,
                if contrast { 36.0 } else { 156.0 },
                active,
                contrast,
            );
            let mut title = g.backing;
            title[3] = title[3].max(32);
            println!(
                r#"<article style="--a:{};--b:{};--radius:{}px;--rim:{};--shine:{};--ink:{};--label:{};--title:{}"><h3>{name}<b>{}</b></h3>"#,
                css(g.face[0]),
                css(g.face[1]),
                g.radius,
                css(g.rim),
                css(g.reflection),
                css(g.ink),
                css(g.backing),
                css(title),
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
