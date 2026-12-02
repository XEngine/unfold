use crate::progress::Shared;
use gpui::{prelude::*, *};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

struct Dialog {
    state: Shared,
    cancel: Arc<AtomicBool>,
    demo: bool,
    focus: FocusHandle,
    password: Entity<crate::password::PasswordInput>,
    password_requested: bool,
    auto_close: bool,
    compressing: bool,
    explorer_mode: bool,
    visible: bool,
}

pub fn run(
    state: Shared,
    cancel: Arc<AtomicBool>,
    demo: bool,
    auto_close: bool,
    compressing: bool,
    explorer_mode: bool,
) {
    Application::new().run(move |cx: &mut App| {
        crate::password::init(cx);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(560.), px(480.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    appears_transparent: true,
                    title: Some(
                        if demo {
                            "Unfold · Preview"
                        } else {
                            if compressing {
                                "Unfold · Compress"
                            } else {
                                "Unfold · Extract"
                            }
                        }
                        .into(),
                    ),
                    ..Default::default()
                }),
                is_resizable: false,
                show: !explorer_mode,
                focus: !explorer_mode,
                ..Default::default()
            },
            |window, cx| {
                let close_cancel = cancel.clone();
                window.on_window_should_close(cx, move |_, _| {
                    close_cancel.store(true, Ordering::Relaxed);
                    true
                });
                cx.new(|cx| {
                    cx.spawn_in(window, async |view, cx| {
                        loop {
                            Timer::after(Duration::from_millis(50)).await;
                            if view
                                .update_in(cx, |dialog: &mut Dialog, window, cx| {
                                    let progress = dialog.state.lock().unwrap().clone();
                                    let visible = !dialog.explorer_mode
                                        || progress.show_dialog
                                        || ((progress.needs_password || progress.failed)
                                            && progress.explorer_ready)
                                        || dialog.cancel.load(Ordering::Relaxed);
                                    if visible != dialog.visible {
                                        set_visible(window, visible);
                                        dialog.visible = visible;
                                    }
                                    if !dialog.demo
                                        && (dialog.auto_close || dialog.explorer_mode)
                                        && progress.done
                                        && !progress.failed
                                        && !dialog.cancel.load(Ordering::Relaxed)
                                    {
                                        cx.quit();
                                    } else {
                                        cx.notify();
                                    }
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                    let focus = cx.focus_handle();
                    focus.focus(window);
                    let password = cx.new(crate::password::PasswordInput::new);
                    cx.subscribe(
                        &password,
                        |dialog: &mut Dialog, input, _: &crate::password::Submitted, cx| {
                            let mut state = dialog.state.lock().unwrap();
                            if state.needs_password {
                                state.password = Some(input.update(cx, |input, cx| input.take(cx)));
                                state.needs_password = false;
                                state.status = "Retrying extraction...".into();
                                cx.notify();
                            }
                        },
                    )
                    .detach();
                    Dialog {
                        state,
                        cancel,
                        demo,
                        focus,
                        password,
                        password_requested: false,
                        auto_close,
                        compressing,
                        explorer_mode,
                        visible: !explorer_mode,
                    }
                })
            },
        )
        .expect("Cannot open the progress window");
        if !explorer_mode {
            cx.activate(true);
        }
    });
}

fn set_visible(window: &mut Window, visible: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL, ShowWindow},
    };
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(handle) = handle.as_raw()
    {
        unsafe {
            let _ = ShowWindow(
                HWND(handle.hwnd.get() as *mut _),
                if visible { SW_SHOWNORMAL } else { SW_HIDE },
            );
        }
        if visible {
            window.activate_window();
        }
    }
}

fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .text_color(rgb(0x8b92a5))
        .child(text.into())
}

