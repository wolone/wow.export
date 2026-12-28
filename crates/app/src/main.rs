use gpui::{
    App, Bounds, Context, FocusHandle, KeyBinding, PathPromptOptions, QuitMode, Role,
    TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use std::path::PathBuf;
use wow_export_core::{BuildInfo, read_build_info};

actions!(wow_export, [OpenInstallation, CancelLoad]);

struct SourceView {
    focus: FocusHandle,
    installation: Option<PathBuf>,
    builds: Vec<BuildInfo>,
    error: Option<String>,
    loading: bool,
    task: Option<gpui::Task<()>>,
}

impl SourceView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            focus,
            installation: None,
            builds: Vec::new(),
            error: None,
            loading: false,
            task: None,
        }
    }

    fn open_installation(&mut self, cx: &mut Context<Self>) {
        self.load_installation(None, cx);
    }

    fn load_installation(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let receiver = path.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("Select World of Warcraft installation".into()),
            })
        });
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                    Ok(Ok(None)) => Ok(None),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(error) => Err(error.to_string()),
                },
                None => Ok(path),
            };
            let result = match picked {
                Ok(Some(path)) => {
                    let selected = path.clone();
                    cx.background_spawn(async move { read_build_info(&path) })
                        .await
                        .map(|builds| Some((selected, builds)))
                        .map_err(|error| error.to_string())
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                match result {
                    Ok(Some((path, builds))) => {
                        view.installation = Some(path);
                        view.builds = builds;
                        view.error = None;
                    }
                    Ok(None) => {}
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        // Dropping the foreground task stops stale results from updating the view.
        self.task = None;
        self.loading = false;
        cx.notify();
    }
}

impl Render for SourceView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = if self.loading {
            "Reading installation metadata…"
        } else if self.installation.is_some() {
            "Build metadata loaded · Archives not loaded"
        } else {
            "Select an installation to begin"
        };
        div()
            .id("source-view")
            .role(Role::Application)
            .aria_label("wow.export")
            .track_focus(&self.focus)
            .on_action(cx.listener(|view, _: &OpenInstallation, _, cx| view.open_installation(cx)))
            .on_action(cx.listener(|view, _: &CancelLoad, _, cx| view.cancel(cx)))
            .size_full()
            .flex()
            .bg(rgb(0x15191f))
            .text_color(rgb(0xe5eaf0))
            .child(
                div()
                    .w(px(230.))
                    .flex_shrink_0()
                    .bg(rgb(0x10141a))
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().text_xl().child("wow.export"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x8e9cad))
                            .child("RUST / GPUI"),
                    )
                    .child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(rgb(0x24384a))
                            .child("Source / 数据源"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x8796a5))
                            .child("Models · Maps · Textures"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x8796a5))
                            .child("Unavailable until migrated"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .p_6()
                    .gap_4()
                    .child(div().text_2xl().child("Choose a source / 选择数据源"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x9caab8))
                            .child("Inspect local World of Warcraft build metadata."),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .id("open-installation")
                                    .role(Role::Button)
                                    .aria_label("Open local installation")
                                    .px_4()
                                    .py_3()
                                    .rounded_md()
                                    .bg(rgb(0x315e86))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0x4179a8)))
                                    .on_click(
                                        cx.listener(|view, _, _, cx| view.open_installation(cx)),
                                    )
                                    .child("Open local installation (Ctrl+O)"),
                            )
                            .when(self.loading, |row| {
                                row.child(
                                    div()
                                        .id("cancel")
                                        .role(Role::Button)
                                        .aria_label("Cancel loading")
                                        .px_3()
                                        .py_3()
                                        .rounded_md()
                                        .bg(rgb(0x343c46))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|view, _, _, cx| view.cancel(cx)))
                                        .child("Cancel"),
                                )
                            }),
                    )
                    .child(div().text_sm().text_color(rgb(0x9caab8)).child(status))
                    .when_some(self.installation.as_ref(), |panel, path| {
                        panel.child(div().text_sm().child(path.display().to_string()))
                    })
                    .when_some(self.error.as_ref(), |panel, error| {
                        panel.child(
                            div()
                                .p_3()
                                .bg(rgb(0x47282d))
                                .rounded_md()
                                .child(error.clone()),
                        )
                    })
                    .child(
                        div()
                            .id("build-list")
                            .flex_1()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(self.builds.iter().map(|build| {
                                div()
                                    .p_3()
                                    .rounded_md()
                                    .bg(rgb(0x222a34))
                                    .flex()
                                    .gap_4()
                                    .child(build.product.clone())
                                    .child(build.version.clone())
                            })),
                    ),
            )
    }
}

fn verify_source(window: &mut Window, cx: &mut Context<SourceView>) {
    cx.spawn_in(window, async move |this, cx| {
        for _ in 0..10 {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(1))
                .await;
            match this.update_in(cx, |view, window, _cx| {
                if view.loading {
                    return false;
                }
                if view.error.is_some() || view.builds.is_empty() || view.installation.is_none() {
                    eprintln!("SOURCE SMOKE FAIL: {:?}", view.error);
                    std::process::exit(1);
                }
                println!("SOURCE SMOKE PASS: {} builds loaded", view.builds.len());
                window.remove_window();
                true
            }) {
                Ok(true) => return,
                Ok(false) => continue,
                Err(error) => {
                    eprintln!("SOURCE SMOKE FAIL: {error}");
                    std::process::exit(1);
                }
            }
        }
        eprintln!("SOURCE SMOKE FAIL: timed out");
        std::process::exit(1);
    })
    .detach();
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let smoke = first.as_deref() == Some(std::ffi::OsStr::new("--smoke-source"));
    let installation = if smoke { args.next() } else { first }.map(PathBuf::from);
    if smoke && installation.is_none() {
        eprintln!("Usage: wow-export-app --smoke-source <installation>");
        std::process::exit(2);
    }
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            cx.bind_keys([
                KeyBinding::new("ctrl-o", OpenInstallation, None),
                KeyBinding::new("escape", CancelLoad, None),
            ]);
            let bounds = Bounds::centered(None, size(px(960.), px(600.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("wow.export (Rust)".into()),
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(660.), px(420.))),
                    ..Default::default()
                },
                move |window, cx| {
                    cx.new(|cx| {
                        let mut view = SourceView::new(window, cx);
                        if let Some(path) = installation {
                            view.load_installation(Some(path), cx);
                        }
                        if smoke {
                            verify_source(window, cx);
                        }
                        view
                    })
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
