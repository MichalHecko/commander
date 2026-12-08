// No console window next to the app on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod actions;
mod config;
mod dialog;
mod external;
mod fs;
mod keymap;
mod panel;
mod places;
mod task_ui;
mod tasks;
mod theme;
mod viewer;

pub use actions::*;
use config::{Config, PanelCfg, TabCfg};
use dialog::{Dialog, DialogKind};
use fs::SortBy;
use gpui::{
    Action, AnyElement, App, Application, AssetSource, Bounds, ClickEvent, Context, FocusHandle,
    MouseButton, Render, SharedString, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, size, svg,
};
use keymap::Keymap;
use gpui_component::{
    Root, TitleBar, WindowExt,
    input::{InputEvent, InputState, Position, SelectAll, SelectToStartOfLine},
    notification::Notification,
};
use notify::{EventKind, RecursiveMode, Watcher};
use panel::{Panel, Tab, label};
use std::{
    borrow::Cow,
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};
use task_ui::TaskView;
use tasks::Op;
use theme::{Theme, UI_FONT, u};
use viewer::Viewer;

struct Assets;

macro_rules! icons {
    ($($n:literal),* $(,)?) => {
        &[$((concat!("icons/", $n, ".svg"), include_bytes!(concat!("../assets/icons/", $n, ".svg")))),*]
    };
}
static ICONS: &[(&str, &[u8])] = icons!(
    "arrow-left", "arrow-left-right", "arrow-right", "arrow-up", "chevron-right", "copy", "eye", "eye-off",
    "file", "file-archive", "file-code", "file-image", "file-play", "file-symlink", "file-text", "folder",
    "hard-drive", "house", "minus", "moon", "pencil", "rotate-cw", "search", "square", "star", "sun",
    "terminal", "x",
);

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        // gpui-component's window buttons, mapped onto Lucide
        let path = match path {
            "icons/window-close.svg" | "icons/close.svg" => "icons/x.svg",
            "icons/window-minimize.svg" => "icons/minus.svg",
            "icons/window-maximize.svg" => "icons/square.svg",
            "icons/window-restore.svg" => "icons/copy.svg",
            p => p,
        };
        Ok(ICONS.iter().find(|(n, _)| *n == path).map(|(_, b)| Cow::Borrowed(*b)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS.iter().filter(|(n, _)| n.starts_with(path)).map(|(n, _)| (*n).into()).collect())
    }
}

pub struct Workspace {
    pub panels: [Panel; 2],
    pub active: usize,
    pub show_hidden: bool,
    light: bool,
    bookmarks: Vec<places::Bookmark>,
    editor: Option<String>,
    terminal: Option<String>,
    win_size: Option<(f32, f32)>,
    zoom: f32,
    pub tasks: Vec<TaskView>,
    next_task: u64,
    pub task_detail: Option<(u64, bool)>,
    detail_focus: FocusHandle,
    pub viewer: Option<Viewer>,
    dialog: Option<Dialog>,
    places: Option<places::PlacesPopup>,
    help: Option<FocusHandle>,
    watcher: Option<notify::RecommendedWatcher>,
    watched: Vec<PathBuf>,
    _subs: Vec<gpui::Subscription>,
}

/// Dispatch a selection action to a just-focused input once it is on screen. Next-frame callbacks run
/// before that frame is drawn, so wait one frame more.
fn select_in_input(window: &mut Window, action: impl Action) {
    window.on_next_frame(move |window, _| {
        window.refresh();
        window.on_next_frame(move |window, cx| window.dispatch_action(action.boxed_clone(), cx));
    });
}

