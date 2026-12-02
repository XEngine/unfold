use crate::settings::{FORMATS, Settings};
use gpui::{prelude::*, *};

struct SettingsView {
    settings: Settings,
    tab: usize,
    status: String,
    failed: bool,
    dirty: bool,
    engine: String,
    defaults: String,
    modern_status: String,
    update_status: String,
    update_busy: bool,
    available_update: Option<crate::updates::Update>,
}

pub fn run() {
    Application::new().run(|cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(780.), px(670.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Unfold · Settings".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                is_resizable: false,
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| {
                    cx.spawn(async |view, cx| {
                        loop {
                            Timer::after(std::time::Duration::from_secs(2)).await;
                            if view
                                .update(cx, |this: &mut SettingsView, cx| {
                                    this.update_status = crate::updates::summary();
                                    cx.notify();
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                    let (settings, status, failed) = match Settings::load() {
                        Ok(settings) => {
                            (settings, "Changes take effect after saving.".into(), false)
                        }
                        Err(error) => (
                            Settings::default(),
                            format!("Cannot read saved settings: {error}"),
                            true,
                        ),
                    };
                    SettingsView {
                        settings,
                        tab: 0,
                        status,
                        failed,
                        dirty: false,
                        defaults: crate::integration::default_summary(),
                        modern_status: crate::integration::modern_menu_status(),
                        update_status: crate::updates::summary(),
                        update_busy: false,
                        available_update: None,
                        engine: match crate::find_engine() {
                            Ok(_) => "7-Zip engine ready".into(),
                            Err(_) => "7-Zip engine not found · install Unfold or 7-Zip".into(),
                        },
                    }
                })
            },
        )
        .expect("Cannot open settings");
        cx.activate(true);
    });
}

fn button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .px(px(14.))
        .py(px(9.))
        .rounded_md()
        .bg(rgb(0x282c38))
        .hover(|s| s.bg(rgb(0x383e4f)))
        .text_size(px(12.))
        .child(text.into())
}
fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(0x969eb1))
        .child(text.into())
}
fn heading(text: &'static str) -> Div {
    div().text_size(px(24.)).child(text)
}
fn option(
    id: &'static str,
    title: &'static str,
    description: &'static str,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(16.))
        .p(px(16.))
        .rounded_lg()
        .bg(rgb(0x191c25))
        .hover(|s| s.bg(rgb(0x20242f)))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().text_size(px(14.)).child(title))
                .child(muted(description)),
        )
        .child(
            div()
                .w(px(40.))
                .h(px(23.))
                .rounded_full()
                .p(px(3.))
                .flex()
                .when(enabled, |s| s.justify_end())
                .bg(rgb(if enabled { 0xa99af8 } else { 0x3c4252 }))
                .child(div().size(px(17.)).rounded_full().bg(rgb(0xffffff))),
        )
}

