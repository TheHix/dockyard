mod connection;
use connection::Form;
mod en_us;
use dockyard_core::{Cancel, Name, Problem, Queue, State};
use dockyard_desktop::model::{Request, Site, Snapshot};
use dockyard_desktop::navigation::{Move, Pane};
use dockyard_desktop::setup::Setup;
use en_us as t;
use gpui::{prelude::*, *};
use std::{path::PathBuf, sync::Arc};
mod theme {
    pub const SURFACE: u32 = 0xf6f8fc;
    pub const SIDEBAR: u32 = 0xeaf0f9dc;
    pub const INK: u32 = 0x172b46;
    pub const SECONDARY: u32 = 0x536681;
    pub const SELECTED: u32 = 0xdbeaff;
    pub const ACCENT: u32 = 0x125ecb;
    pub const PAPER: u32 = 0xffffff;
    pub const GAP: f32 = 12.;
}
use theme::*;
#[derive(Clone)]
struct Drag {
    directory: bool,
    local: bool,
    name: Name,
}
impl Render for Drag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .p_2()
            .bg(rgb(PAPER))
            .rounded_md()
            .child(self.name.as_str().to_owned())
    }
}
struct Browser {
    saved: Vec<Setup>,
    forgetting: Option<String>,
    form: Option<Form>,
    state_dir: Option<PathBuf>,
    sites: Vec<Site>,
    active: usize,
    view: Snapshot,
    show_local: bool,
    grid: [bool; 2],
    selected: Option<(usize, usize)>,
    folder_focus: Option<(usize, usize)>,
    pane_focus: usize,
    busy: Option<Cancel>,
    fraction: Option<f32>,
    status: String,
    toast: bool,
    focus: FocusHandle,
    opaque: bool,
}
fn button(label: &'static str) -> Stateful<Div> {
    div()
        .id(label)
        .debug_selector(|| label.into())
        .px_3()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .text_sm()
        .text_color(rgb(ACCENT))
        .bg(rgb(PAPER))
        .hover(|d| d.bg(rgb(SELECTED)))
        .child(label)
}
impl Browser {
    fn open(sites: Vec<Site>, opaque: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus);
        let mut browser = Browser {
            saved: vec![],
            forgetting: None,
            form: sites.is_empty().then(Form::default),
            state_dir: std::env::var_os("HOME")
                .map(|p| PathBuf::from(p).join("Library/Application Support/Dockyard")),
            sites,
            active: 0,
            view: Snapshot::default(),
            show_local: false,
            grid: [true, false],
            selected: None,
            folder_focus: None,
            pane_focus: 1,
            busy: None,
            fraction: None,
            status: String::new(),
            toast: false,
            focus,
            opaque,
        };
        if !browser.sites.is_empty() {
            browser.dispatch(Request::Refresh, cx);
        }
        browser
    }
    fn dispatch(&mut self, req: Request, cx: &mut Context<Self>) {
        self.dispatch_at(req, None, cx)
    }
    fn dispatch_at(&mut self, req: Request, candidate: Option<Site>, cx: &mut Context<Self>) {
        if self.busy.is_some() || self.form.is_some() {
            return;
        }
        let editing = matches!(req, Request::Edit(..));
        let saving = matches!(req, Request::Publish(_));
        let batch = if saving {
            Some((true, 1))
        } else if let Request::PaneDrop { upload, .. } = &req {
            Some((*upload, 1))
        } else if let Request::Batch { upload, paths } = &req {
            if paths.is_empty() || paths.len() > Queue::LIMIT {
                self.status = t::LIMIT.into();
                cx.notify();
                return;
            }
            Some((*upload, paths.len()))
        } else if matches!(req, Request::Resume(_)) {
            self.view.queued.first().map(|item| {
                (
                    item.direction == dockyard_sftp::Direction::Upload,
                    self.view.queued.len(),
                )
            })
        } else {
            None
        };
        let reviewing = matches!(req, Request::Review(_));
        let selected = match &req {
            Request::Preview(local, name) => Some((usize::from(!local), name.clone())),
            _ => None,
        };
        self.view.preview = None;
        self.selected = None;
        self.folder_focus = None;
        let site = candidate
            .as_ref()
            .unwrap_or(&self.sites[self.active])
            .clone();
        let c = Cancel::default();
        self.busy = Some(c.clone());
        self.toast = false;
        self.status = batch.map_or_else(|| "…".into(), |(_, n)| format!("{} · {n}", t::QUEUE));
        cx.notify();
        // Keep only the newest progress sample. A large tree must not queue a frame per block.
        let (sender, receiver) = async_channel::bounded(1);
        let task = cx.background_executor().spawn(async move {
            if let Request::PaneDrop {
                upload: true, path, ..
            } = &req
                && std::env::var_os("DOCKYARD_INTERACTIVE").is_some()
                && !site.is_sample_path(path)
            {
                return Err(Problem::Name);
            }
            if let Request::Batch {
                upload: true,
                paths,
            } = &req
                && std::env::var_os("DOCKYARD_INTERACTIVE").is_some()
                && paths.iter().any(|path| !site.is_sample_path(path))
            {
                return Err(Problem::Name);
            }
            site.run_progress(req, c, |p| {
                let _ = sender.force_send(p);
            })
        });
        cx.spawn(async move |this, cx| {
            while let Ok(update) = receiver.recv().await {
                let _ = this.update(cx, |this, cx| {
                    if this.busy.as_ref().is_some_and(Cancel::requested) {
                        this.status = t::STOPPING.into();
                    } else {
                        this.status = t::progress(&update);
                        if let dockyard_sftp::Progress::Copying {
                            index,
                            total,
                            bytes,
                            size,
                            ..
                        } = update
                        {
                            let part = if size == 0 {
                                0.
                            } else {
                                (bytes as f32 / size as f32).min(1.)
                            };
                            this.fraction = Some((index as f32 + part) / total as f32);
                        }
                    }
                    cx.notify()
                });
            }
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = None;
                this.fraction = None;
                this.toast = batch.is_some() || result.is_err();
                this.status = match result {
                    Ok(mut view) => {
                        if let Some(site) = candidate {
                            this.sites[this.active] = site;
                        }
                        if editing || view.stopped.is_some() {
                            view.folders = std::mem::take(&mut this.view.folders);
                            view.files = std::mem::take(&mut this.view.files);
                            if editing {
                                view.queued = std::mem::take(&mut this.view.queued);
                            }
                        }
                        let msg = match view.stopped {
                            Some(State::Failed(Problem::Conflict)) if saving => {
                                t::EDIT_CONFLICT.into()
                            }
                            Some(State::Cancelled) => t::CANCELLED.into(),
                            Some(State::Unconfirmed | State::Failed(Problem::RetryBlocked)) => {
                                t::REVIEW.into()
                            }
                            Some(State::Failed(Problem::Conflict)) => t::CONFLICT.into(),
                            Some(_) => t::FAILED.into(),
                            None if reviewing => t::MATCHED.into(),
                            None => batch.map_or_else(
                                || t::IDLE.into(),
                                |(up, _)| {
                                    t::summary(view.completed, view.directories, view.skipped, up)
                                },
                            ),
                        };
                        this.selected = selected.and_then(|(p, name)| {
                            view.files[p]
                                .iter()
                                .position(|n| n == &name)
                                .map(|i| (p, i))
                        });
                        this.view = view;
                        msg
                    }
                    Err(Problem::Name | Problem::Profile | Problem::Io) if candidate.is_some() => {
                        t::CANNOT_OPEN.into()
                    }
                    Err(Problem::Name) if std::env::var_os("DOCKYARD_INTERACTIVE").is_some() => {
                        t::SAMPLES_ONLY.into()
                    }
                    Err(Problem::Full) => t::TREE_LIMIT.into(),
                    Err(Problem::Unsupported) if batch.is_some() => t::TOO_LARGE.into(),
                    Err(Problem::RetryBlocked) => t::REVIEW.into(),
                    Err(Problem::Unsupported) => t::TEXT_ONLY.into(),
                    Err(Problem::Conflict) => t::CONFLICT.into(),
                    Err(Problem::QueueOccupied) => t::BUSY.into(),
                    Err(Problem::Authentication) => t::AUTH.into(),
                    Err(Problem::HostKey) => t::HOST.into(),
                    Err(_) => t::FAILED.into(),
                };
                cx.notify()
            });
        })
        .detach();
    }
    fn transfer(&mut self, local: bool, name: &Name, directory: bool, cx: &mut Context<Self>) {
        let path = self.sites[self.active].local.join(name.as_str());
        self.dispatch(
            Request::PaneDrop {
                upload: local,
                path,
                directory,
            },
            cx,
        )
    }
    fn select(&mut self, p: usize, i: usize, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if let Some(name) = self.view.files[p].get(i).cloned() {
            self.pane_focus = p;
            self.dispatch(Request::Preview(p == 0, name), cx);
        }
    }
    fn navigate(&mut self, p: usize, step: Move, cx: &mut Context<Self>) {
        if self.busy.is_some() || self.view.edit.is_some() {
            return;
        }
        let pane = if p == 0 { Pane::Local } else { Pane::Remote };
        if let Ok(site) = self.sites[self.active].navigate(pane, step) {
            self.pane_focus = p;
            self.dispatch_at(Request::Refresh, Some(site), cx);
        }
    }
    fn focus_row(&mut self, p: usize, row: usize, cx: &mut Context<Self>) {
        if p != self.pane_focus {
            self.folder_focus = None;
            self.selected = None;
            self.view.preview = None;
            cx.notify();
        }
        self.pane_focus = p;
        if row < self.view.folders[p].len() {
            self.folder_focus = Some((p, row));
            self.selected = None;
            self.view.preview = None;
            cx.notify();
        } else {
            self.select(p, row - self.view.folders[p].len(), cx)
        }
    }
    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        if key == "escape" {
            if let Some(c) = &self.busy {
                c.request()
            }
            return;
        }
        if self.busy.is_some() || self.view.edit.is_some() {
            return;
        }
        let p = self.pane_focus;
        let row = self
            .folder_focus
            .map(|(_, i)| i)
            .or_else(|| self.selected.map(|(_, i)| self.view.folders[p].len() + i));
        match key {
            "backspace" | "up" if key == "backspace" || e.keystroke.modifiers.platform => {
                let len = self.sites[self.active]
                    .location(if p == 0 { Pane::Local } else { Pane::Remote })
                    .path()
                    .len();
                if len > 0 {
                    self.navigate(p, Move::Ancestor(len - 1), cx)
                }
            }
            "down" => self.focus_row(p, row.map_or(0, |i| i + 1), cx),
            "up" => self.focus_row(p, row.unwrap_or(0).saturating_sub(1), cx),
            "left" if self.show_local => self.focus_row(0, 0, cx),
            "right" => self.focus_row(1, 0, cx),
            "enter" => {
                if let Some((pane, i)) = self.folder_focus
                    && let Some(n) = self.view.folders[pane].get(i).cloned()
                {
                    self.navigate(pane, Move::Enter(n), cx)
                } else if let Some((pane, i)) = self.selected
                    && let Some(n) = self.view.files[pane].get(i).cloned()
                {
                    self.transfer(pane == 0, &n, false, cx)
                }
            }
            _ => (),
        }
    }
    fn path_bar(&self, p: usize, cx: &Context<Self>) -> impl IntoElement {
        let site = &self.sites[self.active];
        let location = site.location(if p == 0 { Pane::Local } else { Pane::Remote });
        let path = location.path();
        let depth = path.len();
        let controls = [
            ("‹", Move::Back, location.can_back()),
            ("›", Move::Forward, location.can_forward()),
            ("↑", Move::Ancestor(depth.saturating_sub(1)), depth > 0),
        ];
        let root = if p == 0 {
            site.local
                .ancestors()
                .nth(depth)
                .and_then(|d| d.file_name())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "/".into())
        } else {
            "~".into()
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .text_sm()
            .children(
                controls
                    .into_iter()
                    .enumerate()
                    .map(|(i, (label, step, enabled))| {
                        div()
                            .id(("nav", i))
                            .debug_selector(|| format!("nav-{p}-{i}"))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_lg()
                            .child(label)
                            .text_color(rgb(if enabled { ACCENT } else { 0xb3bfce }))
                            .when(enabled, |d| {
                                d.cursor_pointer().hover(|d| d.bg(rgb(SELECTED))).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.navigate(p, step.clone(), cx)
                                    }),
                                )
                            })
                    }),
            )
            .child(
                div()
                    .id("trail")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .overflow_x_scroll()
                    .children(
                        std::iter::once(root)
                            .chain(path.iter().map(|n| n.as_str().to_owned()))
                            .enumerate()
                            .map(|(i, label)| {
                                div()
                                    .id(("crumb", i))
                                    .debug_selector(|| format!("crumb-{p}-{i}"))
                                    .flex_shrink_0()
                                    .rounded_md()
                                    .px_1()
                                    .py_1()
                                    .child(if i == 0 {
                                        label
                                    } else {
                                        format!(" /  {label}")
                                    })
                                    .when(i == depth, |d| d.font_weight(FontWeight::SEMIBOLD))
                                    .when(i < depth, |d| {
                                        d.cursor_pointer()
                                            .text_color(rgb(ACCENT))
                                            .hover(|d| d.bg(rgb(SELECTED)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.navigate(p, Move::Ancestor(i), cx)
                                            }))
                                    })
                            }),
                    ),
            )
    }
    fn pane(&self, p: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let local = p == 0;
        let grid = self.grid[p];
        let title = if local {
            t::LOCAL.to_string()
        } else {
            self.sites[self.active].label.clone()
        };
        let folders = self.view.folders[p].iter().enumerate().map(|(i, n)| {
            let name = n.clone();
            div()
                .id(("folder", i))
                .debug_selector(|| format!("folder-{p}-{i}"))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_2()
                .rounded_md()
                .p_2()
                .when(grid, |d| {
                    d.w(px(134.)).h(px(92.)).flex_col().justify_center()
                })
                .when(!grid, |d| d.w_full())
                .when(self.folder_focus == Some((p, i)), |d| d.bg(rgb(SELECTED)))
                .hover(|d| d.bg(rgb(SELECTED)))
                .on_drag(
                    Drag {
                        directory: true,
                        local,
                        name: name.clone(),
                    },
                    |drag, _, _, cx| cx.new(|_| drag.clone()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(p, Move::Enter(name.clone()), cx)
                }))
                .child(div().when(grid, |d| d.text_2xl()).child("📁"))
                .child(div().max_w_full().truncate().child(n.as_str().to_owned()))
        });
        let rows = self.view.files[p]
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let drag = Drag {
                    directory: false,
                    local,
                    name: name.clone(),
                };
                div()
                    .id(("file", i))
                    .debug_selector(|| format!("file-{p}-{i}"))
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .p_2()
                    .cursor_pointer()
                    .when(grid, |d| {
                        d.w(px(134.)).h(px(92.)).flex_col().justify_center()
                    })
                    .when(!grid, |d| d.w_full())
                    .bg(rgb(if self.selected == Some((p, i)) {
                        SELECTED
                    } else {
                        PAPER
                    }))
                    .hover(|d| d.bg(rgb(SELECTED)))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(p, i, cx)))
                    .on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
                    .child(
                        div()
                            .text_color(rgb(ACCENT))
                            .when(grid, |d| d.text_2xl())
                            .child("▤"),
                    )
                    .child(div().truncate().child(name.as_str().to_owned()))
            })
            .collect::<Vec<_>>();
        div()
            .id(("pane", p))
            .debug_selector(|| format!("pane-{p}"))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_xl()
            .bg(rgb(PAPER))
            .on_drop(cx.listener(move |this, item: &Drag, _, cx| {
                if item.local != local {
                    this.transfer(item.local, &item.name, item.directory, cx)
                }
            }))
            .when(!local, |d| {
                d.on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| {
                    this.dispatch(
                        Request::Batch {
                            upload: true,
                            paths: files.paths().to_vec(),
                        },
                        cx,
                    )
                }))
            })
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        button(if grid { t::LIST } else { t::GRID }).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.grid[p] = !grid;
                                cx.notify()
                            },
                        )),
                    ),
            )
            .child(self.path_bar(p, cx))
            .child(
                div().id("files").flex_1().overflow_y_scroll().child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .when(rows.is_empty() && self.view.folders[p].is_empty(), |d| {
                            d.child(t::EMPTY)
                        })
                        .children(folders)
                        .children(rows),
                ),
            )
    }
    fn preview(&self) -> AnyElement {
        let Some(bytes) = self.view.preview.as_ref() else {
            return div().into_any_element();
        };
        let mut box_ = div()
            .h(px(128.))
            .p_3()
            .bg(rgb(PAPER))
            .rounded_lg()
            .flex()
            .gap_4()
            .child(t::PREVIEW);
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(&[255, 216, 255]) {
            let format = if bytes[0] == 255 {
                ImageFormat::Jpeg
            } else {
                ImageFormat::Png
            };
            box_ = box_.child(
                img(Arc::new(Image::from_bytes(format, bytes.clone())))
                    .size(px(104.))
                    .object_fit(ObjectFit::Contain),
            );
        } else {
            let text = std::str::from_utf8(bytes)
                .unwrap_or(t::BINARY)
                .chars()
                .take(360)
                .collect::<String>();
            box_ = box_.child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .text_color(rgb(SECONDARY))
                    .child(text),
            )
        }
        box_.into_any_element()
    }
}
impl Render for Browser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.form.is_some() {
            return self.setup_view(cx).into_any_element();
        }
        let side = div()
            .w(px(196.))
            .h_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .bg(rgba(if self.opaque { SIDEBAR | 255 } else { SIDEBAR }))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Dockyard"),
            )
            .child(
                div()
                    .mt_5()
                    .text_xs()
                    .text_color(rgb(SECONDARY))
                    .child(t::SERVERS),
            )
            .when(
                self.busy.is_none()
                    && self.view.edit.is_none()
                    && std::env::var_os("DOCKYARD_INTERACTIVE").is_none(),
                |d| {
                    d.child(button(t::ADD).on_click(cx.listener(|this, _, _, cx| {
                        this.form = Some(Form::default());
                        cx.notify()
                    })))
                },
            )
            .children(self.sites.iter().enumerate().map(|(i, s)| {
                div()
                    .id(("site", i))
                    .rounded_md()
                    .p_2()
                    .cursor_pointer()
                    .when(i == self.active, |d| {
                        d.bg(rgb(SELECTED)).text_color(rgb(ACCENT))
                    })
                    .truncate()
                    .child(s.label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.busy.is_none() && this.view.edit.is_none() {
                            this.active = i;
                            this.pane_focus = 1;
                            this.view = Snapshot::default();
                            this.selected = None;
                            this.dispatch(Request::Refresh, cx)
                        }
                    }))
            }));
        let toolbar = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                button(if self.show_local { t::HIDE } else { t::SHOW }).on_click(cx.listener(
                    |this, _, _, cx| {
                        if this.busy.is_some() {
                            return;
                        }
                        this.folder_focus = None;
                        this.pane_focus = 1;
                        this.show_local = !this.show_local;
                        this.selected = None;
                        this.view.preview = None;
                        cx.notify()
                    },
                )),
            )
            .child(
                button(t::REFRESH)
                    .on_click(cx.listener(|this, _, _, cx| this.dispatch(Request::Refresh, cx))),
            )
            .when_some(self.selected, |d, (p, i)| {
                d.child(
                    button(if p == 0 { t::UPLOAD } else { t::DOWNLOAD }).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if let Some(n) = this.view.files[p].get(i).cloned() {
                                this.transfer(p == 0, &n, false, cx)
                            }
                        },
                    )),
                )
            });
        let toolbar = toolbar.when(
            self.selected.is_some_and(|(p, _)| p == 1)
                && std::env::var_os("DOCKYARD_EDITOR").is_some(),
            |d| {
                d.child(button(t::EDIT).on_click(cx.listener(|this, _, _, cx| {
                    let Some(editor) = std::env::var_os("DOCKYARD_EDITOR") else {
                        this.status = t::EDITOR.into();
                        cx.notify();
                        return;
                    };
                    if let Some((1, i)) = this.selected
                        && let Some(n) = this.view.files[1].get(i)
                    {
                        this.dispatch(Request::Edit(n.clone(), editor.into()), cx)
                    }
                })))
            },
        );
        let edit_panel = self.view.edit.clone().map(|edit| {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap_3()
                .bg(rgb(PAPER))
                .rounded_lg()
                .p_3()
                .child(format!("{} · {}", t::LOCAL_EDIT, edit.path.display()))
                .child(div().id("diff").flex_1().overflow_y_scroll().child(
                    if edit.diff.is_empty() {
                        t::UNCHANGED.to_owned()
                    } else {
                        edit.diff.clone()
                    },
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(button(t::KEEP).on_click(cx.listener(|this, _, _, cx| {
                            this.view.edit = None;
                            cx.notify()
                        })))
                        .when(!edit.diff.is_empty(), |d| {
                            d.child(edit.copy.as_str().to_owned()).child(
                                button(t::SAVE_COPY).on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.dispatch(Request::Publish(edit.clone()), cx)
                                    },
                                )),
                            )
                        }),
                )
        });
        let recovery = self.view.queued.first().map(|first| {
            let id = first.id;
            let review = first.needs_review;
            let action = if first.direction == dockyard_sftp::Direction::Upload {
                t::UPLOAD
            } else {
                t::DOWNLOAD
            };
            div()
                .flex()
                .flex_col()
                .gap_1()
                .rounded_lg()
                .bg(rgb(PAPER))
                .p_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(format!(
                            "{} · {} · {}",
                            t::QUEUE,
                            action,
                            self.view.queued.len()
                        ))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(button(if review { t::CHECK } else { t::RESUME }).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.dispatch(
                                            if review {
                                                Request::Review(id)
                                            } else {
                                                Request::Resume(id)
                                            },
                                            cx,
                                        )
                                    }),
                                ))
                                .when(!review, |d| {
                                    d.child(button(t::CLEAR).on_click(cx.listener(
                                        move |this, _, _, cx| this.dispatch(Request::Clear(id), cx),
                                    )))
                                }),
                        ),
                )
                .child(
                    div()
                        .id("remaining")
                        .max_h(px(74.))
                        .overflow_y_scroll()
                        .children(self.view.queued.iter().take(64).map(|item| {
                            div()
                                .text_sm()
                                .child(item.local_path().display().to_string())
                        })),
                )
        });
        let footer = div()
            .flex()
            .items_center()
            .gap_3()
            .child(t::QUEUE)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .text_color(rgb(SECONDARY))
                            .child(self.status.clone()),
                    )
                    .when_some(self.fraction, |d, f| {
                        d.child(
                            div()
                                .id("progress")
                                .w_full()
                                .h(px(4.))
                                .rounded_md()
                                .bg(rgb(SELECTED))
                                .child(div().h_full().rounded_md().bg(rgb(ACCENT)).w(relative(f))),
                        )
                    }),
            )
            .when(self.busy.is_some(), |d| {
                d.child(button(t::CANCEL).on_click(cx.listener(|this, _, _, _| {
                    if let Some(c) = &this.busy {
                        c.request()
                    }
                })))
            });
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .flex()
            .text_sm()
            .text_color(rgb(INK))
            .child(side)
            .child(
                div()
                    .size_full()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(GAP))
                    .p_4()
                    .bg(rgb(SURFACE))
                    .when(edit_panel.is_none(), |d| {
                        d.child(toolbar)
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .gap(px(GAP))
                                    .when(self.show_local, |d| d.child(self.pane(0, cx)))
                                    .child(self.pane(1, cx)),
                            )
                            .child(self.preview())
                    })
                    .when(
                        edit_panel.is_none() && !self.view.other_queues.is_empty(),
                        |d| {
                            d.child(
                                div()
                                    .id("other-queues")
                                    .max_h(px(74.))
                                    .overflow_y_scroll()
                                    .children(self.view.other_queues.iter().enumerate().map(
                                        |(i, path)| {
                                            let target = path.clone();
                                            let label = path
                                                .iter()
                                                .map(Name::as_str)
                                                .collect::<Vec<_>>()
                                                .join("/");
                                            div()
                                                .id(("queue-folder", i))
                                                .cursor_pointer()
                                                .rounded_md()
                                                .p_1()
                                                .text_color(rgb(ACCENT))
                                                .hover(|d| d.bg(rgb(SELECTED)))
                                                .child(format!("{}  ~/{label}", t::OPEN_QUEUE))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.navigate(
                                                        1,
                                                        Move::Queue(target.clone()),
                                                        cx,
                                                    )
                                                }))
                                        },
                                    )),
                            )
                        },
                    )
                    .children(edit_panel)
                    .children(recovery)
                    .when(
                        !self.view.conflicts.is_empty() && self.busy.is_none(),
                        |d| {
                            d.child(
                                div()
                                    .id("kept")
                                    .max_h(px(74.))
                                    .overflow_y_scroll()
                                    .bg(rgb(PAPER))
                                    .p_2()
                                    .rounded_md()
                                    .child(
                                        div().text_xs().text_color(rgb(SECONDARY)).child(t::KEPT),
                                    )
                                    .children(
                                        self.view.conflicts.iter().map(|p| {
                                            div().text_sm().child(p.display().to_string())
                                        }),
                                    ),
                            )
                        },
                    )
                    .child(footer)
                    .when(self.toast, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom(px(52.))
                                .right_6()
                                .rounded_lg()
                                .shadow_md()
                                .p_3()
                                .flex()
                                .items_center()
                                .gap_3()
                                .bg(rgb(INK))
                                .text_color(rgb(PAPER))
                                .child(self.status.clone())
                                .child(button(t::DISMISS).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.toast = false;
                                        cx.notify()
                                    },
                                ))),
                        )
                    }),
            )
            .into_any_element()
    }
}
pub fn launch() {
    let args = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let sites = Site::profiles(&args);
    let Ok(sites) = sites else {
        eprintln!(
            "Could not open Dockyard. Check PROFILE KEY STATE_DIR LOCAL_DIR for each server."
        );
        std::process::exit(1);
    };
    let opaque = std::env::var_os("DOCKYARD_OPAQUE").is_some();
    #[cfg(target_os = "macos")]
    let opaque = opaque
        || std::process::Command::new("/usr/bin/defaults")
            .args(["read", "com.apple.universalaccess", "reduceTransparency"])
            .output()
            .is_ok_and(|out| out.status.success() && out.stdout.starts_with(b"1"));
    Application::new().run(move |cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1080.), px(720.)), cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_background: if opaque {
                    WindowBackgroundAppearance::Opaque
                } else {
                    WindowBackgroundAppearance::Blurred
                },
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| {
                    let mut browser = Browser::open(sites, opaque, window, cx);
                    if browser.form.is_some() {
                        browser.load_servers(cx);
                    }
                    browser
                })
            },
        );
        if window.is_err() {
            eprintln!("Could not open Dockyard.");
            cx.quit()
        } else {
            cx.activate(true)
        }
    });
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::{Browser, t};
    use gpui::{Modifiers, MouseButton, TestAppContext, point, px, size};
    #[gpui::test]
    fn setup_input(cx: &mut TestAppContext) {
        let (browser, cx) =
            cx.add_window_view(|window, cx| Browser::open(vec![], true, window, cx));
        cx.simulate_resize(size(px(860.), px(670.)));
        cx.run_until_parked();
        let connect = cx.debug_bounds(t::CONNECT).unwrap().center();
        cx.simulate_click(connect, Modifiers::none());
        cx.run_until_parked();
        browser.update(cx, |b, _| {
            assert_eq!(b.form.as_ref().unwrap().message, t::MISSING)
        });
        cx.simulate_keystrokes("a b c backspace tab 2 3 tab u");
        cx.run_until_parked();
        browser.update(cx, |b, _| {
            let f = &b.form.as_ref().unwrap().data;
            assert_eq!((&*f.host, &*f.port, &*f.user), ("ab", "23", "u"));
            assert!(b.sites.is_empty());
        });
    }

    #[gpui::test]
    #[ignore = "Run scripts/openssh.sh --ui-check"]
    fn drag_then_preview(cx: &mut TestAppContext) {
        let root = std::path::PathBuf::from(std::env::var_os("DOCKYARD_FIXTURE").unwrap());
        let profile = std::fs::read_to_string(root.join("Loopback")).unwrap();
        let field = |key: &str| {
            profile
                .lines()
                .find_map(|line| line.strip_prefix(key))
                .unwrap()
                .trim()
                .to_string()
        };
        let (browser, cx) =
            cx.add_window_view(|window, cx| Browser::open(vec![], true, window, cx));
        cx.simulate_resize(size(px(1080.), px(720.)));
        browser.update(cx, |b, cx| {
            b.state_dir = Some(root.join("ui-state"));
            let f = &mut b.form.as_mut().unwrap().data;
            f.host = field("HostName");
            f.port = field("Port");
            f.user = field("User");
            f.key = Some(root.join("client"));
            f.folder = Some(root.join("Mac"));
            cx.notify();
        });
        cx.run_until_parked();
        let connect = cx.debug_bounds(t::CONNECT).unwrap().center();
        cx.simulate_click(connect, Modifiers::none());
        cx.run_until_parked();
        browser.update(cx, |b, _| {
            assert_eq!(b.form.as_ref().unwrap().pin, Some(field("Fingerprint")));
            assert!(b.sites.is_empty());
        });
        let trust = cx.debug_bounds(t::TRUST).unwrap().center();
        cx.simulate_click(trust, Modifiers::none());
        cx.run_until_parked();
        browser.update(cx, |b, _| {
            assert!(b.form.is_none());
            assert_eq!(b.sites.len(), 1);
            assert_eq!(b.view.files[1].len(), 2);
        });
        let from = cx.debug_bounds("file-0-2").unwrap().center();
        let to = cx.debug_bounds("pane-1").unwrap().center();

        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            from + point(px(12.), px(3.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();

        browser.update(cx, |b, _| {
            assert_eq!(b.view.completed, 1);
            assert_eq!(
                std::fs::read(root.join("remote/photo-03.png")).unwrap(),
                std::fs::read(root.join("Mac/photo-03.png")).unwrap()
            );
            assert_eq!(b.view.files[1].len(), 3);
            assert!(b.toast);
        });
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        browser.update(cx, |b, _| {
            assert_eq!(b.selected, Some((1, 0)));
            assert!(
                b.view
                    .preview
                    .as_ref()
                    .is_some_and(|p| p.starts_with(b"\x89PNG"))
            );
        });

        let state = root.join("ui-state");
        let setup = dockyard_desktop::setup::Setup {
            host: field("HostName"),
            port: field("Port"),
            user: field("User"),
            agent: false,
            key: Some(root.join("client")),
            folder: Some(root.join("Mac")),
        };
        let reconnected = setup.connect(&state, None, vec![]).unwrap();
        assert!(matches!(
            reconnected,
            dockyard_desktop::setup::Attempt::Connected(..)
        ));
        let pin = std::fs::read_dir(&state)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "pin"))
            .unwrap();
        let different = format!("SHA256:{}", "A".repeat(43));
        std::fs::write(&pin, &different).unwrap();
        let mismatch = setup.connect(&state, None, vec![]);
        assert!(matches!(mismatch, Err(dockyard_core::Problem::HostKey)));
        assert_eq!(std::fs::read_to_string(&pin).unwrap(), different);
        std::fs::write(pin, field("Fingerprint")).unwrap();
    }
    #[gpui::test]
    #[ignore = "Run scripts/openssh.sh --ui-check after the first connection process exits"]
    fn restore_and_navigate(cx: &mut TestAppContext) {
        let root = std::path::PathBuf::from(std::env::var_os("DOCKYARD_FIXTURE").unwrap());
        let local = root.join("Mac/Local folder/Nested");
        let remote = root.join("remote/Server folder/Inner");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::write(remote.join("note.txt"), b"nested note").unwrap();
        let (browser, cx) = cx.add_window_view(|window, cx| {
            let mut b = Browser::open(vec![], true, window, cx);
            b.state_dir = Some(root.join("ui-state"));
            b.load_servers(cx);
            b
        });
        cx.simulate_resize(size(px(1080.), px(720.)));
        cx.run_until_parked();
        macro_rules! click {
            ($label:expr) => {{
                let pos = cx.debug_bounds($label).expect($label).center();
                cx.simulate_click(pos, Modifiers::none());
                cx.run_until_parked();
            }};
        }
        click!("saved-0");
        browser.update(cx, |b, _| {
            assert!(b.sites.is_empty());
            let data = &b.form.as_ref().unwrap().data;
            assert_eq!(data.key.as_ref(), Some(&root.join("client")));
            assert_eq!(data.folder.as_ref(), Some(&root.join("Mac")));
        });
        click!(t::CONNECT);
        click!("folder-0-0");
        click!("folder-0-0");
        click!("folder-1-0");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        browser.update(cx, |b, _| {
            assert_eq!(b.sites[0].local, local);
            assert_eq!(b.view.files[1][0].as_str(), "note.txt");
        });
        click!("file-1-0");
        click!(t::DOWNLOAD);
        assert_eq!(
            std::fs::read(local.join("note.txt")).unwrap(),
            b"nested note"
        );
        std::fs::write(local.join("send.txt"), b"second direction").unwrap();
        click!(t::REFRESH);
        click!("file-0-1");
        click!(t::UPLOAD);
        assert_eq!(
            std::fs::read(remote.join("send.txt")).unwrap(),
            b"second direction"
        );
        macro_rules! drag_folder {
            ($src:expr,$dst:expr) => {{
                let from = cx.debug_bounds($src).unwrap().center();
                let to = cx.debug_bounds($dst).unwrap().center();

                cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
                cx.simulate_mouse_move(
                    from + point(px(12.), px(3.)),
                    MouseButton::Left,
                    Modifiers::none(),
                );
                cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
                cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
                cx.run_until_parked();
            }};
        }
        for dir in [
            local.join("Album/Empty"),
            local.join("Album/sub"),
            remote.join("Album/sub"),
            remote.join("Backup/deep"),
        ] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(local.join("Album/sub/new"), b"upload").unwrap();
        std::fs::write(local.join("Album/sub/leaf"), b"other").unwrap();
        std::fs::write(remote.join("Album/sub/leaf"), b"original").unwrap();
        std::fs::write(remote.join("Backup/deep/copy"), b"download").unwrap();
        click!(t::REFRESH);
        drag_folder!("folder-0-0", "pane-1");
        assert_eq!(
            std::fs::read(remote.join("Album/sub/new")).unwrap(),
            b"upload"
        );
        assert_eq!(
            std::fs::read(remote.join("Album/sub/leaf")).unwrap(),
            b"original"
        );
        assert!(remote.join("Album/Empty").is_dir());
        browser.update(cx, |b, _| {
            assert_eq!(b.view.completed, 1);
            assert_eq!(b.view.skipped, 1);
        });
        drag_folder!("folder-1-1", "pane-0");
        assert_eq!(
            std::fs::read(local.join("Backup/deep/copy")).unwrap(),
            b"download"
        );
        click!("nav-1-2");
        click!("nav-1-0");
        click!("nav-1-1");
        click!("crumb-0-1");
        cx.simulate_keystrokes("backspace");
        cx.run_until_parked();
        browser.update(cx, |b, _| {
            assert_eq!(b.sites[0].local, root.join("Mac"));
            assert_eq!(b.view.folders[1][0].as_str(), "Inner");
        });
        click!("crumb-1-0");
        browser.update(cx, |b, _| {
            assert_eq!(b.view.folders[1][0].as_str(), "Server folder")
        });
        click!(t::ADD);
        click!(t::FORGET);
        click!(t::CONFIRM_FORGET);
        browser.update(cx, |b, _| assert!(b.saved.is_empty()));
        assert!(root.join("client").is_file());
    }
}
