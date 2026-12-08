//! F3 viewer: text (with syntax colors), hex and images. `content` reads files, `highlight` colors
//! them, this module draws them and handles the viewer's keys.

mod content;
mod highlight;

pub use highlight::warm_up;

use crate::{
    Cancel, CursorDown, CursorEnd, CursorHome, CursorUp, PageDown, PageUp, ToggleHex, ToggleText, Workspace,
    ZoomIn, ZoomOut, ZoomReset,
    keymap::Keymap,
    theme::{MONO_FONT, Theme},
};
use content::Content;
use gpui::{
    Action, AnyElement, Context, FocusHandle, IntoElement, ListHorizontalSizingBehavior, ParentElement, Styled,
    StyledText, UniformListScrollHandle, Window, div, img, prelude::*, px, uniform_list,
};
use highlight::Highlights;
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Text,
    Hex,
    Image,
}

pub struct Viewer {
    pub path: PathBuf,
    pub mode: Mode,
    content: Option<Arc<Content>>,
    /// Filled by a second background pass, so text shows before colors.
    hl: Option<Vec<Highlights>>,
    error: Option<String>,
    zoom: f32,
    scroll: UniformListScrollHandle,
    pub focus: FocusHandle,
}

/// Formats gpui's image loader decodes (fs::Kind::Image also has icons for some it cannot).
fn is_image(p: &Path) -> bool {
    let e = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "tif" | "tiff")
}