impl Render for Dialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.lock().unwrap().clone();
        if s.needs_password && !self.password_requested {
            self.password.update(cx, |input, cx| input.clear(cx));
            self.password.focus_handle(cx).focus(window);
            self.password_requested = true;
        } else if !s.needs_password && self.password_requested {
            self.focus.focus(window);
            self.password_requested = false;
        }
        let stopping = self.cancel.load(Ordering::Relaxed);
        let accent = if s.failed { 0xf38b91 } else { 0xafa0ff };
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    if this.state.lock().unwrap().done {
                        window.remove_window();
                    } else {
                        this.cancel.store(true, Ordering::Relaxed);
                    }
                    return;
                }
                if event.keystroke.key == "enter" && this.state.lock().unwrap().done {
                    window.remove_window();
                    return;
                }
                cx.notify();
            }))
            .size_full()
            .bg(rgb(0x101218))
            .text_color(rgb(0xedeef5))
            .font_family("Segoe UI")
            .p(px(28.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .when(s.needs_password, |element| {
                element.child(self.password.clone())
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .window_control_area(WindowControlArea::Drag)
                            .size(px(44.))
                            .rounded_lg()
                            .bg(rgb(0x302a49))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(accent))
                            .text_size(px(24.))
                            .child(if self.compressing { "↑" } else { "↓" }),
                    )
                    .child(
                        div()
                            .window_control_area(WindowControlArea::Drag)
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(label(if self.demo {
                                "UNFOLD / DIALOG PREVIEW"
                            } else if self.compressing {
                                "UNFOLD / COMPRESS"
                            } else {
                                "UNFOLD / EXTRACT"
                            }))
                            .child(div().text_size(px(22.)).child(if s.done {
                                if s.failed {
                                    if self.compressing {
                                        "Compression failed"
                                    } else {
                                        "Extraction failed"
                                    }
                                } else if s.percent == 100 {
                                    if self.compressing {
                                        "Archive ready"
                                    } else {
                                        "All unpacked"
                                    }
                                } else {
                                    "Operation canceled"
                                }
                            } else if stopping {
                                "Canceling…"
                            } else if self.compressing {
                                "Packing your files"
                            } else {
                                "Unpacking your files"
                            })),
                    )
                    .child(
                        div()
                            .id("close-window")
                            .cursor_pointer()
                            .size(px(28.))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(20.))
                            .text_color(rgb(0x8b92a5))
                            .hover(|style| style.bg(rgb(0x282c38)).text_color(rgb(0xedeef5)))
                            .on_click(cx.listener(|this, _, window, _| {
                                this.cancel.store(true, Ordering::Relaxed);
                                window.remove_window();
                            }))
                            .child("×"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(s.archive),
                    )
                    .child(label(s.destination)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_end()
                            .child(label(if s.done {
                                "FINISHED"
                            } else if self.compressing {
                                "COMPRESSION PROGRESS"
                            } else {
                                "EXTRACTION PROGRESS"
                            }))
                            .child(
                                div()
                                    .text_size(px(28.))
                                    .text_color(rgb(accent))
                                    .child(format!("{}%", s.percent)),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .rounded_full()
                            .bg(rgb(0x292d39))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(s.percent as f32 / 100.))
                                    .bg(rgb(accent))
                                    .rounded_full(),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(0xa7aec0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(s.file),
                    ),
            )
            .child(
                div()
                    .id("status")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .text_size(px(12.))
                    .text_color(rgb(if s.failed { 0xf38b91 } else { 0x8b92a5 }))
                    .child(s.status),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label(format!(
                        "{:02}:{:02} elapsed{}",
                        s.elapsed.as_secs() / 60,
                        s.elapsed.as_secs() % 60,
                        if self.demo {
                            " · No files are written"
                        } else {
                            ""
                        }
                    )))
                    .child(
                        div()
                            .id("cancel-or-close")
                            .cursor_pointer()
                            .px(px(20.))
                            .py(px(9.))
                            .rounded_md()
                            .bg(rgb(0x282c38))
                            .hover(|style| style.bg(rgb(0x383e4f)))
                            .text_size(px(13.))
                            .on_click(cx.listener(|this, _, window, _| {
                                if this.state.lock().unwrap().done {
                                    window.remove_window();
                                } else {
                                    this.cancel.store(true, Ordering::Relaxed);
                                }
                            }))
                            .child(if s.done {
                                "Close"
                            } else if stopping {
                                "Canceling…"
                            } else {
                                "Cancel"
                            }),
                    ),
            )
    }
}
