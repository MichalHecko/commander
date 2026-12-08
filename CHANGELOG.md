# Changelog

Formát podľa [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), verzie podľa
[Semantic Versioning](https://semver.org/). Text releasu na GitHube sa berie zo sekcie danej verzie.

## [1.0.0] - 2026-12-08

Prvé vydanie: dvojpanelový správca súborov pre lokálny disk na Linuxe, Windows a macOS.

### Panely a navigácia
- Dva panely s tabmi (Ctrl+T, Ctrl+W, Ctrl+Tab), Ctrl+↑ otvorí priečinok v novom tabe.
- Breadcrumb, úprava cesty (Ctrl+L, `~` aj relatívne cesty), história Späť / Dopredu (Alt+←/→).
- Stĺpce Name / Size / Perms / Modified, prirodzené triedenie, Alt+1–4 a klik na hlavičku.
- Type-to-find, Quick Filter (Ctrl+S), skryté a systémové súbory (Alt+.).
- Tab prepne panel, Ctrl+U ich prehodí, Ctrl+O otvorí rovnaký priečinok v druhom paneli,
  Ctrl+←/→ otvorí priečinok v ľavom / pravom paneli.
- Auto-refresh, keď sa priečinok zmení na disku.

### Operácie so súbormi
- Kopírovanie (F5), presun (F6), premenovanie (F2), nový priečinok (F7), nový súbor (Shift+F4),
  kôš (F8), trvalé zmazanie (Shift+F8).
- Úlohy bežia na pozadí s progresom a dajú sa zrušiť. Konflikty (prepísať, ponechať obe,
  preskočiť, aj pre všetky) nezdržia ostatné súbory. Nedokončené kopírovanie nenechá
  polovičný súbor.

### Viewer (F3)
- Text so zvýraznením syntaxe a detekciou kódovania, veľké súbory, hex pohľad, obrázky, zoom.
- Vlastné jazyky: súbory `.sublime-syntax` v `<config>/commander/syntaxes/`.

### Ostatné
- Places (Alt+F1): domov, záložky, disky. Záložky ako strom s podmenu (Ctrl+D, Ctrl+\\).
- F4 externý editor, F9 terminál v aktuálnom priečinku, Enter otvorí súbor v predvolenej aplikácii.
- F1 zoznam všetkých skratiek. Skratky sa dajú zmeniť v `<config>/commander/keymap.json`.
- Tmavá a svetlá téma, vlastné témy, zoom celého okna (Ctrl+= / Ctrl+- / Ctrl+0).
- Nastavenia, taby a záložky sa ukladajú. Pokazený `config.json` sa odloží ako `.bak`, nič sa nestratí.
- `commander --version`.

[1.0.0]: https://github.com/MichalHecko/commander/releases/tag/v1.0.0
