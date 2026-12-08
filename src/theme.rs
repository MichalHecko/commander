use crate::fs::Kind;
use gpui::{App, Global, Hsla, Rems, Window, px, rems};
use gpui_component::{Theme as UiTheme, ThemeMode};
use serde::Deserialize;

/// Design tokens. Built-in JSON in assets/themes; `<config>/commander/themes/{dark,light}.json` overrides.
#[derive(Clone, Deserialize)]
pub struct Theme {
    pub dark: bool,
    pub surface_low: Hsla,
    pub surface_mid: Hsla,
    pub surface_high: Hsla,
    pub surface_line: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_accent: Hsla,
    pub cursor: Hsla,
    pub cursor_inactive: Hsla,
    pub marked: Hsla,
    pub folder: Hsla,
    pub document: Hsla,
    pub archive: Hsla,
    pub disk: Hsla,
    pub image: Hsla,
    pub code: Hsla,
    pub media: Hsla,
    pub other: Hsla,
    pub danger: Hsla,
    pub warning: Hsla,
    pub success: Hsla,
    pub radius: f32,
    pub row_padding: f32,
    pub stripe: f32,
    pub hidden_opacity: f32,
}

impl Global for Theme {}

/// A UI size that follows the zoom (Ctrl+= / Ctrl+-): GPUI rems, 1 rem = 16 px at 100 %.
pub fn u(n: f32) -> Rems {
    rems(n / 16.)
}

/// Zooms everything sized with `u` or GPUI's spacing helpers. The title bar and toolbar keep
/// their size: gpui-component fixes the title bar height.
pub fn set_zoom(zoom: f32, window: &mut Window, cx: &mut App) {
    window.set_rem_size(px(16. * zoom));
    UiTheme::global_mut(cx).font_size = px(13. * zoom);
    window.refresh();
}

pub const UI_FONT: &str = "Open Sans";
pub const MONO_FONT: &str = "JetBrains Mono";

impl Theme {
    pub fn load(dark: bool) -> Self {
        let name = if dark { "dark" } else { "light" };
        let user = crate::config::dir().join("themes").join(format!("{name}.json"));
        if let Some(t) = std::fs::read(&user).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            return t;
        }
        let built_in = if dark {
            include_str!("../assets/themes/dark.json")
        } else {
            include_str!("../assets/themes/light.json")
        };
        serde_json::from_str(built_in).expect("built-in theme")
    }

    pub fn icon(&self, k: Kind) -> (&'static str, Hsla) {
        match k {
            Kind::Folder => ("icons/folder.svg", self.folder),
            Kind::Document => ("icons/file-text.svg", self.document),
            Kind::Archive => ("icons/file-archive.svg", self.archive),
            Kind::Image => ("icons/file-image.svg", self.image),
            Kind::Code => ("icons/file-code.svg", self.code),
            Kind::Media => ("icons/file-play.svg", self.media),
            Kind::Other => ("icons/file.svg", self.other),
        }
    }

    /// Installs the tokens and maps them onto gpui-component's theme so its inputs match.
    pub fn apply(self, window: &mut Window, cx: &mut App) {
        UiTheme::change(if self.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
        let ui = UiTheme::global_mut(cx);
        ui.font_family = UI_FONT.into();
        ui.mono_font_family = MONO_FONT.into();
        ui.font_size = window.rem_size() * (13. / 16.); // follows the zoom
        ui.radius = px(self.radius);
        let c = &mut ui.colors;
        c.background = self.surface_low;
        c.foreground = self.text_primary;
        c.muted_foreground = self.text_secondary;
        c.border = self.surface_line;
        c.input = self.surface_line;
        c.ring = self.text_accent;
        c.caret = self.text_primary;
        c.selection = self.cursor;
        c.primary = self.text_accent;
        c.accent = self.surface_high;
        c.accent_foreground = self.text_primary;
        c.popover = self.surface_mid;
        c.popover_foreground = self.text_primary;
        c.title_bar = self.surface_mid;
        c.title_bar_border = self.surface_line;
        cx.set_global(self);
        window.refresh();
    }
}
