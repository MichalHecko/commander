//! Places (Alt+F1: Home, Bookmarks, disks) and the bookmark tree (Ctrl+\), kept in config.json.
//! Bookmarks nest in submenus, like Total Commander's directory hotlist.

use crate::{
    AddBookmark, Bookmarks, Cancel, Confirm, CursorDown, CursorUp, CutBookmark, GoUp, MoveBookmarkDown,
    MoveBookmarkUp, NewSubmenu, PasteBookmark, RemoveBookmark, RenameBookmark, Workspace, dialog::DialogKind, fs,
    keymap::Keymap,
    panel::label,
    theme::{Theme, u},
};
use gpui::{Action, AnyElement, Context, FocusHandle, ScrollHandle, Window, div, prelude::*, svg};
use gpui_component::{WindowExt, notification::Notification};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(from = "BookmarkIn")]
pub struct Bookmark {
    pub name: String,
    /// None: a submenu holding `items`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Bookmark>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum BookmarkIn {
    /// config.json from before submenus: a bare path
    Path(PathBuf),
    Full {
        name: String,
        #[serde(default)]
        path: Option<PathBuf>,
        #[serde(default)]
        items: Vec<Bookmark>,
    },
}

impl From<BookmarkIn> for Bookmark {
    fn from(b: BookmarkIn) -> Self {
        match b {
            BookmarkIn::Path(p) => Bookmark::dir(p),
            BookmarkIn::Full { name, path, items } => Bookmark { name, path, items },
        }
    }
}

impl Bookmark {
    fn dir(path: PathBuf) -> Self {
        Bookmark { name: label(&path), path: Some(path), items: Vec::new() }
    }
}

// ---- tree ------------------------------------------------------------------------------------
// A level is the list of submenu indices from the root; a bookmark is its level plus its index.

fn list<'a>(mut items: &'a [Bookmark], level: &[usize]) -> Option<&'a [Bookmark]> {
    for &i in level {
        items = &items.get(i)?.items;
    }
    Some(items)
}

fn list_mut<'a>(mut items: &'a mut Vec<Bookmark>, level: &[usize]) -> Option<&'a mut Vec<Bookmark>> {
    for &i in level {
        items = &mut items.get_mut(i)?.items;
    }
    Some(items)
}

/// Removes the bookmark of folder `p`, wherever it is. False if there was none.
fn remove_dir(items: &mut Vec<Bookmark>, p: &Path) -> bool {
    if let Some(i) = items.iter().position(|b| b.path.as_deref() == Some(p)) {
        items.remove(i);
        return true;
    }
    items.iter_mut().any(|b| remove_dir(&mut b.items, p))
}

/// Moves bookmark `src` into `level` before index `at` and returns its new index. `level` is updated,
/// since taking `src` out shifts its later siblings. None for a submenu into itself or stale indices.
fn move_to(root: &mut Vec<Bookmark>, src: &[usize], level: &mut Vec<usize>, at: usize) -> Option<usize> {
    let (&si, parent) = src.split_last()?;
    if level.starts_with(src) || list(root, level).is_none() || list(root, parent)?.len() <= si {
        return None;
    }
    let mut at = at;
    if level.len() > parent.len() && level.starts_with(parent) && level[parent.len()] > si {
        level[parent.len()] -= 1;
    } else if level.as_slice() == parent && at > si {
        at -= 1;
    }
    let b = list_mut(root, parent)?.remove(si);
    let dest = list_mut(root, level)?;
    let at = at.min(dest.len());
    dest.insert(at, b);
    Some(at)
}

pub fn remove_at(list: &mut Vec<Bookmark>, cursor: &mut usize, i: usize) {
    if i < list.len() {
        list.remove(i);
        *cursor = (*cursor).min(list.len().saturating_sub(1));
    }
}

/// Inserts below the cursor and moves the cursor onto it.
fn insert_below(list: &mut Vec<Bookmark>, cursor: &mut usize, b: Bookmark) {
    let at = (*cursor + 1).min(list.len());
    list.insert(at, b);
    *cursor = at;
}

// ---- popup -----------------------------------------------------------------------------------

#[derive(Clone)]
pub struct Place {
    icon: &'static str,
    label: String,
    detail: String,
    /// None: a submenu (or "Bookmarks" in Places).
    path: Option<PathBuf>,
}

