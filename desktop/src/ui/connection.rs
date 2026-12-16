use super::*;
use dockyard_desktop::setup::Attempt;

pub(super) struct Form {
    pub(super) data: Setup,
    field: usize,
    cursor: usize,
    selected: bool,
    pub(super) pin: Option<String>,
    pending: bool,
    pub(super) message: &'static str,
}
impl Default for Form {
    fn default() -> Self {
        Self {
            data: Setup {
                port: "22".into(),
                ..Default::default()
            },
            field: 0,
            cursor: 0,
            selected: false,
            pin: None,
            pending: false,
            message: "",
        }
    }
}
impl Form {
    fn value(&mut self) -> &mut String {
        match self.field {
            0 => &mut self.data.host,
            1 => &mut self.data.port,
            _ => &mut self.data.user,
        }
    }
    fn focus(&mut self, index: usize) {
        self.field = index;
        self.cursor = self.value().len();
        self.selected = self.cursor > 0;
    }
    // Address, port and login are restricted to ASCII. Paths use native pickers.
    fn edit(&mut self, k: &Keystroke, cx: &App) {
        let command = k.modifiers.platform || k.modifiers.control;
        let mut i = self.cursor;
        let len = self.value().len();
        match k.key.as_str() {
            "tab" => {
                self.focus((self.field + if k.modifiers.shift { 2 } else { 1 }) % 3);
                return;
            }
            "a" if command => {
                self.focus(self.field);
                return;
            }
            "left" => {
                i = if self.selected {
                    0
                } else {
                    i.saturating_sub(1)
                }
            }
            "right" => i = (i + 1).min(len),
            "backspace" | "delete" if self.selected => {
                self.value().clear();
                i = 0
            }
            "backspace" if i > 0 => {
                i -= 1;
                self.value().remove(i);
            }
            "delete" if i < len => {
                self.value().remove(i);
            }
            _ => {
                let text = if command && k.key == "v" {
                    cx.read_from_clipboard().and_then(|item| item.text())
                } else if !command {
                    k.key_char
                        .clone()
                        .or_else(|| (k.key.len() == 1).then(|| k.key.clone()))
                } else {
                    None
                };
                let Some(text) = text else { return };
                let text = text.trim();
                if text.is_empty()
                    || !text.bytes().all(|c| c.is_ascii_graphic())
                    || text.len() + if self.selected { 0 } else { len } > 253
                {
                    return;
                }
                if self.selected {
                    self.value().clear();
                    i = 0;
                }
                self.value().insert_str(i, text);
                i += text.len();
            }
        }
        self.selected = false;
        self.cursor = i;
        self.message = "";
    }
}
impl Browser {
    pub(super) fn load_servers(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.state_dir.clone() else {
            return;
        };
        let task = cx
            .background_executor()
            .spawn(async move { Setup::saved(&dir) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(saved) => this.saved = saved,
                    Err(_) => {
                        if let Some(f) = &mut this.form {
                            f.message = t::STORAGE
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn forget(&mut self, entry: Setup, cx: &mut Context<Self>) {
        let label = entry.label();
        if self.forgetting.as_ref() != Some(&label) {
            self.forgetting = Some(label);
            cx.notify();
            return;
        }
        let Some(dir) = self.state_dir.clone() else {
            return;
        };
        self.forgetting = None;
        let task = cx
            .background_executor()
            .spawn(async move { entry.forget(&dir) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if result.is_ok() {
                    this.saved.retain(|s| s.label() != label);
                    if let Some(f) = &mut this.form
                        && f.data.label() == label
                        && !f.pending
                    {
                        *f = Form::default();
                    }
                } else if let Some(f) = &mut this.form {
                    f.message = t::STORAGE;
                }
                cx.notify();
            });
        })
        .detach()
    }
    fn saved_servers(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("saved-list")
            .w(px(250.))
            .max_w_full()
            .max_h(px(420.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_xs().text_color(rgb(SECONDARY)).child(t::SAVED))
            .children(self.saved.iter().enumerate().map(|(i, entry)| {
                let label = entry.label();
                let data = entry.clone();
                let forget = entry.clone();
                let confirming = self.forgetting.as_ref() == Some(&label);
                div()
                    .id(("saved-row", i))
                    .bg(rgb(PAPER))
                    .rounded_lg()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_shrink_0()
                    .child(
                        div()
                            .id(("saved", i))
                            .debug_selector(|| format!("saved-{i}"))
                            .p_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(SELECTED)))
                            .text_color(rgb(ACCENT))
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.forgetting = None;
                                this.form = Some(Form {
                                    data: data.clone(),
                                    ..Form::default()
                                });
                                cx.notify()
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .when(confirming, |d| {
                                d.child(button(t::CANCEL).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.forgetting = None;
                                        cx.notify()
                                    },
                                )))
                            })
                            .child(
                                button(if confirming {
                                    t::CONFIRM_FORGET
                                } else {
                                    t::FORGET
                                })
                                .text_xs()
                                .text_color(rgb(SECONDARY))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| this.forget(forget.clone(), cx),
                                )),
                            ),
                    )
            }))
    }
    fn choose(&mut self, folder: bool, cx: &mut Context<Self>) {
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(if folder { t::FOLDER } else { t::KEY }.into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = result.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |this, cx| {
                    if let Some(f) = &mut this.form
                        && !f.pending
                        && f.pin.is_none()
                    {
                        if folder {
                            f.data.folder = Some(path)
                        } else {
                            f.data.key = Some(path);
                            f.data.agent = false
                        }
                        f.message = "";
                        cx.notify();
                    }
                });
            }
        })
        .detach()
    }
    fn back(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = &mut self.form
            && !f.pending
            && f.pin.take().is_none()
            && !self.sites.is_empty()
        {
            self.form = None;
        }
        cx.notify();
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &mut self.form else { return };
        if f.pending {
            return;
        }
        let Some(dir) = self.state_dir.clone() else {
            f.message = t::STORAGE;
            cx.notify();
            return;
        };
        let data = f.data.clone();
        if data.host.is_empty()
            || data.port.is_empty()
            || data.user.is_empty()
            || data.folder.is_none()
            || (!data.agent && data.key.is_none())
        {
            f.message = t::MISSING;
            cx.notify();
            return;
        }
        self.forgetting = None;
        let pin = f.pin.take();
        f.pending = true;
        f.message = t::CHECKING;
        let sites = self.sites.clone();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { data.connect(&dir, pin, sites) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let Some(f) = &mut this.form else { return };
                f.pending = false;
                f.message = "";
                match result {
                    Ok(Attempt::Verify(pin)) => f.pin = Some(pin),
                    Ok(Attempt::Connected(sites, view)) => {
                        this.active = sites.len() - 1;
                        this.folder_focus = None;
                        this.pane_focus = 1;
                        this.sites = sites;
                        this.view = *view;
                        this.selected = None;
                        this.status = t::IDLE.into();
                        this.toast = false;
                        this.form = None;
                        this.show_local = true;
                        this.load_servers(cx);
                    }
                    Err(e) => {
                        f.message = match e {
                            Problem::HostKey => t::HOST,
                            Problem::Authentication => t::AUTH,
                            Problem::Journal => t::STORAGE,
                            Problem::Profile => t::INVALID,
                            _ => t::UNREACHABLE,
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn setup_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(f) = &self.form else {
            return div().into_any_element();
        };
        let mut card =
            div()
                .flex()
                .flex_col()
                .gap_4()
                .w(px(560.))
                .max_w_full()
                .p_6()
                .rounded_xl()
                .bg(rgb(PAPER))
                .shadow_sm()
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(ACCENT))
                        .font_weight(FontWeight::BOLD)
                        .child("Dockyard   /   SFTP"),
                )
                .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(
                    if f.pin.is_some() {
                        t::VERIFY_HOST
                    } else {
                        t::SETUP
                    },
                ));
        if f.pending {
            card = card.child(format!("{}@{}:{}", f.data.user, f.data.host, f.data.port));
        } else if let Some(pin) = &f.pin {
            card = card
                .child(format!("{}@{}:{}", f.data.user, f.data.host, f.data.port))
                .child(div().bg(rgb(SURFACE)).rounded_md().p_3().child(pin.clone()))
                .child(t::ADVICE);
        } else {
            card = card.child(div().text_color(rgb(SECONDARY)).child(t::INTRO));
            let field = |i: usize, label: &'static str, value: &str, placeholder: &'static str| {
                let active = i == f.field;
                let mut text = value.to_owned();
                if active && !f.selected && !text.is_empty() {
                    text.insert(f.cursor, '│')
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(rgb(SECONDARY)).child(label))
                    .child(
                        div()
                            .id(label)
                            .debug_selector(|| label.into())
                            .cursor_text()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(if active { ACCENT } else { 0xdde3ed }))
                            .bg(rgb(if f.selected && active {
                                SELECTED
                            } else {
                                SURFACE
                            }))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .when(value.is_empty(), |d| d.text_color(rgb(SECONDARY)))
                            .child(if value.is_empty() {
                                placeholder.to_owned()
                            } else {
                                text
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(f) = &mut this.form {
                                    f.focus(i);
                                    cx.notify()
                                }
                            })),
                    )
            };
            card = card
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .child(div().flex_1().min_w_0().child(field(
                            0,
                            t::HOSTNAME,
                            &f.data.host,
                            "Address or IP",
                        )))
                        .child(
                            div()
                                .w(px(92.))
                                .child(field(1, t::PORT, &f.data.port, "22")),
                        ),
                )
                .child(field(2, t::USER, &f.data.user, "Login name"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            button(t::KEY)
                                .bg(rgb(if !f.data.agent { SELECTED } else { SURFACE }))
                                .on_click(cx.listener(|this, _, _, cx| this.choose(false, cx))),
                        )
                        .child(
                            button(t::AGENT)
                                .bg(rgb(if f.data.agent { SELECTED } else { SURFACE }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(f) = &mut this.form {
                                        f.data.agent = true;
                                        f.data.key = None;
                                        cx.notify()
                                    }
                                })),
                        )
                        .when_some(f.data.key.as_ref(), |d, k| {
                            d.child(
                                div().truncate().child(
                                    k.file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .to_string(),
                                ),
                            )
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(SECONDARY))
                        .child(t::KEY_HINT),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            button(t::FOLDER)
                                .bg(rgb(SURFACE))
                                .on_click(cx.listener(|this, _, _, cx| this.choose(true, cx))),
                        )
                        .when_some(f.data.folder.as_ref(), |d, p| {
                            d.child(div().truncate().child(p.display().to_string()))
                        }),
                );
        }
        if !f.pending && f.pin.is_none() {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(rgb(SECONDARY))
                    .child(t::REMEMBER),
            );
        }
        let action = if f.pin.is_some() {
            t::TRUST
        } else {
            t::CONNECT
        };
        card = card
            .when(!f.message.is_empty(), |d| {
                d.child(
                    div()
                        .text_color(rgb(if f.pending { SECONDARY } else { 0xb12c32 }))
                        .child(f.message),
                )
            })
            .when(!f.pending, |d| {
                d.child(
                    div()
                        .flex()
                        .gap_3()
                        .justify_end()
                        .when(f.pin.is_some() || !self.sites.is_empty(), |row| {
                            row.child(
                                button(t::BACK)
                                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                            )
                        })
                        .child(
                            div()
                                .id(action)
                                .debug_selector(|| action.into())
                                .rounded_md()
                                .cursor_pointer()
                                .hover(|d| d.bg(rgb(0x104aaa)))
                                .child(action)
                                .px_4()
                                .py_2()
                                .bg(rgb(ACCENT))
                                .text_color(rgb(PAPER))
                                .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                        ),
                )
            });
        div()
            .id("setup")
            .size_full()
            .overflow_y_scroll()
            .bg(rgb(SURFACE))
            .text_color(rgb(INK))
            .text_sm()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if let Some(f) = &mut this.form
                    && !f.pending
                {
                    match e.keystroke.key.as_str() {
                        "escape" => this.back(cx),
                        "enter" if f.pin.is_none() => this.submit(cx),
                        _ if f.pin.is_none() => {
                            f.edit(&e.keystroke, cx);
                            cx.notify()
                        }
                        _ => (),
                    }
                }
            }))
            .child(
                div()
                    .min_h_full()
                    .p_5()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_wrap()
                    .gap_4()
                    .when(
                        !self.saved.is_empty() && !f.pending && f.pin.is_none(),
                        |d| d.child(self.saved_servers(cx)),
                    )
                    .child(card),
            )
            .into_any_element()
    }
}
