# Commander

Dvojpanelový správca súborov (Rust + GPUI), verzia 1 podľa [PLAN.md](PLAN.md).

## Build

```sh
# Fedora: sudo dnf install libxkbcommon-x11-devel   (Debian/Ubuntu: viď .github/workflows/ci.yml)
cargo run --release
cargo test            # triedenie + task engine proti temp adresárom
```

Windows a macOS nepotrebujú nič navyše. CI stavia všetky tri OS.

## Klávesy

**F1** zobrazí všetky skratky. Predvolené sú v [assets/keymap.json](assets/keymap.json).
Vlastné patria do `<config_dir>/commander/keymap.json` v rovnakom formáte, nahrávajú sa navrch
predvolených (po reštarte). `null` skratku zruší:

```json
[{ "context": "Workspace", "bindings": { "ctrl-c": "CopyFiles", "f8": null } }]
```

Kontexty: `Workspace` (celé okno), `FileList`, `Viewer`, `Overlay`, `Dialog`, `PlacesList`, `Help`.
Chyby v súbore sa ukážu ako notifikácia pri štarte.

## Konfigurácia

`<config_dir>/commander/config.json` (Linux `~/.config/commander/`): taby, triedenie, záložky,
téma, veľkosť okna. Ak sa súbor nedá načítať (napr. chyba po ručnej úprave), aplikácia ho
odloží ako `config.json.bak`, ukáže chybu a pokračuje s predvolenými hodnotami. Ručne sa dá nastaviť `"editor": "code"` (F4) a `"terminal"` (F9), napr.
`"ghostty --working-directory={dir}"` (`{dir}` = priečinok panela). Bez neho F9 skúša `$TERMINAL`,
`xdg-terminal-exec` a známe terminály.

**Záložky** (Ctrl+\\) sú strom ako hotlist v Total Commanderi: Ctrl+D pridá aktuálny priečinok,
F7 podmenu, F2 premenovať, Del odstrániť, Ctrl+↑/↓ poradie, Ctrl+X a Ctrl+V presun do iného podmenu,
Backspace o úroveň vyššie. Ctrl+D mimo zoznamu pridá priečinok navrch alebo ho odoberie, nech je kdekoľvek.

Vlastná téma: `<config_dir>/commander/themes/dark.json` alebo `light.json` (formát ako `assets/themes/`).

Vlastné jazyky pre farebné zvýraznenie vo vieweri (F3): súbory `.sublime-syntax` (formát Sublime Textu
a `bat`) do `<config_dir>/commander/syntaxes/`, načítajú sa pri štarte.

Ako je kód rozdelený a kde sa dá rozširovať: [ARCHITECTURE.md](ARCHITECTURE.md).

## Poznámky

- `patches/xattr`: xattr 0.2.3 (cez gpui → zed-async-tar) používa `libc::ENOATTR`, ktorý libc 0.2.190
  na Linuxe odstránil. Jednoriadková oprava; zmazať, keď gpui prejde na novší xattr.
- Ikony Lucide (ISC), fonty Open Sans a JetBrains Mono (OFL), licencie sú v `assets/`.
