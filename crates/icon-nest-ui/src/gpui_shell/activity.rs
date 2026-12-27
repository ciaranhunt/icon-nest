//! Independent GPUI popup per work area. Desktop windows stay at HWND_BOTTOM.
use super::*;
use crate::island::{Timer, motion};
use gpui::{MouseButton, Render, Window, div, rgb};
use icon_nest_platform::activity::{self, Command, Media};
use std::sync::mpsc::{Receiver, SyncSender};

#[derive(Default)]
pub(super) struct Live {
    timer: Timer,
    clock: Option<String>,
    media: Media,
    channel: Option<(SyncSender<Command>, Receiver<Media>)>,
}

pub(super) fn start(cx: &mut Context<AppShell>) {
    let shell = cx.entity();
    cx.spawn(async move |_, cx| {
        let mut monitors = Vec::new();
        let mut windows: Vec<WindowHandle<Island>> = Vec::new();
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let desired = shell.update(cx, |s, cx| {
                if s.exit_requested {
                    return None;
                }
                if !s.bridge.state.layout.settings.dynamic_island_enabled {
                    s.activity = Live::default();
                    return Some(Vec::new());
                }
                let live = &mut s.activity;
                let (_, rx) = live.channel.get_or_insert_with(activity::listen);
                let clock = live.timer.label(Instant::now());
                let media = rx.try_recv().ok();
                if clock != live.clock || media.as_ref().is_some_and(|m| m != &live.media) {
                    live.clock = clock;
                    if let Some(m) = media {
                        live.media = m;
                    }
                    cx.notify();
                }
                Some(s.bridge.state.layout.monitors.clone())
            });
            let Some(desired) = desired else { break };
            if desired == monitors {
                continue;
            }
            for handle in windows.drain(..) {
                let _ = handle.update(cx, |_, w, _| w.remove_window());
            }
            monitors = desired;
            for monitor in &monitors {
                if let Some(handle) = open(shell.clone(), monitor, cx).await {
                    windows.push(handle);
                } else {
                    shell.update(cx, |s, cx| {
                        s.bridge
                            .push_toast(Toast::new(ToastKind::Warning, "无法在该屏幕显示灵动岛"));
                        s.notify_change(cx);
                    });
                }
            }
        }
    })
    .detach();
}

async fn open(
    shell: Entity<AppShell>,
    monitor: &MonitorSnapshot,
    cx: &mut AsyncApp,
) -> Option<WindowHandle<Island>> {
    let scale = monitor.scale_factor;
    let area = monitor.work_area;
    let width = (360. * scale).round() as i32;
    let height = (184. * scale).round() as i32;
    let inset = (8. * scale).round() as i32;
    if width > area.width as i32 || height + inset > area.height as i32 {
        return None;
    }
    let x = area.x + (area.width as i32 - width) / 2;
    let y = area.y + inset;
    let options = WindowOptions {
        display_id: cx.update(|cx| match_display_id(monitor, &cx.displays())),
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(x as f32 / scale), px(y as f32 / scale)),
            size(px(360.), px(184.)),
        ))),
        titlebar: None,
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let handle = cx
        .update(|cx| {
            cx.open_window(options, move |w, cx| {
                w.on_window_should_close(cx, |_, _| false);
                cx.new(|cx| Island {
                    _observe: cx.observe(&shell, |_, _, cx| cx.notify()),
                    shell,
                    expired: false,
                    expanded: false,
                    progress: 0.,
                    last: Instant::now(),
                    clip: None,
                })
            })
        })
        .await
        .ok()?;
    let placed = handle
        .update(cx, |_, w, _| {
            let Ok(handle) = HasWindowHandle::window_handle(w) else {
                return false;
            };
            let raw = handle.as_raw();
            activity::clip(
                raw,
                (80. * scale) as i32,
                (200. * scale) as i32,
                (36. * scale) as i32,
                (36. * scale) as i32,
            ) && activity::place(raw, x, y, width, height)
        })
        .unwrap_or(false);
    if !placed {
        let _ = handle.update(cx, |_, w, _| w.remove_window());
        return None;
    }
    Some(handle)
}

struct Island {
    shell: Entity<AppShell>,
    _observe: gpui::Subscription,
    expired: bool,
    expanded: bool,
    progress: f32,
    last: Instant,
    clip: Option<(i32, i32, i32, i32)>,
}

#[derive(Clone, Copy)]
enum Action {
    Expand,
    Hide,
    Classify,
    Undo,
    Timer,
    Media(Command),
    Disable,
}

impl Island {
    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        if matches!(action, Action::Expand) {
            self.expanded = !self.expanded;
            self.last = Instant::now();
            cx.notify();
            return;
        }
        self.shell.update(cx, |s, cx| {
            if s.exit_requested || !s.bridge.state.layout.settings.dynamic_island_enabled {
                return;
            }
            match action {
                Action::Timer => {
                    s.activity.timer.toggle(Instant::now());
                    s.activity.clock = s.activity.timer.label(Instant::now());
                    cx.notify();
                }
                Action::Media(cmd) => {
                    if let Some((tx, _)) = &s.activity.channel {
                        let _ = tx.try_send(cmd);
                    }
                }
                _ if !available(s) => (),
                Action::Hide => s.toggle_desktop_content_hidden(cx),
                Action::Classify => s.run_menu_action(MenuAction::AutoClassify, cx),
                Action::Undo => s.run_menu_action(MenuAction::UndoAutoClassify, cx),
                Action::Disable => s.run_menu_action(MenuAction::ToggleDynamicIsland(false), cx),
                Action::Expand => (),
            }
        });
    }
}

