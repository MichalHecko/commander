use crate::{
    Workspace,
    fs::{Entry, SortBy, fmt_time, human_size, sort},
    theme::{MONO_FONT, Theme, u},
};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, ScrollStrategy, Styled, Subscription, UniformListScrollHandle, Window, div,
    prelude::*, svg, uniform_list,
};
use gpui_component::{
    Sizable,
    input::{Input, InputState},
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

pub struct Tab {
    pub id: u64,
    pub path: PathBuf,
    pub entries: Vec<Entry>,
    pub view: Vec<usize>,
    pub sort: SortBy,
    pub asc: bool,
    pub cursor: usize,
    pub marked: HashSet<PathBuf>,
    pub back: Vec<PathBuf>,
    pub fwd: Vec<PathBuf>,
    pub filter: String,
    pub loading: bool,
    pub error: Option<String>,
    pub free: Option<u64>,
    /// Put the cursor on this name once the next listing arrives.
    pub focus_name: Option<String>,
    pub scroll: UniformListScrollHandle,
}

impl Tab {
    pub fn new(path: PathBuf, sort: SortBy, asc: bool) -> Self {
        static ID: AtomicU64 = AtomicU64::new(1);
        Tab {
            id: ID.fetch_add(1, Ordering::Relaxed),
            path,
            entries: Vec::new(),
            view: Vec::new(),
            sort,
            asc,
            cursor: 0,
            marked: HashSet::new(),
            back: Vec::new(),
            fwd: Vec::new(),
            filter: String::new(),
            loading: false,
            error: None,
            free: None,
            focus_name: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn has_parent(&self) -> bool {
        self.path.parent().is_some()
    }

    pub fn rows(&self) -> usize {
        self.view.len() + self.has_parent() as usize
    }

    /// `None` for the `..` row.
    pub fn entry(&self, row: usize) -> Option<&Entry> {
        let off = self.has_parent() as usize;
        row.checked_sub(off).and_then(|i| self.view.get(i)).map(|&i| &self.entries[i])
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entry(self.cursor)
    }

    fn row_of(&self, name: &str) -> Option<usize> {
        (0..self.rows()).find(|&r| self.entry(r).is_some_and(|e| e.name == name))
    }

    pub fn set_entries(&mut self, mut entries: Vec<Entry>, show_hidden: bool) {
        sort(&mut entries, self.sort, self.asc);
        let keep = self.focus_name.take().or_else(|| self.current().map(|e| e.name.clone()));
        self.entries = entries;
        let alive: HashSet<&Path> = self.entries.iter().map(|e| e.path.as_path()).collect();
        self.marked.retain(|p| alive.contains(p.as_path()));
        self.refresh_view(show_hidden, keep);
    }

    pub fn refresh_view(&mut self, show_hidden: bool, keep: Option<String>) {
        let keep = keep.or_else(|| self.current().map(|e| e.name.clone()));
        let f = self.filter.to_lowercase();
        self.view = (0..self.entries.len())
            .filter(|&i| {
                let e = &self.entries[i];
                (show_hidden || !e.hidden) && (f.is_empty() || e.name.to_lowercase().contains(&f))
            })
            .collect();
        if let Some(r) = keep.and_then(|n| self.row_of(&n)) {
            self.cursor = r;
        }
        self.cursor = self.cursor.min(self.rows().saturating_sub(1));
        self.scroll.scroll_to_item(self.cursor, ScrollStrategy::Center);
    }

    pub fn resort(&mut self, by: SortBy, show_hidden: bool) {
        if self.sort == by {
            self.asc = !self.asc;
        } else {
            (self.sort, self.asc) = (by, true);
        }
        let entries = std::mem::take(&mut self.entries);
        self.set_entries(entries, show_hidden);
    }

    /// Marked items in display order, or the item under the cursor.
    pub fn targets(&self) -> Vec<PathBuf> {
        if self.marked.is_empty() {
            return self.current().map(|e| e.path.clone()).into_iter().collect();
        }
        (0..self.rows()).filter_map(|r| self.entry(r)).filter(|e| self.marked.contains(&e.path)).map(|e| e.path.clone()).collect()
    }

    pub fn set_cursor(&mut self, row: usize) {
        self.cursor = row.min(self.rows().saturating_sub(1));
        self.scroll.scroll_to_item(self.cursor, ScrollStrategy::Top);
    }

    pub fn toggle_mark(&mut self, row: usize) {
        if let Some(p) = self.entry(row).map(|e| e.path.clone()) {
            if !self.marked.remove(&p) {
                self.marked.insert(p);
            }
        }
    }
}

pub struct Panel {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub focus: FocusHandle,
    pub path_input: Option<(Entity<InputState>, Subscription)>,
    pub filter_input: Option<(Entity<InputState>, Subscription)>,
    pub rename: Option<(PathBuf, Entity<InputState>, Subscription)>,
    pub find: String,
    pub find_at: Instant,
}

impl Panel {
    pub fn new(tabs: Vec<Tab>, active: usize, focus: FocusHandle) -> Self {
        Panel {
            active: active.min(tabs.len().saturating_sub(1)),
            tabs,
            focus,
            path_input: None,
            filter_input: None,
            rename: None,
            find: String::new(),
            find_at: Instant::now(),
        }
    }
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
}

pub fn row_h(t: &Theme) -> f32 {
    16. + 2. * t.row_padding
}

pub fn label(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

const W_SIZE: f32 = 84.;
const W_PERMS: f32 = 96.;
const W_TIME: f32 = 128.;

/// Type-to-find: printable keys jump to the first name starting with what was typed in the last second.
pub fn type_to_find(ws: &mut Workspace, pi: usize, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Workspace>) {
    let p = &mut ws.panels[pi];
    let m = ev.keystroke.modifiers;
    if !p.focus.is_focused(window) || m.control || m.alt || m.platform || m.function {
        return;
    }
    let Some(ch) = ev.keystroke.key_char.as_deref().filter(|c| !c.trim().is_empty()) else { return };
    if p.find_at.elapsed() > Duration::from_secs(1) {
        p.find.clear();
    }
    p.find.push_str(&ch.to_lowercase());
    p.find_at = Instant::now();
    let f = p.find.clone();
    let tab = &mut ws.panels[pi].tabs[ws.panels[pi].active];
    if let Some(r) = (0..tab.rows()).find(|&r| tab.entry(r).is_some_and(|e| e.name.to_lowercase().starts_with(&f))) {
        tab.set_cursor(r);
    }
    cx.stop_propagation();
    cx.notify();
}

pub fn render(ws: &Workspace, pi: usize, _window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let t = cx.global::<Theme>().clone();
    let panel = &ws.panels[pi];
    let tab = panel.tab();
    let is_active = ws.active == pi;

    // tab strip, only with more than one tab
    let tabs = (panel.tabs.len() > 1).then(|| {
        div().flex().h(u(28.)).bg(t.surface_mid).border_b_1().border_color(t.surface_line).children(
            panel.tabs.iter().enumerate().map(|(i, tb)| {
                div()
                    .id(("tab", i))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .max_w(u(180.))
                    .cursor_pointer()
                    .border_r_1()
                    .border_color(t.surface_line)
                    .when(i == panel.active, |d| d.bg(t.surface_low).text_color(t.text_primary))
                    .when(i != panel.active, |d| d.text_color(t.text_secondary))
                    .child(div().truncate().child(label(&tb.path)))
                    .on_click(cx.listener(move |ws, _, window, cx| ws.select_tab(pi, i, window, cx)))
            }),
        )
    });

    // breadcrumb or path editor
    let crumbs: AnyElement = if let Some((input, _)) = &panel.path_input {
        div().flex_1().child(Input::new(input)).into_any_element()
    } else {
        let mut parts: Vec<&Path> = tab.path.ancestors().collect();
        parts.reverse();
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .overflow_hidden()
            .children(parts.into_iter().enumerate().map(|(i, p)| {
                let path = p.to_path_buf();
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .when(i > 0, |d| {
                        d.child(svg().path("icons/chevron-right.svg").size(u(12.)).text_color(t.text_secondary))
                    })
                    .child(
                        div()
                            .id(("crumb", i))
                            .px_1()
                            .rounded(u(t.radius))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_high))
                            .child(if i == 0 { p.display().to_string() } else { label(p) })
                            .on_click(cx.listener(move |ws, _, window, cx| {
                                ws.navigate(pi, path.clone(), None, cx);
                                ws.activate(pi, window, cx);
                            })),
                    )
            }))
            .into_any_element()
    };
    let crumb_bar = div()
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .h(u(32.))
        .border_b_1()
        .border_color(t.surface_line)
        .child(crumbs)
        .child(
            div()
                .id("edit-path")
                .p_1()
                .cursor_pointer()
                .rounded(u(t.radius))
                .hover(|s| s.bg(t.surface_high))
                .child(svg().path("icons/pencil.svg").size(u(14.)).text_color(t.text_secondary))
                .on_click(cx.listener(move |ws, _, window, cx| {
                    ws.active = pi;
                    ws.edit_path(window, cx);
                })),
        );

    // column header
    let arrow = |by: SortBy| if tab.sort == by { if tab.asc { " ▲" } else { " ▼" } } else { "" };
    let col = |id: &'static str, text: String, by: SortBy| {
        div()
            .id(id)
            .cursor_pointer()
            .hover(|s| s.text_color(t.text_primary))
            .child(text)
            .on_click(cx.listener(move |ws, _, _, cx| {
                let hidden = ws.show_hidden;
                ws.panels[pi].tab_mut().resort(by, hidden);
                cx.notify();
            }))
    };
    let header = div()
        .flex()
        .items_center()
        .h(u(24.))
        .pl(u(t.stripe + 28.))
        .pr_2()
        .text_size(u(12.))
        .text_color(t.text_secondary)
        .border_b_1()
        .border_color(t.surface_line)
        .child(col("h-name", format!("Name{}", arrow(SortBy::Name)), SortBy::Name).flex_1())
        .child(col("h-size", format!("Size{}", arrow(SortBy::Size)), SortBy::Size).w(u(W_SIZE)).flex().justify_end())
        .child(col("h-perms", format!("{}{}", PERMS_LABEL, arrow(SortBy::Perms)), SortBy::Perms).w(u(W_PERMS)).pl_4())
        .child(col("h-time", format!("Modified{}", arrow(SortBy::Modified)), SortBy::Modified).w(u(W_TIME)));

    let list = uniform_list(
        ("list", pi),
        tab.rows(),
        cx.processor(move |ws: &mut Workspace, range, window, cx| rows(ws, pi, range, window, cx)),
    )
    .track_scroll(tab.scroll.clone())
    .flex_1();

    let renaming = panel.rename.is_some();
    let body = div()
        .id(("body", pi))
        .flex_1()
        .flex()
        .flex_col()
        .min_h_0()
        .track_focus(&panel.focus)
        .key_context(if renaming { "Renaming" } else { "FileList" })
        .on_key_down(cx.listener(move |ws, ev: &KeyDownEvent, window, cx| type_to_find(ws, pi, ev, window, cx)))
        .on_mouse_down(MouseButton::Left, cx.listener(move |ws, _, window, cx| ws.activate(pi, window, cx)))
        .on_action(cx.listener(move |ws, _: &crate::CursorUp, _, cx| ws.move_cursor(pi, -1, false, cx)))
        .on_action(cx.listener(move |ws, _: &crate::CursorDown, _, cx| ws.move_cursor(pi, 1, false, cx)))
        .on_action(cx.listener(move |ws, _: &crate::SelectUp, _, cx| ws.move_cursor(pi, -1, true, cx)))
        .on_action(cx.listener(move |ws, _: &crate::SelectDown, _, cx| ws.move_cursor(pi, 1, true, cx)))
        .on_action(cx.listener(move |ws, _: &crate::PageUp, _, cx| ws.page(pi, -1, cx)))
        .on_action(cx.listener(move |ws, _: &crate::PageDown, _, cx| ws.page(pi, 1, cx)))
        .on_action(cx.listener(move |ws, _: &crate::CursorHome, _, cx| ws.move_cursor(pi, isize::MIN / 2, false, cx)))
        .on_action(cx.listener(move |ws, _: &crate::CursorEnd, _, cx| ws.move_cursor(pi, isize::MAX / 2, false, cx)))
        .on_action(cx.listener(move |ws, _: &crate::ToggleMark, _, cx| {
            let tab = ws.panels[pi].tab_mut();
            tab.toggle_mark(tab.cursor);
            ws.move_cursor(pi, 1, false, cx);
        }))
        .on_action(cx.listener(move |ws, _: &crate::MarkAll, _, cx| {
            let tab = ws.panels[pi].tab_mut();
            let all: Vec<PathBuf> = tab.view.iter().map(|&i| tab.entries[i].path.clone()).collect();
            if all.iter().all(|p| tab.marked.contains(p)) {
                tab.marked.clear();
            } else {
                tab.marked.extend(all);
            }
            cx.notify();
        }))
        .on_action(cx.listener(move |ws, _: &crate::Open, window, cx| ws.open(pi, window, cx)))
        .on_action(cx.listener(move |ws, _: &crate::GoUp, _, cx| ws.go_up(pi, cx)))
        .child(header)
        .child(list)
        .when_some(tab.error.clone(), |d, e| d.child(div().p_4().text_color(t.danger).child(e)));

    // status bar
    let marked: Vec<&Entry> = tab.entries.iter().filter(|e| tab.marked.contains(&e.path)).collect();
    let mut status = if tab.loading && tab.entries.is_empty() {
        "Loading…".to_string()
    } else {
        format!("{} of {} items", tab.view.len(), tab.entries.len())
    };
    if !marked.is_empty() {
        status += &format!(" · {} selected ({})", marked.len(), human_size(marked.iter().map(|e| e.size).sum()));
    }
    let icon_btn = |id: &'static str, icon: &'static str, on: bool| {
        div()
            .id(id)
            .p_1()
            .rounded(u(t.radius))
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_high))
            .child(svg().path(icon).size(u(14.)).text_color(if on { t.text_accent } else { t.text_secondary }))
    };
    let status_bar = div()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .h(u(28.))
        .text_size(u(12.))
        .text_color(t.text_secondary)
        .border_t_1()
        .border_color(t.surface_line)
        .child(div().flex_1().min_w_0().truncate().child(status))
        .when_some(panel.filter_input.as_ref(), |d, (input, _)| d.child(div().w(u(180.)).child(Input::new(input))))
        .when_some(tab.free, |d, f| d.child(format!("{} free", human_size(f))))
        .child(icon_btn("st-filter", "icons/search.svg", !tab.filter.is_empty()).on_click(cx.listener(
            move |ws, _, window, cx| {
                ws.active = pi;
                ws.quick_filter(window, cx);
            },
        )))
        .child(
            icon_btn("st-hidden", if ws.show_hidden { "icons/eye.svg" } else { "icons/eye-off.svg" }, ws.show_hidden)
                .on_click(cx.listener(|ws, _, _, cx| ws.toggle_hidden(cx))),
        )
        .child(icon_btn("st-term", "icons/terminal.svg", false).on_click(cx.listener(move |ws, _, window, cx| {
            let p = ws.panels[pi].tab().path.clone();
            ws.terminal(&p, window, cx);
        })));

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .bg(t.surface_low)
        .border_t_2()
        .border_color(if is_active { t.text_accent } else { t.surface_line })
        .children(tabs)
        .child(crumb_bar)
        .child(body)
        .child(status_bar)
        .into_any_element()
}