impl SettingsView {
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        self.failed = false;
        self.status = "Unsaved changes".into();
        cx.notify();
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        match crate::integration::apply(&self.settings).and_then(|_| self.settings.save()) {
            Ok(()) => {
                self.status = "Saved. Explorer and file-type registrations updated.".into();
                self.failed = false;
                self.dirty = false;
            }
            Err(error) => {
                self.status = format!("Could not save all changes: {error}");
                self.failed = true;
            }
        }
        cx.notify();
    }
    fn general(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(heading("Make it yours"))
            .child(muted("Simple defaults for every extraction."))
            .child(
                option(
                    "recycle",
                    "Remove archive after extraction",
                    "Recycle the original after success. Split archives are kept.",
                    self.settings.recycle_archive,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.recycle_archive = !this.settings.recycle_archive;
                    this.changed(cx);
                })),
            )
            .child(
                option(
                    "auto-close",
                    "Close progress dialogs when finished",
                    "Explorer stays open. Errors and the demo stay open.",
                    self.settings.auto_close,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.auto_close = !this.settings.auto_close;
                    this.changed(cx);
                })),
            )
            .child(
                option(
                    "explorer-progress",
                    "Show extraction in File Explorer",
                    "Open immediately in Details view, without groups. Progress on the taskbar.",
                    self.settings.explorer_progress,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.explorer_progress = !this.settings.explorer_progress;
                    this.changed(cx);
                })),
            )
            .child(
                option(
                    "open-folder",
                    "Open folder after using the progress dialog",
                    "When Explorer mode is off, open the finished folder in Details view.",
                    self.settings.open_folder,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.open_folder = !this.settings.open_folder;
                    this.changed(cx);
                })),
            )
            .child(muted(self.engine.clone()))
            .child(
                button("preview", "Preview progress dialog").on_click(cx.listener(
                    |this, _, _, cx| match std::env::current_exe().and_then(|exe| {
                        std::process::Command::new(exe).arg("--test-dialog").spawn()
                    }) {
                        Ok(_) => {}
                        Err(error) => {
                            this.status = error.to_string();
                            this.failed = true;
                            cx.notify();
                        }
                    },
                )),
            )
    }
    fn file_types(&self, cx: &mut Context<Self>) -> Div {
        div().flex().flex_col().gap(px(14.))
            .child(heading("Your archives, one app"))
            .child(muted("Checked types are registered with Unfold. Windows still controls which app opens them."))
            .child(button("default-apps", "Choose Unfold as default ↗").on_click(cx.listener(|this, _, _, cx| {
                this.save(cx);
                if this.failed { return; }
                match crate::integration::default_apps() {
                    Ok(()) => this.status = "Selection saved. Choose Unfold for your archive types in Windows Settings.".into(),
                    Err(error) => { this.status = error.to_string(); this.failed = true; }
                }
                cx.notify();
            })))
            .child(muted(format!("Current Windows defaults: {}", self.defaults)))
            .child(button("refresh-defaults", "Refresh defaults").on_click(cx.listener(|this, _, _, cx| {
                this.defaults = crate::integration::default_summary();
                cx.notify();
            })))
            .child(muted("The button saves your selection and opens Windows Settings. Confirm Unfold there to replace 7-Zip or File Explorer."))
            .child(div().flex().gap(px(8.))
                .child(button("all", "Select all").on_click(cx.listener(|this, _, _, cx| { this.settings.extensions = FORMATS.iter().map(|s| s.to_string()).collect(); this.changed(cx); })))
                .child(button("common", "Common types").on_click(cx.listener(|this, _, _, cx| { this.settings.extensions = [".zip", ".7z", ".rar", ".tar", ".gz", ".bz2", ".xz", ".zst"].iter().map(|s| s.to_string()).collect(); this.changed(cx); })))
                .child(button("none", "Clear").on_click(cx.listener(|this, _, _, cx| { this.settings.extensions.clear(); this.changed(cx); }))))
            .child(div().flex().flex_wrap().gap(px(6.)).children(FORMATS.iter().enumerate().map(|(index, extension)| {
                let selected = self.settings.extensions.iter().any(|s| s == extension);
                button(("format", index), format!("{} {}", if selected { "✓" } else { "+" }, extension))
                    .bg(rgb(if selected { 0x39314f } else { 0x20242f }))
                    .text_color(rgb(if selected { 0xcec2ff } else { 0x969eb1 }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(index) = this.settings.extensions.iter().position(|s| s == extension) { this.settings.extensions.remove(index); }
                        else { this.settings.extensions.push(extension.to_string()); }
                        this.changed(cx);
                    }))
            })))
            .child(muted(format!("{} of {} types selected. The engine can still extract all supported formats.", self.settings.extensions.len(), FORMATS.len())))
            .child(muted("Save first, then choose Unfold in Windows Default Apps. Clearing a type does not replace an existing Windows default."))
    }
    fn explorer(&self, cx: &mut Context<Self>) -> Div {
        div().flex().flex_col().gap(px(14.))
            .child(heading("Right click. Done."))
            .child(muted("Create archives beside a file or folder. Existing archives are never overwritten."))
            .child(option("context-menu", "Explorer context menus", "Compress to ZIP, Compress to 7z, and Extract with Unfold.", self.settings.context_menu)
                .on_click(cx.listener(|this, _, _, cx| { this.settings.context_menu = !this.settings.context_menu; this.changed(cx); })))
            .child(muted("Windows 11 can show an Unfold submenu directly. Classic actions remain under Show more options. Select one file or folder."))
            .child(muted(self.modern_status.clone()))
            .child(button("enable-modern-menu", "Enable Windows 11 menu").on_click(cx.listener(|this, _, _, cx| {
                this.settings.context_menu = true;
                this.save(cx);
                if this.failed { return; }
                this.status = "Registering the Windows 11 menu...".into();
                cx.notify();
                cx.spawn(async |view, cx| {
                    let result = cx.background_executor().spawn(async { crate::integration::modern_menu("Enable") }).await;
                    let _ = view.update(cx, |this, cx| {
                        this.failed = result.is_err();
                        this.modern_status = match result { Ok(status) => status, Err(error) => error.to_string() };
                        this.status = this.modern_status.clone();
                        cx.notify();
                    });
                }).detach();
            })))
            .child(div().mt(px(12.)).text_size(px(15.)).child("Compression level"))
            .child(div().flex().gap(px(8.)).children([(1u32, "Fast"), (5, "Balanced"), (9, "Smallest")].into_iter().map(|(level, title)| {
                button(("level", level as usize), title)
                    .bg(rgb(if self.settings.compression_level == level { 0x51436e } else { 0x282c38 }))
                    .on_click(cx.listener(move |this, _, _, cx| { this.settings.compression_level = level; this.changed(cx); }))
            })))
            .child(muted("Creating an archive always keeps the source files. Remove-after-extraction only applies when unpacking."))
    }

    fn updates(&self, cx: &mut Context<Self>) -> Div {
        div().flex().flex_col().gap(px(14.))
            .child(heading("Stay up to date"))
            .child(muted(format!("Unfold {} · Windows x64", env!("CARGO_PKG_VERSION"))))
            .child(option("auto-update", "Install updates automatically", "Check daily when Unfold runs. Download stable releases and install after Unfold closes.", self.settings.auto_update)
                .on_click(cx.listener(|this, _, _, cx| { this.settings.auto_update = !this.settings.auto_update; this.changed(cx); })))
            .child(muted(self.update_status.clone()))
            .child(button("check-updates", if self.update_busy { "Checking..." } else { "Check for updates" })
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.update_busy { return; }
                    this.update_busy = true;
                    this.status = "Checking GitHub Releases...".into();
                    cx.notify();
                    cx.spawn(async |view, cx| {
                        let result = cx.background_executor().spawn(async { crate::updates::check() }).await;
                        let _ = view.update(cx, |this, cx| {
                            this.update_busy = false;
                            this.failed = result.is_err();
                            this.status = match result {
                                Ok(Some(update)) => {
                                    let status = format!("Unfold {} is available.", update.version);
                                    this.available_update = Some(update);
                                    status
                                },
                                Ok(None) => { this.available_update = None; "Up to date. No newer stable release is available.".into() },
                                Err(error) => format!("Could not check for updates: {error}"),
                            };
                            cx.notify();
                        });
                    }).detach();
                })))
            .when_some(self.available_update.as_ref(), |element, update| {
                let installed = crate::updates::is_installed();
                element.child(muted(format!("Available: Unfold {}", update.version)))
                    .child(button("install-update", if installed { "Install update and close Unfold" } else { "Download installer" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if installed {
                                match crate::updates::launch(true) {
                                    Ok(()) => cx.quit(),
                                    Err(error) => { this.failed = true; this.status = format!("Could not start update: {error}"); cx.notify(); },
                                }
                            } else if let Err(error) = crate::integration::open(std::ffi::OsStr::new(&crate::updates::releases_url())) {
                                this.failed = true; this.status = error.to_string(); cx.notify();
                            }
                        })))
            })
            .child(button("release-page", "View GitHub releases").on_click(cx.listener(|this, _, _, cx| {
                if let Err(error) = crate::integration::open(std::ffi::OsStr::new(&crate::updates::releases_url())) {
                    this.failed = true; this.status = error.to_string(); cx.notify();
                }
            })))
            .child(muted("Updates preserve preferences and file associations. Active extraction and compression operations finish first."))
            .child(muted("Automatic installation requires an installed copy. Builds remain unsigned for now."))
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.tab {
            1 => self.file_types(cx),
            2 => self.explorer(cx),
            3 => self.updates(cx),
            _ => self.general(cx),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x101218))
            .text_color(rgb(0xedeef5))
            .font_family("Segoe UI")
            .child(
                div()
                    .flex()
                    .items_center()
                    .p(px(24.))
                    .gap(px(12.))
                    .child(
                        div()
                            .window_control_area(WindowControlArea::Drag)
                            .size(px(36.))
                            .rounded_lg()
                            .bg(rgb(0x51436e))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(20.))
                            .child("U"),
                    )
                    .child(
                        div()
                            .window_control_area(WindowControlArea::Drag)
                            .flex_1()
                            .text_size(px(16.))
                            .child("Unfold")
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(0x969eb1))
                                    .child("A little less friction."),
                            ),
                    )
                    .child(button("close", "×").on_click(|_, window, _| window.remove_window())),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .child(
                        div()
                            .w(px(155.))
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .px(px(16.))
                            .children(
                                ["General", "File types", "Explorer", "Updates"]
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, title)| {
                                        button(("tab", index), title)
                                            .bg(rgb(if self.tab == index {
                                                0x39314f
                                            } else {
                                                0x101218
                                            }))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.tab = index;
                                                cx.notify();
                                            }))
                                    }),
                            )
                            .child(div().flex_1())
                            .child(muted(format!("v{}", env!("CARGO_PKG_VERSION")))),
                    )
                    .child(
                        div()
                            .id("settings-content")
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_y_scroll()
                            .px(px(24.))
                            .pb(px(16.))
                            .child(content),
                    ),
            )
            .child(
                div()
                    .p(px(20.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .border_t_1()
                    .border_color(rgb(0x282c38))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.))
                            .text_color(rgb(if self.failed { 0xf38b91 } else { 0x969eb1 }))
                            .child(self.status.clone()),
                    )
                    .child(
                        button(
                            "save",
                            if self.dirty {
                                "Save changes"
                            } else {
                                "Save settings"
                            },
                        )
                        .bg(rgb(0x51436e))
                        .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            )
    }
}