fn available(s: &AppShell) -> bool {
    s.rename_draft.is_none()
        && s.appearance_draft.is_none()
        && s.pending_delete_fence.is_none()
        && s.context_menu.is_none()
        && s.external_drag_position.is_none()
        && !s.drag_out_pending
        && matches!(s.controller.interaction, DesktopInteraction::Idle)
}

fn button(label: &'static str, action: Action, enabled: bool, cx: &Context<Island>) -> gpui::Div {
    let button = div()
        .rounded(px(10.))
        .px(px(10.))
        .py(px(5.))
        .bg(rgb(0x253348))
        .child(label);
    if enabled {
        button
            .cursor_pointer()
            .hover(|b| b.bg(rgb(0x36557b)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| this.act(action, cx)),
            )
    } else {
        button.text_color(rgb(0x8994a5))
    }
}

impl Render for Island {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let expired = self.shell.read(cx).activity.timer.expired(now);
        if expired && !self.expired {
            self.expanded = true;
            self.last = now;
        }
        self.expired = expired;
        let delta = now.duration_since(self.last).as_secs_f32() / 0.2;
        self.last = now;
        self.progress = (self.progress + if self.expanded { delta } else { -delta }).clamp(0., 1.);
        if self.progress != if self.expanded { 1. } else { 0. } {
            w.request_animation_frame();
        }
        let (width, height) = motion(self.progress);
        let left = (360. - width) / 2.;
        let scale = w.scale_factor();
        let clip = (
            (left * scale).round() as i32,
            (width * scale).round() as i32,
            (height * scale).round() as i32,
            (36. * scale).round() as i32,
        );
        if self.clip != Some(clip)
            && let Ok(handle) = HasWindowHandle::window_handle(w)
            && activity::clip(handle.as_raw(), clip.0, clip.1, clip.2, clip.3)
        {
            self.clip = Some(clip);
        }
        let shell = self.shell.read(cx);
        let live = &shell.activity;
        let media = &live.media;
        let count = shell.bridge.state.items.len();
        let headline = if let Some(clock) = &live.clock {
            format!("计时  {clock}")
        } else if media.playing && !media.title.is_empty() {
            format!("▶  {}", media.title)
        } else if shell.desktop_content_hidden {
            "图标已隐藏".to_owned()
        } else {
            format!("桌面  {count} 项")
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(16.))
            .w_full()
            .h(px(36.))
            .flex_shrink_0()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.act(Action::Expand, cx)),
            )
            .child(div().size(px(7.)).rounded_full().bg(rgb(if media.playing {
                0x4ade80
            } else {
                0x60a5fa
            })))
            .child(div().flex_1().truncate().child(headline))
            .child(if self.expanded { "收起" } else { "⌄" });
        let mut panel = div()
            .absolute()
            .left(px(left))
            .top(px(0.))
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .rounded(px(18.))
            .overflow_hidden()
            .bg(rgb(0x0b1220))
            .border_1()
            .border_color(rgb(0x41536b))
            .text_size(px(13.))
            .text_color(rgb(0xf1f5f9))
            .child(header);
        if self.progress > 0. {
            let active = available(shell);
            let desktop = active && shell.bridge.overlay_visible();
            let free = shell.bridge.state.free_items().len();
            let status = format!(
                "{} 个分区  ·  {} 项在分区内  ·  {} 项自由",
                shell.bridge.state.layout.fences.len(),
                count.saturating_sub(free),
                free
            );
            let row = || {
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .h(px(38.))
                    .flex_shrink_0()
            };
            let line = |s: String| {
                div()
                    .w_full()
                    .px(px(16.))
                    .h(px(30.))
                    .flex_shrink_0()
                    .truncate()
                    .text_color(rgb(0xb8cde8))
                    .child(s)
            };
            panel = panel
                .child(line(status))
                .child(
                    row()
                        .child(button(
                            if shell.desktop_content_hidden {
                                "恢复"
                            } else {
                                "清屏"
                            },
                            Action::Hide,
                            desktop,
                            cx,
                        ))
                        .child(button(
                            "整理",
                            Action::Classify,
                            desktop && !shell.bridge.state.read_only,
                            cx,
                        ))
                        .child(button(
                            "撤销",
                            Action::Undo,
                            desktop && shell.bridge.state.can_undo_classification(),
                            cx,
                        ))
                        .child(button(
                            if live.clock.is_some() {
                                "结束计时"
                            } else {
                                "计时 5 分"
                            },
                            Action::Timer,
                            true,
                            cx,
                        )),
                )
                .child(line(if media.title.is_empty() {
                    "暂无可用媒体".to_owned()
                } else {
                    media.title.clone()
                }))
                .child(
                    row()
                        .child(button(
                            "上一首",
                            Action::Media(Command::Previous),
                            media.previous,
                            cx,
                        ))
                        .child(button(
                            if media.playing { "暂停" } else { "播放" },
                            Action::Media(Command::Toggle),
                            media.toggle,
                            cx,
                        ))
                        .child(button(
                            "下一首",
                            Action::Media(Command::Next),
                            media.next,
                            cx,
                        ))
                        .child(button("关闭岛", Action::Disable, active, cx)),
                );
        }
        panel
    }
}
