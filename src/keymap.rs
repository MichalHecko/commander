//! Key bindings: assets/keymap.json, then `<config>/commander/keymap.json` on top of it, same format:
//! `[{ "context": "Workspace", "bindings": { "ctrl-c": "CopyFiles", "f8": null } }]`.
//! A later entry for the same key and context wins; `null` removes a binding.

use crate::theme::{MONO_FONT, Theme, u};
use gpui::{
    Action, AnyElement, App, Div, DummyKeyboardMapper, Global, KeyBinding, KeyBindingContextPredicate, Keystroke,
    NoAction, div, prelude::*, relative,
};
use gpui_component::kbd::Kbd;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{path::PathBuf, rc::Rc};

pub const BUILT_IN: &str = include_str!("../assets/keymap.json");

#[derive(Deserialize)]
struct Section {
    context: Option<String>,
    bindings: Map<String, Value>,
}

pub struct Binding {
    context: Option<String>,
    keys: String,
    /// Full action name, e.g. "commander::CopyFiles"; None removes the key.
    action: Option<String>,
}

/// The bindings in effect, in keymap order.
pub struct Keymap(Vec<Binding>);
impl Global for Keymap {}

pub fn path() -> PathBuf {
    crate::config::dir().join("keymap.json")
}

/// Installs the built-in keymap and the user's; returns what is wrong with the user's file.
pub fn load(cx: &mut App) -> Vec<String> {
    let mut all = Vec::new();
    let mut errs = Vec::new();
    install(BUILT_IN, &mut all, &mut errs, cx);
    assert!(errs.is_empty(), "built-in keymap: {errs:?}");
    if let Ok(src) = std::fs::read_to_string(path()) {
        install(&src, &mut all, &mut errs, cx);
    }
    cx.set_global(Keymap(effective(all)));
    errs.into_iter().map(|e| format!("{}: {e}", path().display())).collect()
}

fn install(src: &str, all: &mut Vec<Binding>, errs: &mut Vec<String>, cx: &mut App) {
    let sections: Vec<Section> = match serde_json::from_str(src) {
        Ok(s) => s,
        Err(e) => return errs.push(e.to_string()),
    };
    let mut out = Vec::new();
    for s in sections {
        let pred = match s.context.as_deref().map(KeyBindingContextPredicate::parse).transpose() {
            Ok(p) => p.map(Rc::new),
            Err(e) => {
                errs.push(format!("context {:?}: {e}", s.context.unwrap_or_default()));
                continue;
            }
        };
        for (keys, v) in s.bindings {
            let name = match v {
                Value::Null => None,
                Value::String(n) => Some(full_name(&n)),
                _ => {
                    errs.push(format!("{keys:?}: expected an action name or null"));
                    continue;
                }
            };
            let action: Box<dyn Action> = match &name {
                None => Box::new(NoAction),
                Some(n) => match cx.build_action(n, None) {
                    Ok(a) => a,
                    Err(_) => {
                        errs.push(format!("{keys:?}: unknown action {n:?}"));
                        continue;
                    }
                },
            };
            match KeyBinding::load(&keys, action, pred.clone(), false, None, &DummyKeyboardMapper) {
                Ok(b) => {
                    out.push(b);
                    all.push(Binding { context: s.context.clone(), keys, action: name });
                }
                Err(e) => errs.push(format!("invalid key {:?}", e.keystroke)),
            }
        }
    }
    cx.bind_keys(out);
}

/// Our own actions may be written without the "commander::" prefix.
fn full_name(n: &str) -> String {
    if n.contains("::") { n.to_string() } else { format!("commander::{n}") }
}

/// Last definition of a key in a context wins; removed keys are dropped.
fn effective(all: Vec<Binding>) -> Vec<Binding> {
    let mut out: Vec<Binding> = Vec::new();
    for b in all {
        out.retain(|o| (&o.context, &o.keys) != (&b.context, &b.keys));
        if b.action.is_some() {
            out.push(b);
        }
    }
    out
}

/// "secondary-a" -> "Ctrl+A" (⌘A on macOS).
fn label(keys: &str) -> String {
    keys.split_whitespace().map(|k| Keystroke::parse(k).map_or(k.to_string(), |s| Kbd::format(&s))).collect::<Vec<_>>().join(" ")
}

impl Keymap {
    /// Label of the first key for `action` in `context`, e.g. "F5". None if it has no key.
    pub fn key_for(&self, context: &str, action: &dyn Action) -> Option<String> {
        self.0
            .iter()
            .find(|b| b.context.as_deref() == Some(context) && b.action.as_deref() == Some(action.name()))
            .map(|b| label(&b.keys))
    }