pub struct PlacesPopup {
    panel: usize,
    /// None: Home, Bookmarks and disks. Some: inside the bookmark tree.
    level: Option<Vec<usize>>,
    disks: Vec<Place>,
    cursor: usize,
    /// Bookmark taken with Ctrl+X; Ctrl+V moves it to the cursor. Dropped by any other change.
    cut: Option<Vec<usize>>,
    scroll: ScrollHandle,
    pub focus: FocusHandle,
}

impl Workspace {
    /// `level`: None opens Places, Some(vec![]) the bookmarks.
    pub fn open_places(&mut self, level: Option<Vec<usize>>, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.places = Some(PlacesPopup { panel: self.active, level, disks: Vec::new(), cursor: 0, cut: None, scroll: ScrollHandle::new(), focus });
        cx.spawn(async move |this, cx| {
            let disks = cx.background_executor().spawn(async { fs::disks() }).await;
            this.update(cx, |ws, cx| {
                if let Some(pl) = ws.places.as_mut() {
                    pl.disks = disks
                        .into_iter()
                        .map(|d| Place {
                            icon: "icons/hard-drive.svg",
                            label: d.mount.display().to_string(),
                            detail: format!("{} · {} free of {}", d.label, fs::human_size(d.free), fs::human_size(d.total)),
                            path: Some(d.mount),
                        })
                        .collect();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn place_items(&self, pl: &PlacesPopup) -> Vec<Place> {
        let Some(level) = &pl.level else {
            let home = Place { icon: "icons/house.svg", label: "Home".into(), detail: String::new(), path: Some(dirs::home_dir().unwrap_or_default()) };
            let marks = Place { icon: "icons/star.svg", label: "Bookmarks".into(), detail: format!("{} items", self.bookmarks.len()), path: None };
            return [home, marks].into_iter().chain(pl.disks.iter().cloned()).collect();
        };
        let items = list(&self.bookmarks, level).unwrap_or_default();
        items
            .iter()
            .map(|b| Place {
                icon: if b.path.is_some() { "icons/star.svg" } else { "icons/folder.svg" },
                label: b.name.clone(),
                detail: b.path.as_ref().map_or_else(|| format!("{} items", b.items.len()), |p| p.display().to_string()),
                path: b.path.clone(),
            })
            .collect()
    }

    fn places_cursor(&mut self, delta: isize, cx: &mut Context<Self>) {
        let n = self.places.as_ref().map_or(0, |pl| self.place_items(pl).len());
        let Some(pl) = self.places.as_mut() else { return };
        pl.cursor = (pl.cursor as isize + delta).clamp(0, n.saturating_sub(1) as isize) as usize;
        pl.scroll.scroll_to_item(pl.cursor);
        cx.notify();
    }

    /// A folder opens in the panel; a submenu opens in the popup.
    fn pick_place(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.places.as_ref().and_then(|pl| self.place_items(pl).into_iter().nth(i)) else { return };
        match item.path {
            Some(path) => {
                let Some(pl) = self.places.take() else { return };
                self.navigate(pl.panel, path, None, cx);
                self.activate(pl.panel, window, cx);
            }
            None => {
                let Some(pl) = self.places.as_mut() else { return };
                match pl.level.as_mut() {
                    Some(level) => level.push(i),
                    None => pl.level = Some(Vec::new()), // "Bookmarks"
                }
                pl.cursor = 0;
                pl.scroll.scroll_to_item(0);
                cx.notify();
            }
        }
    }

    fn places_up(&mut self, cx: &mut Context<Self>) {
        let Some(pl) = self.places.as_mut() else { return };
        let Some(level) = pl.level.as_mut() else { return };
        pl.cursor = match level.pop() {
            Some(i) => i,
            None => {
                pl.level = None;
                1 // onto "Bookmarks"
            }
        };
        pl.scroll.scroll_to_item(pl.cursor);
        cx.notify();
    }

    /// Changes the bookmark list the popup shows (with its cursor), then saves.
    pub fn edit_level(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Vec<Bookmark>, &mut usize)) {
        let Some(pl) = self.places.as_mut() else { return };
        let Some(items) = pl.level.as_ref().and_then(|l| list_mut(&mut self.bookmarks, l)) else { return };
        f(items, &mut pl.cursor);
        pl.cut = None; // its indices may have shifted
        pl.scroll.scroll_to_item(pl.cursor);
        self.save_config();
        cx.notify();
    }

    fn add_bookmark_here(&mut self, cx: &mut Context<Self>) {
        let Some(pl) = &self.places else { return };
        let path = self.panels[pl.panel].tab().path.clone();
        self.edit_level(cx, |items, cur| insert_below(items, cur, Bookmark::dir(path)));
    }

    /// From the F7 / F2 dialog: `i` None makes a submenu, Some renames that item.
    pub fn name_bookmark(&mut self, i: Option<usize>, name: String, cx: &mut Context<Self>) {
        self.edit_level(cx, |items, cur| match i.and_then(|i| items.get_mut(i)) {
            Some(b) => b.name = name,
            None => insert_below(items, cur, Bookmark { name, path: None, items: Vec::new() }),
        });
    }

    /// The bookmark under the cursor, if the popup shows bookmarks.
    fn current_bookmark(&self) -> Option<(usize, &Bookmark)> {
        let pl = self.places.as_ref()?;
        list(&self.bookmarks, pl.level.as_ref()?)?.get(pl.cursor).map(|b| (pl.cursor, b))
    }

    fn new_submenu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.places.as_ref().is_some_and(|pl| pl.level.is_some()) {
            self.open_dialog("New submenu".into(), String::new(), Some(String::new()), DialogKind::BookmarkName(None), window, cx);
        }
    }

    fn rename_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((i, b)) = self.current_bookmark() else { return };
        let name = b.name.clone();
        self.open_dialog("Rename".into(), String::new(), Some(name), DialogKind::BookmarkName(Some(i)), window, cx);
    }

    fn remove_bookmark(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pl) = self.places.as_mut() {
            pl.cursor = i;
        }
        let Some((_, b)) = self.current_bookmark() else { return };
        if !b.items.is_empty() {
            let (title, body) = (format!("Remove submenu \"{}\"?", b.name), format!("Its {} items go with it.", b.items.len()));
            return self.open_dialog(title, body, None, DialogKind::RemoveBookmark(i), window, cx);
        }
        self.edit_level(cx, |items, cur| remove_at(items, cur, i));
    }

    fn move_bookmark(&mut self, down: bool, cx: &mut Context<Self>) {
        self.edit_level(cx, |items, cur| {
            let to = if down { *cur + 1 } else { cur.wrapping_sub(1) };
            if *cur < items.len() && to < items.len() {
                items.swap(*cur, to);
                *cur = to;
            }
        });
    }

    fn cut_bookmark(&mut self, cx: &mut Context<Self>) {
        if self.current_bookmark().is_none() {
            return;
        }
        let Some(pl) = self.places.as_mut() else { return };
        pl.cut = pl.level.clone().map(|mut l| {
            l.push(pl.cursor);
            l
        });
        cx.notify();
    }

    fn paste_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pl) = self.places.as_mut() else { return };
        let (Some(src), Some(level)) = (pl.cut.take(), pl.level.as_mut()) else { return };
        match move_to(&mut self.bookmarks, &src, level, pl.cursor) {
            Some(at) => pl.cursor = at,
            None => window.push_notification(Notification::warning("A submenu cannot go into itself"), cx),
        }
        self.save_config();
        cx.notify();
    }