impl Workspace {
    fn new(cfg: Config, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let mk = |pc: Option<&PanelCfg>| {
            let mut tabs: Vec<Tab> = pc.map_or(&[][..], |p| &p.tabs).iter().map(|t| Tab::new(t.path.clone(), t.sort, t.asc)).collect();
            if tabs.is_empty() {
                tabs.push(Tab::new(home.clone(), SortBy::Name, true));
            }
            Panel::new(tabs, pc.map_or(0, |p| p.active), cx.focus_handle())
        };
        let panels = [mk(cfg.panels.first()), mk(cfg.panels.get(1))];

        // auto-refresh: notify -> channel -> debounce -> reload panels showing a touched folder
        let (tx, rx) = smol::channel::unbounded::<Vec<PathBuf>>();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                if !matches!(ev.kind, EventKind::Access(_)) {
                    let _ = tx.send_blocking(ev.paths);
                }
            }
        })
        .ok();
        cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let mut dirs = HashSet::new();
                let mut add = |ps: Vec<PathBuf>| {
                    for p in ps {
                        dirs.extend(p.parent().map(Path::to_path_buf));
                        dirs.insert(p);
                    }
                };
                add(first);
                cx.background_executor().timer(Duration::from_millis(300)).await;
                while let Ok(more) = rx.try_recv() {
                    add(more);
                }
                if this.update(cx, |ws, cx| ws.refresh_dirs(&dirs, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let subs = vec![
            cx.observe_window_bounds(window, |ws, window, _| {
                let s = window.bounds().size;
                ws.win_size = Some((s.width / px(1.), s.height / px(1.)));
            }),
            cx.on_app_quit(|ws, _| {
                ws.save_config();
                async {}
            }),
        ];
        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |ws, _| ws.save_config()).ok();
            true
        });

        let mut ws = Workspace {
            panels,
            active: cfg.active.min(1),
            show_hidden: cfg.show_hidden,
            light: cfg.light,
            bookmarks: cfg.bookmarks,
            editor: cfg.editor,
            terminal: cfg.terminal,
            win_size: cfg.window,
            zoom: cfg.zoom.unwrap_or(1.),
            tasks: Vec::new(),
            next_task: 1,
            task_detail: None,
            detail_focus: cx.focus_handle(),
            viewer: None,
            dialog: None,
            places: None,
            help: None,
            watcher,
            watched: Vec::new(),
            _subs: subs,
        };
        ws.load(0, cx);
        ws.load(1, cx);
        window.focus(&ws.panels[ws.active].focus);
        ws
    }

    fn save_config(&self) {
        Config {
            light: self.light,
            show_hidden: self.show_hidden,
            window: self.win_size,
            zoom: (self.zoom != 1.).then_some(self.zoom),
            panels: self
                .panels
                .iter()
                .map(|p| PanelCfg {
                    tabs: p.tabs.iter().map(|t| TabCfg { path: t.path.clone(), sort: t.sort, asc: t.asc }).collect(),
                    active: p.active,
                })
                .collect(),
            active: self.active,
            bookmarks: self.bookmarks.clone(),
            editor: self.editor.clone(),
            terminal: self.terminal.clone(),
        }
        .save();
    }

    fn notify_err(&self, msg: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        window.push_notification(Notification::error(msg), cx);
    }

    // ---- listing ---------------------------------------------------------------------------

    /// Re-read the active tab of panel `pi` in the background.
    pub fn load(&mut self, pi: usize, cx: &mut Context<Self>) {
        let tab = self.panels[pi].tab_mut();
        tab.loading = true;
        let (id, path) = (tab.id, tab.path.clone());
        cx.spawn(async move |this, cx| {
            let p = path.clone();
            let (res, free) = cx.background_executor().spawn(async move { (fs::read_dir(&p), fs::free_space(&p)) }).await;
            this.update(cx, |ws, cx| {
                let hidden = ws.show_hidden;
                let Some(tab) = ws.panels.iter_mut().flat_map(|p| p.tabs.iter_mut()).find(|t| t.id == id) else { return };
                if tab.path != path {
                    return; // navigated away meanwhile
                }
                tab.loading = false;
                tab.free = free;
                match res {
                    Ok(entries) => {
                        tab.error = None;
                        tab.set_entries(entries, hidden);
                    }
                    Err(e) => {
                        tab.error = Some(e.to_string());
                        tab.set_entries(Vec::new(), hidden);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        self.sync_watches();
    }

    fn refresh_dirs(&mut self, dirs: &HashSet<PathBuf>, cx: &mut Context<Self>) {
        for pi in 0..2 {
            if dirs.contains(&self.panels[pi].tab().path) {
                self.load(pi, cx);
            }
        }
    }

    fn sync_watches(&mut self) {
        let mut want: Vec<PathBuf> = self.panels.iter().map(|p| p.tab().path.clone()).collect();
        want.dedup();
        let Some(w) = self.watcher.as_mut() else { return };
        for p in self.watched.iter().filter(|p| !want.contains(p)) {
            let _ = w.unwatch(p);
        }
        for p in want.iter().filter(|p| !self.watched.contains(p)) {
            let _ = w.watch(p, RecursiveMode::NonRecursive);
        }
        self.watched = want;
    }

    pub fn navigate(&mut self, pi: usize, path: PathBuf, focus: Option<String>, cx: &mut Context<Self>) {
        let p = &mut self.panels[pi];
        p.path_input = None;
        p.filter_input = None;
        p.rename = None;
        p.find.clear();
        let tab = p.tab_mut();
        if tab.path != path {
            tab.back.push(std::mem::replace(&mut tab.path, path));
            tab.fwd.clear();
            tab.marked.clear();
            tab.filter.clear();
            tab.entries.clear();
            tab.view.clear();
            tab.cursor = 0;
        }
        tab.focus_name = focus;
        self.load(pi, cx);
        cx.notify();
    }

    fn history(&mut self, back: bool, cx: &mut Context<Self>) {
        let pi = self.active;
        let tab = self.panels[pi].tab_mut();
        let Some(p) = (if back { tab.back.pop() } else { tab.fwd.pop() }) else { return };
        let cur = std::mem::replace(&mut tab.path, p);
        if back { tab.fwd.push(cur.clone()) } else { tab.back.push(cur.clone()) }
        tab.entries.clear();
        tab.view.clear();
        tab.marked.clear();
        tab.filter.clear();
        tab.cursor = 0;
        // returning to a parent: land on the folder we came from
        tab.focus_name = cur.strip_prefix(&tab.path).ok().and_then(|r| r.components().next()).map(|c| c.as_os_str().to_string_lossy().into_owned());
        self.load(pi, cx);
        cx.notify();
    }

    pub fn go_up(&mut self, pi: usize, cx: &mut Context<Self>) {
        let path = self.panels[pi].tab().path.clone();
        if let Some(parent) = path.parent() {
            self.navigate(pi, parent.to_path_buf(), Some(label(&path)), cx);
        }
    }

    pub fn activate(&mut self, pi: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = pi;
        if self.panels[pi].rename.is_none() {
            window.focus(&self.panels[pi].focus);
        }
        cx.notify();
    }

    /// Back to the active panel, or to the bookmarks popup when a dialog opened from it closes.
    pub fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.places {
            Some(pl) => window.focus(&pl.focus),
            None => window.focus(&self.panels[self.active].focus),
        }
        cx.notify();
    }

    pub fn open(&mut self, pi: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.panels[pi].tab().current().cloned() {
            None => self.go_up(pi, cx),
            Some(e) if e.is_dir => self.navigate(pi, e.path, None, cx),
            Some(e) => {
                if let Err(err) = open::that_detached(&e.path) {
                    self.notify_err(format!("Cannot open {}: {err}", e.name), window, cx);
                }
            }
        }
    }

    pub fn move_cursor(&mut self, pi: usize, delta: isize, mark: bool, cx: &mut Context<Self>) {
        let p = &mut self.panels[pi];
        p.find.clear();
        let tab = p.tab_mut();
        if mark {
            tab.toggle_mark(tab.cursor);
        }
        let max = tab.rows().saturating_sub(1) as isize;
        tab.set_cursor((tab.cursor as isize).saturating_add(delta).clamp(0, max) as usize);
        cx.notify();
    }

    pub fn page(&mut self, pi: usize, dir: isize, cx: &mut Context<Self>) {
        let rh = panel::row_h(cx.global::<Theme>()) * self.zoom;
        let h = self.panels[pi].tab().scroll.0.borrow().base_handle.bounds().size.height;
        let n = ((h / px(rh)) as isize - 1).max(1);
        self.move_cursor(pi, dir * n, false, cx);
    }

    pub fn click_row(&mut self, pi: usize, r: usize, ev: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(pi, window, cx);
        let m = ev.modifiers();
        let tab = self.panels[pi].tab_mut();
        if m.secondary() {
            tab.toggle_mark(r);
        } else if m.shift {
            for i in tab.cursor.min(r)..=tab.cursor.max(r) {
                if let Some(p) = tab.entry(i).map(|e| e.path.clone()) {
                    tab.marked.insert(p);
                }
            }
        }
        tab.cursor = r;
        if ev.click_count() >= 2 && !m.secondary() && !m.shift {
            self.open(pi, window, cx);
        }
        cx.notify();
    }

    pub fn select_tab(&mut self, pi: usize, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let p = &mut self.panels[pi];
        p.active = i.min(p.tabs.len() - 1);
        p.rename = None;
        p.filter_input = None;
        p.path_input = None;
        self.load(pi, cx); // tabs in the background are not watched: refresh on show
        self.activate(pi, window, cx);
    }

    /// `step` None resets to 100 %.
    fn zoom(&mut self, step: Option<f32>, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom = step.map_or(1., |d| ((self.zoom + d) * 10.).round().clamp(6., 20.) / 10.);
        theme::set_zoom(self.zoom, window, cx);
    }

    /// Same column again reverses the order, like clicking the header.
    fn sort_active(&mut self, by: SortBy, cx: &mut Context<Self>) {
        let hidden = self.show_hidden;
        self.panels[self.active].tab_mut().resort(by, hidden);
        cx.notify();
    }

    /// Opens `path` (default: the current folder) in a new tab right after the active one.
    fn new_tab(&mut self, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let p = &mut self.panels[self.active];
        let cur = p.tab();
        let tab = Tab::new(path.unwrap_or_else(|| cur.path.clone()), cur.sort, cur.asc);
        p.tabs.insert(p.active + 1, tab);
        let i = p.active + 1;
        self.select_tab(self.active, i, window, cx);
    }

    pub fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        self.show_hidden = !self.show_hidden;
        for p in &mut self.panels {
            for t in &mut p.tabs {
                t.refresh_view(self.show_hidden, None);
            }
        }
        cx.notify();
    }

    // ---- inline inputs ---------------------------------------------------------------------

    pub fn edit_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pi = self.active;
        let cur = self.panels[pi].tab().path.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(cur.display().to_string()));
        input.update(cx, |s, cx| s.focus(window, cx));
        select_in_input(window, SelectAll);
        let sub = cx.subscribe_in(&input, window, move |ws, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => {
                let target = fs::resolve(&cur, input.read(cx).value().trim());
                ws.go_to(pi, target, window, cx);
            }
            InputEvent::Blur => {
                ws.panels[pi].path_input = None;
                cx.notify();
            }
            _ => {}
        });
        self.panels[pi].path_input = Some((input, sub));
        cx.notify();
    }

    /// Folder: open it. File: open its folder with the cursor on it.
    fn go_to(&mut self, pi: usize, target: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let t = target.clone();
            let is_dir = cx.background_executor().spawn(async move { fs::is_dir(&t) }).await;
            this.update_in(cx, |ws, window, cx| {
                match is_dir {
                    Ok(true) => ws.navigate(pi, target, None, cx),
                    Ok(false) => match target.parent() {
                        Some(parent) => ws.navigate(pi, parent.to_path_buf(), Some(label(&target)), cx),
                        None => return,
                    },
                    Err(e) => return ws.notify_err(format!("{}: {e}", target.display()), window, cx),
                }
                ws.focus_active(window, cx);
            })
            .ok();
        })
        .detach();
    }

    pub fn quick_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pi = self.active;
        if let Some((input, _)) = &self.panels[pi].filter_input {
            input.update(cx, |s, cx| s.focus(window, cx));
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter"));
        input.update(cx, |s, cx| s.focus(window, cx));
        let sub = cx.subscribe_in(&input, window, move |ws, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let f = input.read(cx).value().to_string();
                let hidden = ws.show_hidden;
                let tab = ws.panels[pi].tab_mut();
                tab.filter = f;
                tab.refresh_view(hidden, None);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => ws.activate(pi, window, cx),
            _ => {}
        });
        self.panels[pi].filter_input = Some((input, sub));
        cx.notify();
    }

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pi = self.active;
        let Some(e) = self.panels[pi].tab().current().cloned() else { return };
        let stem = match e.name.rfind('.') {
            Some(i) if i > 0 && !e.is_dir => e.name[..i].chars().count(),
            _ => e.name.chars().count(),
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(e.name.clone()));
        input.update(cx, |s, cx| s.set_cursor_position(Position::new(0, stem as u32), window, cx));
        select_in_input(window, SelectToStartOfLine); // name without extension
        let from = e.path.clone();
        let sub = cx.subscribe_in(&input, window, move |ws, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => {
                let name = input.read(cx).value().trim().to_string();
                ws.panels[pi].rename = None;
                ws.focus_active(window, cx);
                if name.is_empty() || name == label(&from) {
                    return;
                }
                if !fs::valid_name(&name) {
                    return ws.notify_err(format!("Not a valid name: {name}"), window, cx);
                }
                let from = from.clone();
                let to = from.with_file_name(&name);
                cx.spawn_in(window, async move |this, cx| {
                    let (f, t) = (from.clone(), to.clone());
                    let r = cx.background_executor().spawn(async move { fs::rename_new(&f, &t) }).await;
                    this.update_in(cx, |ws, window, cx| match r {
                        Ok(()) => {
                            ws.panels[pi].tab_mut().focus_name = Some(name);
                            ws.load(pi, cx);
                        }
                        Err(e) => ws.notify_err(format!("Rename failed: {e}"), window, cx),
                    })
                    .ok();
                })
                .detach();
            }
            InputEvent::Blur => {
                ws.panels[pi].rename = None;
                cx.notify();
            }
            _ => {}
        });
        self.panels[pi].rename = Some((e.path, input, sub));
        cx.notify();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hidden = self.show_hidden;
        let p = &mut self.panels[self.active];
        if p.rename.take().is_some() || p.path_input.take().is_some() {
        } else if p.filter_input.take().is_some() || !p.tab().filter.is_empty() {
            p.tab_mut().filter.clear();
            p.tab_mut().refresh_view(hidden, None);
        } else if !p.find.is_empty() {
            p.find.clear();
        } else {
            p.tab_mut().marked.clear();
        }
        self.focus_active(window, cx);
    }

    // ---- external apps ---------------------------------------------------------------------

    pub fn terminal(&self, dir: &Path, window: &mut Window, cx: &mut App) {
        if !external::terminal(self.terminal.as_deref(), dir) {
            self.notify_err("No terminal found. Set \"terminal\" in config.json, e.g. \"ghostty --working-directory={dir}\".", window, cx);
        }
    }

    fn edit(&self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.panels[self.active].tab();
        let Some(e) = tab.current().filter(|e| !e.is_dir) else { return };
        if !external::editor(self.editor.as_deref(), &e.path, &tab.path) {
            self.notify_err(format!("Cannot start editor for {}", e.name), window, cx);
        }
    }

    fn set_theme(&mut self, light: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.light = light;
        Theme::load(!light).apply(window, cx);
        self.save_config();
    }

    // ---- render ----------------------------------------------------------------------------

    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Theme>().clone();
        let tab = self.panels[self.active].tab();
        let btn = |id: &'static str, icon: &'static str, enabled: bool, act: Box<dyn Action>| {
            div()
                .id(id)
                .p(px(5.))
                .rounded(px(t.radius))
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(t.surface_high)))
                .when(!enabled, |d| d.opacity(0.35))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(svg().path(icon).size(px(16.)).text_color(t.text_primary))
                .on_click(move |_, window, cx| window.dispatch_action(act.boxed_clone(), cx))
        };
        let light = self.light;
        div()
            .flex()
            .items_center()
            .flex_1()
            .gap_1()
            .pr_2()
            .child(btn("tb-back", "icons/arrow-left.svg", !tab.back.is_empty(), Box::new(Back)))
            .child(btn("tb-fwd", "icons/arrow-right.svg", !tab.fwd.is_empty(), Box::new(Forward)))
            .child(btn("tb-up", "icons/arrow-up.svg", tab.has_parent(), Box::new(GoUpActive)))
            .child(btn("tb-refresh", "icons/rotate-cw.svg", true, Box::new(Refresh)))
            .child(div().w(px(1.)).h(px(18.)).mx_1().bg(t.surface_line))
            .child(btn("tb-places", "icons/hard-drive.svg", true, Box::new(Places)))
            .child(btn("tb-bookmark", "icons/star.svg", true, Box::new(Bookmark)))
            .child(btn("tb-term", "icons/terminal.svg", true, Box::new(Terminal)))
            .child(div().flex_1())
            .child(btn("tb-swap", "icons/arrow-left-right.svg", true, Box::new(SwapPanels)))
            .child(btn(
                "tb-hidden",
                if self.show_hidden { "icons/eye.svg" } else { "icons/eye-off.svg" },
                true,
                Box::new(ToggleHidden),
            ))
            .child(
                div()
                    .id("tb-theme")
                    .p(px(5.))
                    .rounded(px(t.radius))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.surface_high))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(svg().path(if light { "icons/moon.svg" } else { "icons/sun.svg" }).size(px(16.)).text_color(t.text_primary))
                    .on_click(cx.listener(move |ws, _, window, cx| ws.set_theme(!light, window, cx))),
            )
    }

    fn action_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Theme>().clone();
        let tab = self.panels[self.active].tab();
        let cur = tab.current();
        let has_targets = !tab.marked.is_empty() || cur.is_some();
        let is_file = cur.is_some_and(|e| !e.is_dir);
        let items: [(&str, bool, Box<dyn Action>); 10] = [
            ("Help", true, Box::new(Help)),
            ("Rename", cur.is_some(), Box::new(Rename)),
            ("View", is_file, Box::new(View)),
            ("Edit", is_file, Box::new(Edit)),
            ("Copy", has_targets, Box::new(CopyFiles)),
            ("Move", has_targets, Box::new(MoveFiles)),
            ("New Folder", true, Box::new(MkDir)),
            ("Trash", has_targets, Box::new(Trash)),
            ("Terminal", true, Box::new(Terminal)),
            ("Quit", true, Box::new(Exit)),
        ];
        let km = cx.global::<Keymap>();
        let items: Vec<_> = items.into_iter().map(|(name, enabled, act)| (km.key_for("Workspace", &*act), name, enabled, act)).collect();
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .h(u(30.))
            .bg(t.surface_mid)
            .border_t_1()
            .border_color(t.surface_line)
            .children(items.into_iter().map(|(key, name, enabled, act)| {
                div()
                    .id(name)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .justify_center()
                    .items_center()
                    .gap_1()
                    .py_1()
                    .rounded(u(t.radius))
                    .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(t.surface_high)))
                    .when(!enabled, |d| d.opacity(0.4))
                    .when_some(key, |d, k| d.child(keymap::chip(k, &t)))
                    .child(div().text_size(u(12.)).truncate().child(name))
                    .when(enabled, |d| d.on_click(move |_, window, cx| window.dispatch_action(act.boxed_clone(), cx)))
            }))
    }

}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Theme>().clone();
        let main = div()
            .key_context("Workspace")
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|ws, _: &SwitchPanel, window, cx| ws.activate(1 - ws.active, window, cx)))
            .on_action(cx.listener(|ws, _: &SwapPanels, window, cx| {
                ws.panels.swap(0, 1);
                ws.activate(1 - ws.active, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &SyncPanels, _, cx| {
                let tab = ws.panels[ws.active].tab();
                let (path, name) = (tab.path.clone(), tab.current().map(|e| e.name.clone()));
                ws.navigate(1 - ws.active, path, name, cx);
            }))
            .on_action(cx.listener(|ws, _: &OpenLeft, _, cx| ws.open_in(0, cx)))
            .on_action(cx.listener(|ws, _: &OpenRight, _, cx| ws.open_in(1, cx)))
            .on_action(cx.listener(|ws, _: &Back, _, cx| ws.history(true, cx)))
            .on_action(cx.listener(|ws, _: &Forward, _, cx| ws.history(false, cx)))
            .on_action(cx.listener(|ws, _: &GoUpActive, _, cx| ws.go_up(ws.active, cx)))
            .on_action(cx.listener(|ws, _: &EditPath, window, cx| ws.edit_path(window, cx)))
            .on_action(cx.listener(|ws, _: &ToggleHidden, _, cx| ws.toggle_hidden(cx)))
            .on_action(cx.listener(|ws, _: &ZoomIn, window, cx| ws.zoom(Some(0.1), window, cx)))
            .on_action(cx.listener(|ws, _: &ZoomOut, window, cx| ws.zoom(Some(-0.1), window, cx)))
            .on_action(cx.listener(|ws, _: &ZoomReset, window, cx| ws.zoom(None, window, cx)))
            .on_action(cx.listener(|ws, _: &SortByName, _, cx| ws.sort_active(SortBy::Name, cx)))
            .on_action(cx.listener(|ws, _: &SortBySize, _, cx| ws.sort_active(SortBy::Size, cx)))
            .on_action(cx.listener(|ws, _: &SortByModified, _, cx| ws.sort_active(SortBy::Modified, cx)))
            .on_action(cx.listener(|ws, _: &SortByPerms, _, cx| ws.sort_active(SortBy::Perms, cx)))
            .on_action(cx.listener(|ws, _: &QuickFilter, window, cx| ws.quick_filter(window, cx)))
            .on_action(cx.listener(|ws, _: &NewTab, window, cx| ws.new_tab(None, window, cx)))
            .on_action(cx.listener(|ws, _: &OpenInNewTab, window, cx| {
                let dir = ws.panels[ws.active].tab().current().filter(|e| e.is_dir).map(|e| e.path.clone());
                ws.new_tab(dir, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &Exit, window, cx| {
                let running = ws.tasks.iter().filter(|t| t.finished.is_none()).count();
                let body = match running {
                    0 => String::new(),
                    n => format!("{n} running task(s) will be interrupted."),
                };
                ws.open_dialog("Quit Commander?".into(), body, None, DialogKind::Quit, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &CloseTab, window, cx| {
                let p = &mut ws.panels[ws.active];
                if p.tabs.len() > 1 {
                    p.tabs.remove(p.active);
                    let i = p.active.min(p.tabs.len() - 1);
                    ws.select_tab(ws.active, i, window, cx);
                }
            }))
            .on_action(cx.listener(|ws, _: &NextTab, window, cx| {
                let p = &ws.panels[ws.active];
                let i = (p.active + 1) % p.tabs.len();
                ws.select_tab(ws.active, i, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &PrevTab, window, cx| {
                let p = &ws.panels[ws.active];
                let i = (p.active + p.tabs.len() - 1) % p.tabs.len();
                ws.select_tab(ws.active, i, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &Rename, window, cx| ws.rename(window, cx)))
            .on_action(cx.listener(|ws, _: &View, window, cx| ws.view(window, cx)))
            .on_action(cx.listener(|ws, _: &Edit, window, cx| ws.edit(window, cx)))
            .on_action(cx.listener(|ws, _: &NewFile, window, cx| {
                ws.open_dialog("New file".into(), String::new(), Some(String::new()), DialogKind::NewFile, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &MkDir, window, cx| {
                ws.open_dialog("New folder".into(), String::new(), Some(String::new()), DialogKind::MkDir, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &CopyFiles, window, cx| ws.transfer(Op::Copy, window, cx)))
            .on_action(cx.listener(|ws, _: &MoveFiles, window, cx| ws.transfer(Op::Move, window, cx)))
            .on_action(cx.listener(|ws, _: &Trash, _, cx| {
                let srcs = ws.panels[ws.active].tab().targets();
                if !srcs.is_empty() {
                    ws.start_task(Op::Trash, srcs, None, cx);
                }
            }))
            .on_action(cx.listener(|ws, _: &Delete, window, cx| {
                let srcs = ws.panels[ws.active].tab().targets();
                if !srcs.is_empty() {
                    let title = format!("Delete {} permanently?", dialog::count(&srcs));
                    ws.open_dialog(title, "This cannot be undone.".into(), None, DialogKind::Delete(srcs), window, cx);
                }
            }))
            .on_action(cx.listener(|ws, _: &Terminal, window, cx| {
                let p = ws.panels[ws.active].tab().path.clone();
                ws.terminal(&p, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &Places, window, cx| ws.open_places(None, window, cx)))
            .on_action(cx.listener(|ws, _: &Bookmarks, window, cx| ws.open_places(Some(Vec::new()), window, cx)))
            .on_action(cx.listener(|ws, _: &Bookmark, window, cx| ws.toggle_bookmark(window, cx)))
            .on_action(cx.listener(|ws, _: &Refresh, _, cx| ws.load(ws.active, cx)))
            .on_action(cx.listener(|ws, _: &Cancel, window, cx| ws.cancel(window, cx)))
            .on_action(cx.listener(|ws, _: &Help, window, cx| {
                let f = cx.focus_handle();
                window.focus(&f);
                ws.help = Some(f);
                cx.notify();
            }))
            .child(TitleBar::new().child(self.toolbar(cx)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(panel::render(self, 0, window, cx))
                    .child(div().w(px(1.)).bg(t.surface_line))
                    .child(panel::render(self, 1, window, cx)),
            )
            .children(task_ui::strip(self, cx))
            .child(self.action_bar(cx));

        // overlays live outside "Workspace" so its F-keys don't fire underneath them
        let overlay = |content: AnyElement| {
            div().absolute().top(px(34.)).left_0().right_0().bottom_0().flex().items_center().justify_center().bg(gpui::black().opacity(0.35)).occlude().child(content)
        };
        let viewer = self.viewer.as_ref().map(|v| div().absolute().top(px(34.)).left_0().right_0().bottom_0().occlude().child(v.render(cx)));
        let dialog = self.dialog.as_ref().map(|d| overlay(self.render_dialog(d, cx)));
        let places = self.places.as_ref().map(|p| overlay(self.render_places(p, cx)));
        let help = self.help.as_ref().map(|f| {
            overlay(
                div()
                    .track_focus(f)
                    .key_context("Overlay Help")
                    .on_action(cx.listener(|ws, _: &Cancel, window, cx| {
                        ws.help = None;
                        ws.focus_active(window, cx);
                    }))
                    .child(keymap::help(cx))
                    .into_any_element(),
            )
        });
        let detail = self.task_detail.and_then(|(id, all)| task_ui::detail(self, id, all, cx)).map(|d| {
            overlay(
                div()
                    .track_focus(&self.detail_focus)
                    .key_context("Overlay")
                    .on_action(cx.listener(|ws, _: &Cancel, window, cx| ws.close_detail(window, cx)))
                    .child(d)
                    .into_any_element(),
            )
        });

        div()
            .size_full()
            .relative()
            .bg(t.surface_low)
            .text_color(t.text_primary)
            .font_family(UI_FONT)
            .text_size(u(13.))
            .child(main)
            .children(viewer)
            .children(detail)
            .children(places)
            .children(dialog)
            .children(help)
            .children(Root::render_notification_layer(window, cx))
    }
}

impl Workspace {
    /// Ctrl+←/→: show the folder under the cursor (or the current folder) in the left/right panel.
    fn open_in(&mut self, target: usize, cx: &mut Context<Self>) {
        let tab = self.panels[self.active].tab();
        let path = match tab.current() {
            Some(e) if e.is_dir => e.path.clone(),
            None => tab.path.parent().map_or(tab.path.clone(), Path::to_path_buf),
            _ => tab.path.clone(),
        };
        self.navigate(target, path, None, cx);
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("commander {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    Application::new().with_assets(Assets).run(|cx: &mut App| {
        gpui_component::init(cx);
        cx.text_system()
            .add_fonts(vec![
                Cow::Borrowed(include_bytes!("../assets/fonts/OpenSans-Regular.ttf")),
                Cow::Borrowed(include_bytes!("../assets/fonts/OpenSans-SemiBold.ttf")),
                Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")),
            ])
            .ok();
        let keymap_errors = keymap::load(cx);
        viewer::warm_up();
        let (cfg, cfg_error) = Config::load();
        let (w, h) = cfg.window.unwrap_or((1280., 800.));
        let bounds = Bounds::centered(None, size(px(w), px(h)), cx);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions { title: Some("Commander".into()), ..TitleBar::title_bar_options() }),
                window_min_size: Some(size(px(720.), px(420.))),
                app_id: Some("commander".into()),
                #[cfg(target_os = "linux")]
                window_decorations: Some(gpui::WindowDecorations::Client),
                ..Default::default()
            },
            |window, cx| {
                theme::set_zoom(cfg.zoom.unwrap_or(1.), window, cx);
                Theme::load(!cfg.light).apply(window, cx);
                let ws = cx.new(|cx| Workspace::new(cfg, window, cx));
                window.defer(cx, move |window, cx| {
                    for e in cfg_error.into_iter().chain(keymap_errors) {
                        window.push_notification(Notification::error(e), cx);
                    }
                });
                cx.new(|cx| Root::new(ws, window, cx))
            },
        )
        .expect("open window");
        cx.activate(true);
    })
}