impl Workspace {
    pub fn view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.panels[self.active].tab().current().filter(|e| !e.is_dir) else { return };
        let path = e.path.clone();
        let image = is_image(&path);
        let v = Viewer {
            path: path.clone(),
            mode: if image { Mode::Image } else { Mode::Text },
            content: None,
            hl: None,
            error: None,
            zoom: 1.,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
        };
        window.focus(&v.focus);
        self.viewer = Some(v);
        cx.notify();
        if image {
            return;
        }
        let dark = !self.light;
        cx.spawn(async move |this, cx| {
            let p = path.clone();
            let res = cx.background_executor().spawn(async move { content::load(&p).map(Arc::new) }).await;
            let content = res.as_ref().ok().cloned();
            let shown = this.update(cx, |ws, cx| {
                let Some(v) = ws.viewer.as_mut().filter(|v| v.path == path) else { return false };
                match res {
                    Ok(c) => {
                        if c.binary {
                            v.mode = Mode::Hex;
                        }
                        v.content = Some(c);
                    }
                    Err(e) => v.error = Some(e.to_string()),
                }
                cx.notify();
                true
            });
            let (Ok(true), Some(c)) = (shown, content) else { return };
            let p = path.clone();
            let hl = cx.background_executor().spawn(async move { highlight::highlight(&p, &c, dark) }).await;
            this.update(cx, |ws, cx| {
                if let Some(v) = ws.viewer.as_mut().filter(|v| v.path == path) {
                    v.hl = hl;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn with_viewer(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Viewer)) {
        if let Some(v) = self.viewer.as_mut() {
            f(v);
            cx.notify();
        }
    }

    fn viewer_mode(&mut self, m: Mode, cx: &mut Context<Self>) {
        self.with_viewer(cx, |v| {
            if v.mode != Mode::Image {
                v.mode = m;
            }
        });
    }

    /// `f` 0 resets to 100 %.
    fn viewer_zoom(&mut self, f: f32, cx: &mut Context<Self>) {
        self.with_viewer(cx, |v| v.zoom = if f == 0. { 1. } else { (v.zoom * f).clamp(0.25, 8.) });
    }

    /// ±1 = line, ±2 = page, MIN/MAX = ends.
    fn viewer_scroll(&mut self, d: isize, cx: &mut Context<Self>) {
        self.with_viewer(cx, |v| {
            let step = match d {
                -2 | 2 => d.signum() * v.page(),
                _ => d,
            };
            v.scroll_by(step);
        });
    }
}

impl Viewer {
    fn rows(&self) -> usize {
        match (&self.content, self.mode) {
            (Some(c), Mode::Text) => c.line_count(),
            (Some(c), Mode::Hex) => c.len().div_ceil(16),
            _ => 0,
        }
    }

    fn scroll_by(&self, rows: isize) {
        let h = self.scroll.0.borrow().base_handle.clone();
        let (off, max) = (h.offset(), h.max_offset().height / px(1.));
        let y = (off.y / px(1.) - rows as f32 * self.row_h()).clamp(-max, 0.);
        h.set_offset(gpui::point(off.x, px(y)));
    }

    fn page(&self) -> isize {
        let h = self.scroll.0.borrow().base_handle.bounds().size.height;
        ((h / px(self.row_h())) as isize - 1).max(1)
    }

    fn row_h(&self) -> f32 {
        (13. * self.zoom * 1.5).round()
    }

    fn render_rows(&self, range: Range<usize>, t: &Theme) -> Vec<AnyElement> {
        let Some(c) = &self.content else { return vec![] };
        let gutter = c.line_count().to_string().len();
        range
            .map(|i| {
                let row = div()
                    .flex()
                    .h(px(self.row_h()))
                    .items_center()
                    .whitespace_nowrap()
                    .font_family(MONO_FONT)
                    .text_size(px(13. * self.zoom));
                if self.mode == Mode::Hex {
                    return row.text_color(t.text_primary).child(c.hex_row(i)).into_any_element();
                }
                let text = c.line(i);
                let styled = match self.hl.as_ref().and_then(|h| h.get(i)) {
                    Some(h) => StyledText::new(text).with_highlights(h.clone()),
                    None => StyledText::new(text),
                };
                row.child(
                    div()
                        .w(px((gutter as f32 + 2.) * 8. * self.zoom))
                        .pr(px(12.))
                        .flex()
                        .justify_end()
                        .text_color(t.text_secondary)
                        .child((i + 1).to_string()),
                )
                .child(div().text_color(t.text_primary).child(styled))
                .into_any_element()
            })
            .collect()
    }

    pub fn render(&self, cx: &mut Context<Workspace>) -> AnyElement {
        let t = cx.global::<Theme>().clone();
        let name = self.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let info = match (&self.content, self.mode) {
            (_, Mode::Image) => String::new(),
            (Some(c), Mode::Text) => {
                format!("{} · {} lines · {}", c.encoding(), c.line_count(), crate::fs::human_size(c.len() as u64))
            }
            (Some(c), Mode::Hex) => crate::fs::human_size(c.len() as u64),
            (None, _) => "Loading…".into(),
        };
        let km = cx.global::<Keymap>();
        let key = |a: &dyn Action| km.key_for("Viewer", a).unwrap_or_default();
        let hint = format!(
            "{} close · {}/{} text/hex · {}/{} zoom",
            key(&Cancel),
            key(&ToggleText),
            key(&ToggleHex),
            key(&ZoomIn),
            key(&ZoomOut)
        );
        let tab = |label: &'static str, m: Mode| {
            div()
                .id(label)
                .px_2()
                .rounded(px(t.radius))
                .cursor_pointer()
                .when(self.mode == m, |d| d.bg(t.surface_high))
                .child(label)
                .on_click(cx.listener(move |ws, _, _, cx| ws.viewer_mode(m, cx)))
        };
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .h(px(34.))
            .bg(t.surface_mid)
            .border_b_1()
            .border_color(t.surface_line)
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(name))
            .child(div().text_color(t.text_secondary).child(info))
            .child(div().flex_1())
            .when(self.mode != Mode::Image, |d| d.child(tab("Text", Mode::Text)).child(tab("Hex", Mode::Hex)))
            .child(div().text_color(t.text_secondary).child(format!("{:.0}%", self.zoom * 100.)))
            .child(div().text_color(t.text_secondary).child(hint));

        let body: AnyElement = if let Some(e) = &self.error {
            div().p_4().text_color(t.danger).child(e.clone()).into_any_element()
        } else if self.mode == Mode::Image {
            div()
                .id("image")
                .flex_1()
                .overflow_scroll()
                .child(
                    div()
                        .w(gpui::relative(self.zoom))
                        .h(gpui::relative(self.zoom))
                        .child(img(self.path.clone()).size_full().object_fit(gpui::ObjectFit::Contain)),
                )
                .into_any_element()
        } else {
            let longest = self.content.as_ref().map(|c| c.longest);
            uniform_list(
                "viewer",
                self.rows(),
                cx.processor(|ws: &mut Workspace, range, _, cx| {
                    let t = cx.global::<Theme>().clone();
                    ws.viewer.as_ref().map(|v| v.render_rows(range, &t)).unwrap_or_default()
                }),
            )
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
            .with_width_from_item(if self.mode == Mode::Text { longest } else { Some(0) })
            .track_scroll(self.scroll.clone())
            .flex_1()
            .px_2()
            .into_any_element()
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("Overlay Viewer")
            .on_action(cx.listener(|ws, _: &Cancel, window, cx| {
                ws.viewer = None;
                ws.focus_active(window, cx);
            }))
            .on_action(cx.listener(|ws, _: &ToggleHex, _, cx| ws.viewer_mode(Mode::Hex, cx)))
            .on_action(cx.listener(|ws, _: &ToggleText, _, cx| ws.viewer_mode(Mode::Text, cx)))
            .on_action(cx.listener(|ws, _: &ZoomIn, _, cx| ws.viewer_zoom(1.25, cx)))
            .on_action(cx.listener(|ws, _: &ZoomOut, _, cx| ws.viewer_zoom(0.8, cx)))
            .on_action(cx.listener(|ws, _: &ZoomReset, _, cx| ws.viewer_zoom(0., cx)))
            .on_action(cx.listener(|ws, _: &CursorUp, _, cx| ws.viewer_scroll(-1, cx)))
            .on_action(cx.listener(|ws, _: &CursorDown, _, cx| ws.viewer_scroll(1, cx)))
            .on_action(cx.listener(|ws, _: &PageUp, _, cx| ws.viewer_scroll(-2, cx)))
            .on_action(cx.listener(|ws, _: &PageDown, _, cx| ws.viewer_scroll(2, cx)))
            .on_action(cx.listener(|ws, _: &CursorHome, _, cx| ws.viewer_scroll(isize::MIN, cx)))
            .on_action(cx.listener(|ws, _: &CursorEnd, _, cx| ws.viewer_scroll(isize::MAX, cx)))
            .bg(t.surface_low)
            .text_color(t.text_primary)
            .child(header)
            .child(body)
            .into_any_element()
    }
}