    /// Help rows by section: (title, [(description, [key labels])]).
    fn sections(&self, cx: &App) -> Vec<(&'static str, Vec<(String, Vec<String>)>)> {
        let mut secs: Vec<(&'static str, Vec<(&str, Vec<String>)>)> = Vec::new();
        for b in &self.0 {
            let title = match b.context.as_deref() {
                None | Some("Workspace") => "General",
                Some("FileList") => "File list",
                Some("Viewer") => "Viewer",
                Some("PlacesList") => "Places and bookmarks",
                _ => "Dialogs and popups",
            };
            let action = b.action.as_deref().unwrap_or_default();
            let i = secs.iter().position(|s| s.0 == title).unwrap_or_else(|| {
                secs.push((title, Vec::new()));
                secs.len() - 1
            });
            let rows = &mut secs[i].1;
            let j = rows.iter().position(|r| r.0 == action).unwrap_or_else(|| {
                rows.push((action, Vec::new()));
                rows.len() - 1
            });
            let key = label(&b.keys);
            if !rows[j].1.contains(&key) {
                rows[j].1.push(key);
            }
        }
        let docs = cx.action_documentation();
        secs.into_iter()
            .map(|(title, rows)| {
                let rows = rows
                    .into_iter()
                    .map(|(a, keys)| {
                        let doc = docs.get(a).map_or_else(|| a.rsplit("::").next().unwrap_or(a), |d| d.trim());
                        (doc.to_string(), keys)
                    })
                    .collect();
                (title, rows)
            })
            .collect()
    }
}

/// A key cap, as in the action bar.
pub fn chip(key: String, t: &Theme) -> Div {
    div()
        .flex_none()
        .px_1()
        .rounded(u(3.))
        .border_1()
        .border_color(t.surface_high)
        .bg(t.surface_low)
        .font_family(MONO_FONT)
        .text_size(u(11.))
        .text_color(t.text_secondary)
        .child(key)
}

/// F1: every binding in effect, grouped by where it works.
pub fn help(cx: &App) -> AnyElement {
    let t = cx.global::<Theme>().clone();
    // whole sections into the shortest of three columns
    let mut cols: [Vec<_>; 3] = Default::default();
    let mut height = [0; 3];
    for s in cx.global::<Keymap>().sections(cx) {
        let i = (0..3).min_by_key(|&i| height[i]).unwrap_or(0);
        height[i] += s.1.len() + 2;
        cols[i].push(s);
    }
    let column = |secs: Vec<(&'static str, Vec<(String, Vec<String>)>)>| {
        div().flex().flex_col().flex_1().min_w_0().gap_3().children(secs.into_iter().map(|(title, rows)| {
            div()
                .flex()
                .flex_col()
                .gap(u(3.))
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_color(t.text_accent).child(title))
                .children(rows.into_iter().map(|(doc, keys)| {
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().truncate().child(doc))
                        .children(keys.into_iter().map(|k| chip(k, &t)))
                }))
        }))
    };
    div()
        .id("help")
        .w(u(1000.))
        .max_w(relative(0.95))
        .max_h(relative(0.92))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded(u(t.radius * 2.))
        .bg(t.surface_mid)
        .border_1()
        .border_color(t.surface_line)
        .shadow_lg()
        .child(
            div()
                .flex()
                .justify_between()
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_size(u(15.)).child("Keyboard shortcuts"))
                .child(div().text_color(t.text_secondary).child("Esc to close")),
        )
        .child(div().flex().gap_6().children(cols.into_iter().map(column)))
        .child(
            div()
                .text_size(u(12.))
                .text_color(t.text_secondary)
                .child(format!(
                    "Commander {} · Change them in {} (format as assets/keymap.json, restart to apply).",
                    env!("CARGO_PKG_VERSION"),
                    path().display()
                )),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_keymap_names_real_actions() {
        let known: Vec<_> = gpui::generate_list_of_all_registered_actions().map(|a| a.name).collect();
        let sections: Vec<Section> = serde_json::from_str(BUILT_IN).unwrap();
        for (keys, v) in sections.iter().flat_map(|s| &s.bindings) {
            let name = full_name(v.as_str().unwrap());
            assert!(known.contains(&name.as_str()), "{keys}: {name}");
            assert!(Keystroke::parse(keys).is_ok(), "{keys}");
        }
    }

    #[test]
    fn later_wins_and_null_unbinds() {
        let b = |ctx: &str, keys: &str, a: Option<&str>| Binding { context: Some(ctx.into()), keys: keys.into(), action: a.map(Into::into) };
        let eff = effective(vec![
            b("W", "f5", Some("Copy")),
            b("W", "f8", Some("Trash")),
            b("V", "f5", Some("Other")),
            b("W", "f5", Some("Move")),
            b("W", "f8", None),
        ]);
        let got: Vec<_> = eff.iter().map(|b| (b.context.as_deref().unwrap(), b.keys.as_str(), b.action.as_deref().unwrap())).collect();
        assert_eq!(got, [("V", "f5", "Other"), ("W", "f5", "Move")]);
    }
}
