//! Modal dialogs: what they ask, how they look, and what OK does.

use crate::{Cancel, Confirm, Workspace, fs, places, task_ui, tasks::Op, theme::{Theme, u}};
use gpui::{AnyElement, Context, Entity, FocusHandle, Window, div, prelude::*};
use gpui_component::input::{Input, InputState};
use std::path::{Path, PathBuf};

pub struct Dialog {
    title: String,
    body: String,
    input: Option<Entity<InputState>>,
    kind: DialogKind,
    focus: FocusHandle,
}

pub enum DialogKind {
    Transfer(Op, Vec<PathBuf>),
    MkDir,
    NewFile,
    Delete(Vec<PathBuf>),
    /// None: new submenu; Some: rename that bookmark
    BookmarkName(Option<usize>),
    RemoveBookmark(usize),
    Quit,
}

/// `"name"` for one path, `N items` for more.
pub fn count(paths: &[PathBuf]) -> String {
    match paths {
        [one] => format!("\"{}\"", crate::panel::label(one)),
        _ => format!("{} items", paths.len()),
    }
}

impl Workspace {
    /// `value` Some shows a text input with it.
    pub fn open_dialog(&mut self, title: String, body: String, value: Option<String>, kind: DialogKind, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        let input = value.map(|v| cx.new(|cx| InputState::new(window, cx).default_value(v)));
        match &input {
            Some(i) => i.update(cx, |s, cx| s.focus(window, cx)),
            None => window.focus(&focus),
        }
        self.dialog = Some(Dialog { title, body, input, kind, focus });
        cx.notify();
    }

    pub fn transfer(&mut self, op: Op, window: &mut Window, cx: &mut Context<Self>) {
        let srcs = self.panels[self.active].tab().targets();
        if srcs.is_empty() {
            return;
        }
        let dest = self.panels[1 - self.active].tab().path.display().to_string();
        let verb = task_ui::op_name(op);
        self.open_dialog(format!("{verb} {}", count(&srcs)), "To folder:".into(), Some(dest), DialogKind::Transfer(op, srcs), window, cx);
    }

    fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        self.focus_active(window, cx);
    }

    fn confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.dialog.take() else { return };
        let text = d.input.map(|i| i.read(cx).value().trim().to_string()).unwrap_or_default();
        let pi = self.active;
        let dir = self.panels[pi].tab().path.clone();
        match d.kind {
            DialogKind::Transfer(op, srcs) if !text.is_empty() => self.start_task(op, srcs, Some(fs::resolve(&dir, &text)), cx),
            DialogKind::Delete(srcs) => self.start_task(Op::Delete, srcs, None, cx),
            DialogKind::BookmarkName(i) if !text.is_empty() => self.name_bookmark(i, text, cx),
            DialogKind::RemoveBookmark(i) => self.edit_level(cx, |items, cur| places::remove_at(items, cur, i)),
            DialogKind::Quit => cx.quit(), // on_app_quit saves the config
            DialogKind::MkDir | DialogKind::NewFile if !text.is_empty() => {
                let is_dir = matches!(d.kind, DialogKind::MkDir);
                let path = dir.join(&text);
                let first = Path::new(&text).components().next().map(|c| c.as_os_str().to_string_lossy().into_owned());
                cx.spawn_in(window, async move |this, cx| {
                    let p = path.clone();
                    let r = cx.background_executor().spawn(async move { fs::create(&p, is_dir) }).await;
                    this.update_in(cx, |ws, window, cx| match r {
                        Ok(()) => {
                            ws.panels[pi].tab_mut().focus_name = first;
                            ws.load(pi, cx);
                        }
                        Err(e) => ws.notify_err(format!("{}: {e}", path.display()), window, cx),
                    })
                    .ok();
                })
                .detach();
            }
            _ => {}
        }
        self.focus_active(window, cx);
    }

    pub fn render_dialog(&self, d: &Dialog, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.global::<Theme>().clone();
        let danger = matches!(d.kind, DialogKind::Delete(_) | DialogKind::RemoveBookmark(_));
        let btn = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded(u(t.radius))
                .cursor_pointer()
                .when(primary, |b| b.bg(if danger { t.danger } else { t.text_accent }).text_color(gpui::white()))
                .when(!primary, |b| b.border_1().border_color(t.surface_line).hover(|s| s.bg(t.surface_high)))
                .child(label)
        };
        let ok = match d.kind {
            _ if danger => "Delete",
            DialogKind::Quit => "Quit",
            _ => "OK",
        };
        div()
            .track_focus(&d.focus)
            .key_context("Overlay Dialog")
            .on_action(cx.listener(|ws, _: &Confirm, window, cx| ws.confirm_dialog(window, cx)))
            .on_action(cx.listener(|ws, _: &Cancel, window, cx| ws.close_dialog(window, cx)))
            .w(u(520.))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(u(t.radius * 2.))
            .bg(t.surface_mid)
            .border_1()
            .border_color(t.surface_line)
            .shadow_lg()
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_size(u(15.)).child(d.title.clone()))
            .when(!d.body.is_empty(), |el| el.child(div().text_color(t.text_secondary).child(d.body.clone())))
            .when_some(d.input.as_ref(), |el, i| el.child(Input::new(i)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(btn("dlg-cancel", "Cancel", false).on_click(cx.listener(|ws, _, window, cx| ws.close_dialog(window, cx))))
                    .child(btn("dlg-ok", ok, true).on_click(cx.listener(|ws, _, window, cx| ws.confirm_dialog(window, cx)))),
            )
            .into_any_element()
    }
}