    /// Ctrl+D and the toolbar star: bookmark the folder at the top level, or forget it wherever it is.
    pub fn toggle_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.panels[self.active].tab().path.clone();
        let msg = if remove_dir(&mut self.bookmarks, &p) {
            "Bookmark removed".to_string()
        } else {
            self.bookmarks.push(Bookmark::dir(p));
            match cx.global::<Keymap>().key_for("Workspace", &Bookmarks) {
                Some(k) => format!("Bookmarked · {k} to organize"),
                None => "Bookmarked".into(),
            }
        };
        window.push_notification(Notification::info(msg), cx);
        self.save_config();
    }

    pub fn render_places(&self, pl: &PlacesPopup, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.global::<Theme>().clone();
        let km = cx.global::<Keymap>();
        let items = self.place_items(pl);
        let in_tree = pl.level.is_some();
        let title = match &pl.level {
            None => "Places".to_string(),
            Some(level) => {
                let mut s = "Bookmarks".to_string();
                let mut items = &self.bookmarks[..];
                for &i in level {
                    let Some(b) = items.get(i) else { break };
                    s = format!("{s} › {}", b.name);
                    items = &b.items;
                }
                s
            }
        };
        let hint = if in_tree {
            let acts: [(&dyn Action, &str); 8] = [
                (&AddBookmark, "add current folder"),
                (&NewSubmenu, "new submenu"),
                (&RenameBookmark, "rename"),
                (&RemoveBookmark, "remove"),
                (&MoveBookmarkUp, "move up"),
                (&MoveBookmarkDown, "move down"),
                (&CutBookmark, "cut"),
                (&PasteBookmark, "paste"),
            ];
            acts.iter().filter_map(|(a, what)| km.key_for("PlacesList", *a).map(|k| format!("{k} {what}"))).collect::<Vec<_>>().join(" · ")
        } else {
            km.key_for("Workspace", &Bookmarks).map(|k| format!("{k} opens bookmarks directly")).unwrap_or_default()
        };
        let empty = (in_tree && items.is_empty()).then(|| {
            let add = km.key_for("PlacesList", &AddBookmark).unwrap_or_default();
            div().px_2().py_3().text_color(t.text_secondary).child(format!("Empty. {add} adds the current folder."))
        });
        let cut_here = pl.cut.as_deref().and_then(|c| c.split_last()).filter(|(_, l)| Some(*l) == pl.level.as_deref()).map(|(&i, _)| i);

        let rows = items.into_iter().enumerate().map(|(i, p)| {
            let color = match p.icon {
                "icons/folder.svg" => t.folder,
                "icons/star.svg" => t.warning,
                _ => t.disk,
            };
            div()
                .id(("place", i))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded(u(t.radius))
                .cursor_pointer()
                .when(i == pl.cursor, |d| d.bg(t.cursor))
                .when(cut_here == Some(i), |d| d.opacity(0.45))
                .hover(|s| s.bg(t.surface_high))
                .child(svg().path(p.icon).size(u(16.)).text_color(color))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(p.label))
                        .when(!p.detail.is_empty(), |d| d.child(div().truncate().text_size(u(11.)).text_color(t.text_secondary).child(p.detail))),
                )
                .when(p.path.is_none(), |d| d.child(svg().path("icons/chevron-right.svg").size(u(14.)).text_color(t.text_secondary)))
                .when(in_tree, |d| {
                    d.child(
                        div()
                            .id(("unpin", i))
                            .p_1()
                            .rounded(u(t.radius))
                            .hover(|s| s.bg(t.surface_low))
                            .child(svg().path("icons/x.svg").size(u(12.)).text_color(t.text_secondary))
                            .on_click(cx.listener(move |ws, _, window, cx| {
                                cx.stop_propagation();
                                ws.remove_bookmark(i, window, cx);
                            })),
                    )
                })
                .on_click(cx.listener(move |ws, _, window, cx| ws.pick_place(i, window, cx)))
        });

        div()
            .track_focus(&pl.focus)
            .key_context("Overlay PlacesList")
            .on_action(cx.listener(|ws, _: &Cancel, window, cx| {
                ws.places = None;
                ws.focus_active(window, cx);
            }))
            .on_action(cx.listener(|ws, _: &CursorUp, _, cx| ws.places_cursor(-1, cx)))
            .on_action(cx.listener(|ws, _: &CursorDown, _, cx| ws.places_cursor(1, cx)))
            .on_action(cx.listener(|ws, _: &Confirm, window, cx| {
                let i = ws.places.as_ref().map_or(0, |p| p.cursor);
                ws.pick_place(i, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &GoUp, _, cx| ws.places_up(cx)))
            .on_action(cx.listener(|ws, _: &AddBookmark, _, cx| ws.add_bookmark_here(cx)))
            .on_action(cx.listener(|ws, _: &NewSubmenu, window, cx| ws.new_submenu(window, cx)))
            .on_action(cx.listener(|ws, _: &RenameBookmark, window, cx| ws.rename_bookmark(window, cx)))
            .on_action(cx.listener(|ws, _: &RemoveBookmark, window, cx| {
                let i = ws.places.as_ref().map_or(0, |p| p.cursor);
                ws.remove_bookmark(i, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &MoveBookmarkUp, _, cx| ws.move_bookmark(false, cx)))
            .on_action(cx.listener(|ws, _: &MoveBookmarkDown, _, cx| ws.move_bookmark(true, cx)))
            .on_action(cx.listener(|ws, _: &CutBookmark, _, cx| ws.cut_bookmark(cx)))
            .on_action(cx.listener(|ws, _: &PasteBookmark, window, cx| ws.paste_bookmark(window, cx)))
            .w(u(520.))
            .max_h(u(560.))
            .flex()
            .flex_col()
            .p_1()
            .rounded(u(t.radius * 2.))
            .bg(t.surface_mid)
            .border_1()
            .border_color(t.surface_line)
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .when(in_tree, |d| {
                        d.child(
                            div()
                                .id("places-up")
                                .p_1()
                                .rounded(u(t.radius))
                                .cursor_pointer()
                                .hover(|s| s.bg(t.surface_high))
                                .child(svg().path("icons/arrow-left.svg").size(u(14.)).text_color(t.text_primary))
                                .on_click(cx.listener(|ws, _, _, cx| ws.places_up(cx))),
                        )
                    })
                    .child(div().truncate().font_weight(gpui::FontWeight::SEMIBOLD).child(title)),
            )
            .child(div().id("places-list").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().track_scroll(&pl.scroll).children(rows))
            .children(empty)
            .when(!hint.is_empty(), |d| d.child(div().px_2().py_1().text_size(u(11.)).text_color(t.text_secondary).child(hint)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(n: &str) -> Bookmark {
        Bookmark::dir(PathBuf::from(format!("/{n}")))
    }
    fn sub(n: &str, items: Vec<Bookmark>) -> Bookmark {
        Bookmark { name: n.into(), path: None, items }
    }
    fn names(items: &[Bookmark]) -> Vec<&str> {
        items.iter().map(|b| b.name.as_str()).collect()
    }

    #[test]
    fn old_flat_config_still_loads() {
        let v: Vec<Bookmark> = serde_json::from_str(r#"["/a", {"name": "W", "items": [{"name": "x", "path": "/x"}]}]"#).unwrap();
        assert_eq!(v, [d("a"), sub("W", vec![Bookmark { name: "x".into(), path: Some("/x".into()), items: vec![] }])]);
        let back: Vec<Bookmark> = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        assert_eq!(back, v);
    }

    #[test]
    fn move_between_submenus() {
        // a, S[b, T[c]], e
        let tree = || vec![d("a"), sub("S", vec![d("b"), sub("T", vec![d("c")])]), d("e")];

        // a into S/T: S shifts from 1 to 0, and so does the level being looked at
        let mut t = tree();
        let mut level = vec![1, 1];
        assert_eq!(move_to(&mut t, &[0], &mut level, 0), Some(0));
        assert_eq!(level, [0, 1]);
        assert_eq!(names(&t[0].items[1].items), ["a", "c"]);

        // c up to the root, before e
        let mut t = tree();
        let mut level = vec![];
        assert_eq!(move_to(&mut t, &[1, 1, 0], &mut level, 2), Some(2));
        assert_eq!(names(&t), ["a", "S", "c", "e"]);

        // within one list, downwards: a to just before e
        let mut t = tree();
        assert_eq!(move_to(&mut t, &[0], &mut vec![], 2), Some(1));
        assert_eq!(names(&t), ["S", "a", "e"]);

        // never a submenu into itself or below itself
        let mut t = tree();
        assert_eq!(move_to(&mut t, &[1], &mut vec![1, 1], 0), None);
        assert_eq!(move_to(&mut t, &[1], &mut vec![1], 0), None);
        assert_eq!(t, tree());
    }

    #[test]
    fn toggle_finds_nested_bookmark() {
        let mut t = vec![d("a"), sub("S", vec![d("b")])];
        assert!(remove_dir(&mut t, Path::new("/b")));
        assert!(t[1].items.is_empty());
        assert!(!remove_dir(&mut t, Path::new("/zzz")));
    }
}