#[cfg(windows)]
const PERMS_LABEL: &str = "Attrs";
#[cfg(not(windows))]
const PERMS_LABEL: &str = "Perms";

fn rows(ws: &mut Workspace, pi: usize, range: std::ops::Range<usize>, _: &mut Window, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    let t = cx.global::<Theme>().clone();
    let panel = &ws.panels[pi];
    let tab = panel.tab();
    let active = ws.active == pi;
    let find_live = panel.find_at.elapsed() < Duration::from_secs(1);
    range
        .map(|r| {
            let is_cursor = r == tab.cursor;
            let e = tab.entry(r);
            let marked = e.is_some_and(|e| tab.marked.contains(&e.path));
            let (icon, color) = match e {
                None => ("icons/arrow-up.svg", t.text_secondary),
                Some(e) if e.is_link && !e.is_dir => ("icons/file-symlink.svg", t.other),
                Some(e) => t.icon(e.kind),
            };
            let name_cell: AnyElement = match (&panel.rename, e) {
                (Some((p, input, _)), Some(e)) if *p == e.path => {
                    div().flex_1().child(Input::new(input).small()).into_any_element()
                }
                _ => {
                    let name = e.map_or("..".to_string(), |e| e.name.clone());
                    let n = if is_cursor && find_live && !panel.find.is_empty() {
                        name.char_indices().nth(panel.find.chars().count()).map_or(name.len(), |(i, _)| i)
                    } else {
                        0
                    };
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_color(if marked { t.marked } else { t.text_primary })
                        .when(n > 0, |d| d.child(div().text_color(t.text_accent).underline().child(name[..n].to_string())))
                        .child(div().truncate().child(name[n..].to_string()))
                        .into_any_element()
                }
            };
            let mono = |w: f32, s: String| {
                div().w(u(w)).flex_shrink_0().font_family(MONO_FONT).text_size(u(12.)).text_color(t.text_secondary).child(s)
            };
            div()
                .id(r)
                .w_full()
                .flex()
                .items_center()
                .h(u(row_h(&t)))
                .pr_2()
                .when(is_cursor, |d| d.bg(if active { t.cursor } else { t.cursor_inactive }))
                .when(e.is_some_and(|e| e.hidden), |d| d.opacity(t.hidden_opacity))
                .child(div().w(u(t.stripe)).h_full().when(marked, |d| d.bg(t.marked)))
                .child(div().w(u(28.)).flex().justify_center().child(svg().path(icon).size(u(16.)).text_color(color)))
                .child(name_cell)
                .child(
                    mono(W_SIZE, e.map_or(String::new(), |e| if e.is_dir { "<DIR>".into() } else { human_size(e.size) }))
                        .flex()
                        .justify_end(),
                )
                .child(mono(W_PERMS, e.map_or(String::new(), |e| e.perms.clone())).pl_4())
                .child(mono(W_TIME, e.and_then(|e| e.modified).map(fmt_time).unwrap_or_default()))
                .on_click(cx.listener(move |ws, ev: &ClickEvent, window, cx| ws.click_row(pi, r, ev, window, cx)))
                .into_any_element()
        })
        .collect()
}

