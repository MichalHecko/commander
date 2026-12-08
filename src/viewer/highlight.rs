//! Syntax colors for the viewer. Built-in grammars come from two-face; users add their own
//! `.sublime-syntax` files to `<config>/commander/syntaxes/` (the same format bat and Sublime Text use).

use super::content::Content;
use gpui::{HighlightStyle, Hsla, Rgba};
use std::{ops::Range, path::Path, sync::LazyLock};
use syntect::{
    easy::HighlightLines,
    parsing::{SyntaxReference, SyntaxSet},
};
use two_face::theme::{EmbeddedLazyThemeSet, EmbeddedThemeName};

pub type Highlights = Vec<(Range<usize>, HighlightStyle)>;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(|| {
    let built_in = two_face::syntax::extra_newlines();
    let dir = crate::config::dir().join("syntaxes");
    if !dir.is_dir() {
        return built_in;
    }
    let mut b = built_in.into_builder();
    match b.add_from_folder(&dir, true) {
        Ok(()) => b.build(),
        Err(e) => {
            // ponytail: a broken grammar goes to stderr; show it in the viewer once people write grammars
            eprintln!("commander: syntaxes in {} not loaded: {e}", dir.display());
            two_face::syntax::extra_newlines()
        }
    }
});
static THEMES: LazyLock<EmbeddedLazyThemeSet> = LazyLock::new(two_face::theme::extra);

/// Loading the grammars takes a moment: do it off-thread at startup, not on the first F3.
pub fn warm_up() {
    std::thread::spawn(|| LazyLock::force(&SYNTAXES));
}

/// Extension first, then the whole file name (`Makefile`, `.bashrc`), then the first line (`#!/bin/sh`).
fn detect<'a>(ss: &'a SyntaxSet, path: &Path, first_line: &str) -> Option<&'a SyntaxReference> {
    path.extension()
        .and_then(|e| ss.find_syntax_by_extension(e.to_str()?))
        .or_else(|| ss.find_syntax_by_extension(path.file_name()?.to_str()?))
        .or_else(|| ss.find_syntax_by_first_line(first_line))
        .filter(|s| s.name != "Plain Text")
}

/// Blocking. `None` for big files (lines are decoded lazily) and plain text.
pub fn highlight(path: &Path, c: &Content, dark: bool) -> Option<Vec<Highlights>> {
    let lines = c.small_lines()?;
    let ss = &*SYNTAXES;
    let syntax = detect(ss, path, lines.first().map_or("", |l| l.as_ref()))?;
    let theme = THEMES.get(if dark { EmbeddedThemeName::OneHalfDark } else { EmbeddedThemeName::OneHalfLight });
    let mut h = HighlightLines::new(syntax, theme);
    Some(
        lines
            .iter()
            .map(|l| {
                let line = format!("{l}\n");
                let mut off = 0;
                h.highlight_line(&line, ss)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|(st, text)| {
                        let r = off..(off + text.len()).min(l.len());
                        off += text.len();
                        let c = st.foreground;
                        let color: Hsla = Rgba {
                            r: c.r as f32 / 255.,
                            g: c.g as f32 / 255.,
                            b: c.b as f32 / 255.,
                            a: c.a as f32 / 255.,
                        }
                        .into();
                        (r.start < r.end).then(|| (r, HighlightStyle { color: Some(color), ..Default::default() }))
                    })
                    .collect()
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_without_extension_are_recognized() {
        let ss = &*SYNTAXES;
        let name = |p: &str, first: &str| detect(ss, Path::new(p), first).map(|s| s.name.clone());
        assert_eq!(name("a/main.rs", ""), Some("Rust".into()));
        assert_eq!(name("a/Makefile", "all:"), Some("Makefile".into()));
        assert_eq!(name("a/deploy", "#!/bin/bash"), Some("Bourne Again Shell (bash)".into()));
        assert_eq!(name("a/notes", "hello"), None);
    }
}
