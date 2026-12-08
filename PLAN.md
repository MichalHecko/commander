# Commander: implementačný plán v1

Dvojpanelový správca súborov inšpirovaný [Cuberact Commander](https://www.cuberact.com/commander/).
Cieľ: Linux, Windows a macOS z jedného kódu, natívna rýchlosť, GPU vykresľovanie.

---

## 1. Čo je originál a ako je postavený (zistené z Linux buildu 1.0.0)

**Technológia.** Rust 1.98 a **GPUI**, UI framework editora Zed. Na Linuxe GPUI kreslí cez wgpu
(Vulkan/GL). Ide o jednu 65 MB binárku bez runtime. Potrebuje iba glibc, xcb a xkbcommon.
Nemá v sebe winit, egui, iced, Qt ani GTK.

**Štruktúra kódu** (podľa ciest k zdrojákom, ktoré ostali v binárke):

| Časť | Moduly |
|---|---|
| `cuberact-kit` (zdieľaná knižnica pre ich aplikácie) | text_field, text_view, markdown, syntax, menu, tooltip, theme_registry, theme_editor, update, trial/licence |
| `source/`: abstrakcia súborového systému | core, entry_tree, worker_pool, poll_scheduler, source_registry |
| `sources/`: implementácie | local, zip, tar, archive (7z, iso, rpm…), ftp, sftp, find, cmd |
| `task/`: operácie na pozadí | registry, worker |
| `view/`: obrazovky | panel, folder/*, file_list, viewer/*, diff/*, dialógy, task_strip, task_window, toolbar, actionbar, preferences |
| ostatné | git.rs (volá binárku `git`), sync/, digest.rs, theme.rs, config.rs |

**Použité crates (výber):** syntect + two-face (zvýrazňovanie syntaxe cez sady z `bat`, 190+ jazykov),
similar (diff), zip, sevenz-rust2, tar, unrar, cab, backhand (SquashFS), suppaftp, ssh2, trash,
oo7 (keychain), image, jxl-oxide, exr, resvg, kamadak-exif, lofty, lopdf, encoding_rs + chardetng,
regex, memmap2, rayon, smol, ureq + rustls, serde_json. Nepoužíva `notify`: zmeny v priečinkoch
zisťuje periodickým čítaním (`poll_scheduler`).

**Zásada z ich webu:** *„The interface never waits for the disk or the network."* Všetky I/O
operácie bežia mimo UI vlákna, aj obyčajné čítanie priečinka.

### Vizuálny jazyk (zo screenshotov)
- Navrchu toolbar (späť/vpred, nástroje; vpravo zoom, prehodenie panelov, nastavenia).
- Každý panel má breadcrumb cestu s ikonami a ceruzkou na úpravu, hlavičku stĺpcov, zoznam a stavový riadok.
  V stavovom riadku je „10 of 11 items“, voľné miesto a ikony (hľadať, výber, hidden, terminál).
- Pod panelmi je **pás úloh**: karty s farebným štítkom (Copy, Move), percentami, menom súboru a tenkým progress pruhom.
  Kliknutím sa otvorí detail s grafom rýchlosti a záložkami „Needs attention“ a „All items“.
  Konflikty sa riešia po položkách, kým zvyšok kopírovania beží ďalej.
- Úplne dole je **action bar** s F-klávesami ako „kbd“ štítkami (F2 Rename, F3 View…). Nedostupné akcie sú stlmené.
- Písmo UI je Open Sans. Stĺpce Size/Perms/Modified sú v JetBrains Mono, takže čísla lícujú.
- Ikony sú farebné podľa typu: priečinok žltý, dokument zelený, archív oranžový, disk tyrkysový.
- Témy sú postavené na tokenoch. Dark: `surface.low #1a1a1a`, `surface.mid #313131`, `surface.high #585858`,
  `surface.line #404040`, `text.primary #fff`, `text.secondary #bababa`, `text.accent #0d8aff`.
  Číselné parametre: corner radius, icon scale, secondary text scale, text padding (hustota riadkov),
  šírka selection pásika, priehľadnosť skrytých súborov.

---

## 2. Voľba technológií

### Odporúčanie: **Rust + GPUI (+ gpui-component)**

| | |
|---|---|
| Jazyk | Rust (stable, edícia 2024) |
| UI | [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), GPU vykresľovanie: Metal (mac), DirectX/wgpu (Windows), Vulkan/GL (Linux) |
| Widgety | [gpui-component](https://github.com/longbridge/gpui-component): Input, virtualizovaný List/DataTable, Tabs, Menu, Dialog, Kbd, témy |
| Build | cargo; CI cez GitHub Actions s maticou ubuntu/windows/macos |
| Balenie | Linux tar.gz + `install.sh` (ako originál), neskôr AppImage. Windows: per-user installer (Inno Setup alebo cargo-packager). macOS: .app + .dmg (cargo-packager), podpis a notarizácia neskôr |

**Prečo:** Je to presne stack originálu, takže rovnaký pocit (rýchlosť, ostré písmo, plynulý scroll)
je preukázateľne dosiahnuteľný. Výsledkom je jedna malá binárka bez runtime. Zed na ňom beží na všetkých troch OS.

**Riziká:**
- API GPUI sa mení a Zed ho zatiaľ nevydáva ako stabilný crate.
  Opatrenie: pripnúť `rev` v Cargo.toml (alebo verziu, ktorú pripína gpui-component) a aktualizovať vedome.
- Dokumentácie je málo. Najlepšie príklady sú zdrojáky Zedu a `gpui-component/examples`.
- Rust má strmú krivku učenia. Ak je tím z JVM, počítaj s tým v odhadoch.

### Alternatívy (a prečo nie ako prvá voľba)
| Stack | Za | Proti |
|---|---|---|
| **Kotlin + Compose Multiplatform Desktop** | Skia/GPU, rýchly vývoj pre Java/Kotlin tím, vyzrelé nástroje (IntelliJ, jpackage) | Pribalené JRE má ~80–120 MB, štart je pomalší a spotreba RAM vyššia. **Najlepšia záloha, ak Rust nie je realistický.** |
| Rust + egui / iced / Slint | Stabilnejšie API | egui pôsobí „nástrojovo“. iced a Slint majú slabšie spracovanie textu a virtualizáciu pre veľké zoznamy. |
| Tauri (Rust + web UI) | Jednoduché UI v HTML/CSS | Na každom OS iný webview (WebKitGTK na Linuxe je slabý), réžia IPC, nepôsobí natívne |
| C++ / Qt | Vyzreté, natívne | Licencovanie, pomalší vývoj, ťažko dosiahnuť tento moderný vzhľad |

---

## 3. Rozsah v1 (MVP)

Cieľ v1 je **správca súborov použiteľný na každodennú prácu s lokálnym diskom**. Všetko ostatné patrí do v2.

**V1 obsahuje:**
1. **Okno:** toolbar, dva panely, stavové riadky, action bar s F-klávesami, tmavá a svetlá téma.
2. **Panel:** breadcrumb (klikateľné segmenty), úprava cesty (Ctrl+L), riadok `..`.
   Stĺpce Name / Size / Perms (na Windows atribúty) / Modified, triedenie klikom na hlavičku,
   prirodzené triedenie (`file2 < file10`), ikony podľa typu, skryté súbory (Ctrl+.).
3. **Klávesnica a výber:** šípky, Home/End, PgUp/PgDn, Insert/Space/Shift+šípky, Ctrl+A.
   Tab prepína panel, Ctrl+U prehodí panely, Ctrl+←/→ otvorí v druhom paneli.
   Back/Forward história, type-to-find, Quick Filter (Ctrl+S).
4. **Taby** v každom paneli (Ctrl+T/W/Tab). Pamätajú si priečinok a triedenie.
5. **Operácie na pozadí:** F5 kopírovať, F6 presunúť, F2 premenovať v riadku (označí meno bez prípony),
   F7 nový priečinok, Shift+F4 nový súbor, F8 do koša, Shift+F8 zmazať natrvalo.
   Pás úloh s progresom, zrušenie úlohy.
   **Konflikty** (Overwrite / Keep both / Skip, jednotlivo alebo pre všetky) neblokujú ostatné súbory.
6. **Viewer (F3):** text so zvýrazňovaním syntaxe a detekciou kódovania. Veľké súbory cez mmap, riadky sa čítajú postupne.
   Hex pohľad, obrázky (PNG/JPEG/GIF/WebP/SVG), zoom. Esc zatvára.
7. **Externé aplikácie:** Enter na súbore otvorí systémovú asociáciu, F4 externý editor, F9 terminál v aktuálnom priečinku.
8. **Places (Alt+F1):** záložky (Ctrl+D) a pripojené disky. Voľné miesto v stavovom riadku.
9. **Auto-refresh** panelu, keď sa priečinok zmení.
10. **Perzistencia:** taby, stĺpce, záložky, veľkosť okna a téma v JSON v `config_dir()/commander/`.

**Do v2 a neskôr:** rozpísané v kapitole 7 (Roadmapa po v1). Zoom celého UI a vlastné skratky
sú už hotové (kapitola 6).

---

## 4. Architektúra v1

Jeden crate. `cuberact-kit` majú originál zvlášť, lebo ho zdieľajú dve aplikácie, ale my takú potrebu nemáme.

```
commander/
  Cargo.toml
  assets/            ikony (SVG, napr. Lucide – ISC), fonty (Open Sans, JetBrains Mono – OFL),
                     themes/dark.json, themes/light.json, keymap.json
  src/               (skutočný stav, december 2026)
    main.rs          štart, okno, Workspace, listing, navigácia, toolbar, action bar
    actions.rs       všetky príkazy (doc komentáre = texty v F1)
    keymap.rs        načítanie assets/keymap.json + používateľského keymap.json, F1 help
    fs.rs            lokálny disk: listing, triedenie, skryté/systémové súbory, disky, malé operácie
    panel.rs         stav panelu (taby, cesta, výber, kurzor, história, filter) + vykreslenie zoznamu
    places.rs        Places (Alt+F1) a strom záložiek (Ctrl+\): dáta, migrácia, popup, úpravy
    dialog.rs        modálne dialógy
    external.rs      terminál, editor, predvolená aplikácia
    tasks.rs         task engine: copy/move/delete/trash, progres, konflikty (testy proti temp adresárom)
    task_ui.rs       spustenie úloh, pás úloh, detail úlohy
    viewer/          content.rs (súbor → riadky), highlight.rs (syntax), mod.rs (UI)
    theme.rs         tokeny, načítanie JSON, zoom (rem jednotky)
    config.rs        serde JSON perzistencia
```
`file_list.rs` z pôvodného návrhu nevznikol, zoznam vykresľuje `panel.rs`. Vrstvy, pravidlá
závislostí, body rozšírenia a pluginy sú v [ARCHITECTURE.md](ARCHITECTURE.md).

### Kľúčové rozhodnutia
- **UI vlákno nikdy nečíta disk.** `read_dir` beží cez `cx.background_spawn`. Výsledok sa pošle späť
  a zobrazí naraz. Pri obrovských priečinkoch (>10 000 položiek) prichádza po dávkach.
- **Zoznam súborov** je GPUI `uniform_list`, teda virtualizovaný, takže 100 000 riadkov nie je problém.
  V spike treba vyskúšať, či stačí `DataTable` z gpui-component. Ak nedovolí vzhľad zo screenshotov
  (zvýraznenie pri type-to-find, stlmené skryté súbory), riadok sa vykreslí vlastnou funkciou.
- **Task engine:** každá úloha beží na vlastnom vlákne a do UI posiela udalosti cez kanál
  (`Progress`, `ItemDone`, `Conflict(id)`, `Failed`). Konflikt sa zaradí do frontu „Needs attention“
  a vlákno pokračuje ďalšími súbormi. Keď používateľ rozhodne, odpoveď ide späť kanálom.
  Kopírovanie ide po blokoch (1–4 MB), aby bol progres po bajtoch a zrušenie fungovalo okamžite.
  Zachováva mtime a práva (`File::set_times`, `set_permissions`). Kopíruje sa do dočasného mena
  a až na konci sa premenuje, aby po páde neostal polovičný súbor pod pravým menom.
  Move znamená `rename` na tom istom zväzku, inak copy a potom delete až po úspechu.
- **Sledovanie zmien:** crate `notify` (inotify / ReadDirectoryChangesW / FSEvents) s debounce.
  Ak bude robiť problémy (sieťové disky), prejdeme na polling ako originál.
- **Klávesové skratky:** natívne GPUI `actions!` + `assets/keymap.json`. Používateľ ich prepíše alebo
  zruší (`null`) v `<config>/commander/keymap.json`. F1 help sa generuje z platnej keymapy,
  takže nikdy neklame. Nová funkcia = action s doc komentárom + riadok v keymap.json.
- **Zoom:** veľkosti UI sú v rem jednotkách (`theme::u`), zoom = `window.set_rem_size`.
  Pixely ostávajú len pre title bar (gpui-component má pevnú výšku) a pre výpočty.
- **Multiplatformové pasce:** dlhé cesty a UNC na Windows, písmená diskov ako koreň v Places,
  case-insensitive porovnávanie mien na Windows a macOS, symlinky a junctions, chýbajúce `rwx` na Windows.

### Crates pre v1
`gpui`, `gpui-component`, `serde` + `serde_json`, `dirs`, `notify`, `trash`, `open`,
`syntect` + `two-face`, `encoding_rs` + `chardetng`, `memmap2`, `image`, `resvg`, `sysinfo` (disky
a voľné miesto), `jiff` alebo `chrono` (formát dátumu). Ďalšie pridávať, až keď ich treba.

---

## 5. Fázy a odhad (1 vývojár, ktorý Rust už ovláda)

| # | Fáza | Výstup | Odhad | Stav |
|---|---|---|---|---|
| 0 | **Spike / rozhodovacia brána** | GPUI okno na všetkých 3 OS v CI, `uniform_list` so 100k riadkami, keymap, témové tokeny, test IME a HiDPI. **Ak tu GPUI zlyhá, prejdeme na Compose Desktop.** | 1 týž. | ✅ |
| 1 | Panel (len čítanie) | dva panely, listing na pozadí, stĺpce, triedenie, breadcrumb, navigácia, stavový riadok | 2 týž. | ✅ |
| 2 | Klávesnica, výber, taby | celá sada z bodu 3.3 a 3.4, type-to-find, quick filter, história | 1–2 týž. | ✅ |
| 3 | Task engine | copy/move/delete/trash/mkdir/rename, pás úloh, detail, konflikty, zrušenie. **Testy proti tempdir** (prepis, keep both, zrušenie v polovici, move medzi zväzkami) | 2–3 týž. | ✅ |
| 4 | Viewer | text + syntax + kódovanie, veľké súbory, hex, obrázky | 2 týž. | ✅ |
| 5 | Places, config, témy, externé aplikácie, auto-refresh | body 3.7–3.10, dark a light téma | 1–2 týž. | ✅ |
| 6 | Balenie a release | tar.gz + install.sh, Windows installer, macOS dmg, verzovanie, changelog | 1 týž. | ✅ (Windows/macOS čaká na prvý beh v CI) |

**Spolu približne 10–13 týždňov** do v1. Pre tím z JVM, ktorý sa Rust ešte učí, počítaj zhruba 1,5×.

---

## 6. Stav v1 (december 2026)

**Hotové podľa plánu:** body 3.1–3.9. Z bodu 3.10 chýbajú iba stĺpce: ich šírka sa nedá meniť,
takže nie je čo ukladať (presunuté do fázy 15).

**Hotové nad rámec plánu:**
- **Skratky v konfiguračnom súbore** a F1 help so všetkými skratkami (generovaný z keymapy).
- **Hierarchické záložky** (Ctrl+\\) ako hotlist v Total Commanderi: podmenu, premenovanie, poradie,
  presun medzi podmenu (Ctrl+X/V). Staré ploché záložky sa načítajú bez zmeny.
- **Zoom UI** Ctrl+= / Ctrl+- / Ctrl+0 (60–200 %), ukladá sa.
- **F10** koniec s potvrdením, **Ctrl+↑** priečinok v novom tabe, **Ctrl+O** rovnaký priečinok
  v druhom paneli (MC Alt+I), **Alt+.** skryté a systémové súbory, **Alt+1–4** triedenie.
- **F9** spoľahlivo: terminál dostane priečinok explicitne (`--working-directory`),
  `{dir}` v nastavení, chyba sa ukáže, keď žiaden terminál nie je.

**Do vydania v1 ostáva:** pushnúť tag `v1.0.0` a skontrolovať balíky z CI na Windows a macOS
(fáza 6 je hotová, inštalátory sa dajú postaviť len na ich OS).

**Refaktor (december 2026):** `main.rs` rozdelený (actions, dialógy, externé programy, úlohy),
viewer rozdelený na načítanie / zvýraznenie / UI, UI volá disk len cez `fs.rs`. Opravené:
strata konfigurácie (dlh č. 1), zvýraznenie súborov bez prípony (`Makefile`, skripty so shebangom),
relatívna cieľová cesta v F5/F6 a v Ctrl+L sa brala od priečinka procesu, nie panela.
Nové: vlastné jazyky vo vieweri (`syntaxes/*.sublime-syntax`).

---

## 7. Roadmapa po v1

Poradie je podľa hodnoty pre každodennú prácu a podľa závislostí: najprv integrácie (Git,
kontextové menu, schránka), potom lacné veci, ktoré používateľ cíti denne, potom porovnávanie
a hľadanie, potom `Source` trait (archívy, sieť), nakoniec personalizácia. Odhad platí pre 1 vývojára, ktorý Rust ovláda.

| # | Fáza | Hlavný obsah | Odhad | Verzia |
|---|---|---|---|---|
| 6 | Balenie a release | z kapitoly 5 | 1 týž. | **1.0** |
| 7 | Integrácie | Git, kontextové menu, drag & drop, systémová schránka, Otvoriť pomocou, vlastné príkazy | 3–4 týž. | 1.1 |
| 8 | Drobnosti a robustnosť | paleta príkazov, výber podľa masky, veľkosti priečinkov, vlastnosti, história priečinkov, hľadanie vo vieweri | 2 týž. | 1.2 |
| 9 | Porovnávanie | porovnanie súborov, porovnanie priečinkov, synchronizácia | 3–4 týž. | 1.2 |
| 10 | Hľadanie a navigácia | Find Files, flat view, strom priečinkov | 2 týž. | 1.2 |
| 11 | `Source` trait a archívy | archív ako priečinok, rozbalenie, balenie | 4 týž. | 1.3 |
| 12 | Nástroje nad súbormi | Multi-Rename, kontrolné súčty, práva a atribúty, rozdelenie a spojenie súborov | 2 týž. | 1.3 |
| 13 | Sieť | SFTP, FTP/FTPS, správca pripojení, heslá v keychaine | 3–4 týž. | 2.0 |
| 14 | Viewer a náhľady | Quick View, Markdown, miniatúry obrázkov, EXIF a médiá | 2–3 týž. | 2.0 |
| 15 | Personalizácia | stĺpce, nastavenia v GUI, editor tém, vlastný toolbar, preklady SK/CZ/EN | 2–3 týž. | 2.x |
| 16 | Prevádzka | auto-update, podpisovanie, crash log, výkonnostné testy, UI testy | 1–2 týž. | 2.x |

**Spolu približne 25–31 týždňov** po v1.

### Fáza 7: Integrácie (3–4 týž.)
- **Git:** stĺpec stavu (M, A, ?, ignorované stlmené) z `git status --porcelain=v2 -z` na pozadí,
  vetva a ahead/behind v stavovom riadku. Neskôr história súboru vo vieweri. Volá binárku `git`
  ako originál, bez `libgit2`.
- **Kontextové menu:** pravé tlačidlo a Shift+F10. Otvoriť, Otvoriť pomocou, F3/F4, kopírovať
  cestu, premenovať, do koša. Položky pre funkcie z neskorších fáz (vlastnosti, porovnať pri dvoch
  označených) pribudnú spolu s nimi.
- **Otvoriť pomocou:** zoznam aplikácií pre typ súboru (Linux `.desktop` + mime, Windows
  `SHAssocEnumHandlers`, macOS `LSCopyApplicationURLsForURL`).
- **Systémová schránka pre súbory:** Ctrl+C / Ctrl+X / Ctrl+V v zozname, formáty `text/uri-list`
  a `x-special/gnome-copied-files`, takže kopírovanie funguje aj s Nautilusom, Explorerom a Finderom.
  Riziko: GPUI schránka vie len text a obrázky, môže byť treba `wl-clipboard-rs` / `arboard`.
- **Drag & drop:** medzi panelmi (GPUI `on_drag` / `on_drop`) a z iných aplikácií do okna.
  Ťahanie von do iných aplikácií GPUI zatiaľ nevie, preto len dnu.
- **Vlastné príkazy** (MC F2 user menu, TC usercmd): akcia s parametrami v keymap.json, napr.
  `["commander::Run", {"cmd": "code {path}"}]`, zástupné znaky `{path}`, `{dir}`, `{name}`,
  `{marked}`. Keymap parser treba rozšíriť o action s parametrami (GPUI to podporuje).
- **Príkazový riadok** pod panelmi (MC, TC) iba ak sa tak rozhodne: Enter spustí príkaz
  v priečinku panela v termináli, Ctrl+Enter vloží meno súboru pod kurzorom.

### Fáza 8: Drobnosti a robustnosť (2 týž.)
- ✅ **Konfigurácia sa nesmie stratiť** (dlh č. 1): pri chybe parsovania sa pôvodný súbor odloží
  ako `config.json.bak` a ukáže sa notifikácia.
- **Paleta príkazov** Ctrl+Shift+P: všetky actions s popisom a skratkou, fuzzy filter. Stavia na
  doc komentároch, ktoré už používa F1, takže je lacná a sprístupní aj funkcie bez skratky.
- **Výber podľa masky** (FileList): `+` označiť (`*.rs;*.toml`), `-` odznačiť, `*` invertovať,
  ako Num+/Num-/Num* v TC. Treba overiť, či GPUI rozlišuje numerickú klávesnicu.
- **Veľkosť priečinka:** Space na priečinku označí a dopočíta veľkosť do stĺpca Size (TC),
  Alt+Shift+Enter pre všetky. Počíta sa na pozadí, dá sa zrušiť, výsledok sa drží do refreshu.
- **Vlastnosti** Alt+Enter: veľkosť, dátumy, vlastník, práva, cieľ symlinku, typ.
- **História priečinkov** Alt+↓: popup s nedávnymi priečinkami panelu (zásobník späť) a globálne.
- **Cesta do schránky** Ctrl+Shift+C: plné cesty označených položiek.
- **Viewer:** hľadanie (Ctrl+F alebo F7, potom F3 / Shift+F3), zalamovanie riadkov (W),
  skok na riadok (Ctrl+G). Bez hľadania je viewer na logy takmer nepoužiteľný.
- **Windows F9:** Windows Terminal (`wt -d`), potom PowerShell, až potom `cmd`.

### Fáza 9: Porovnávanie (3–4 týž.)
- **Porovnanie súborov** (návrh Alt+C, pozri otvorené rozhodnutia): súbor pod kurzorom v ľavom
  a v pravom paneli, alebo dva označené v jednom. Celoobrazovkový pohľad ako F3: dva stĺpce
  so synchronizovaným scrollom, zvýraznené zmenené, pridané a zmazané riadky, `n` / `p` ďalší
  a predchádzajúci rozdiel. Crate `similar` (Myers/Patience diff). Binárne súbory: „zhodné“
  alebo offset prvého rozdielu. Veľké súbory porovnávať na pozadí, s limitom a varovaním.
- **Porovnanie priečinkov** Shift+F2 (TC): v oboch paneloch označí súbory, ktoré chýbajú na druhej
  strane alebo sa líšia (veľkosť, čas, voliteľne obsah).
- **Synchronizácia priečinkov** Ctrl+Shift+S: zoznam rozdielov so smerom (→, ←, =, ≠), používateľ
  smer prepne alebo položku vynechá, beh ide cez existujúci task engine (copy, konflikty, zrušenie).
  Voliteľne podpriečinky a filter masky. Mazanie na cieľovej strane len po výslovnom zapnutí.

### Fáza 10: Hľadanie a navigácia (2 týž.)
- **Find Files** Alt+F7 (TC), v GNOME je Alt+F7 obsadené presunom okna, preto aj Ctrl+Shift+F.
  Maska mien, text alebo regex v obsahu, veľkosť a dátum, hĺbka, skryté súbory, voliteľne
  `.gitignore`. Výsledky prichádzajú priebežne, hľadanie sa dá zrušiť. „Do panelu“ otvorí
  výsledky ako virtuálny tab, nad ktorým fungujú bežné operácie (F3, F5, F8…).
  Crates `ignore` (paralelný walker, už je v strome závislostí) a `grep-searcher` + `grep-regex`.
- **Flat view** Ctrl+B (TC): všetky súbory z podpriečinkov v jednom zozname, s relatívnou cestou.
  Používa ten istý walker.
- **Strom priečinkov** Alt+F10 (TC), v GNOME obsadené maximalizovaním, preto aj Ctrl+Shift+D:
  popup so stromom, type-to-find, Enter otvorí v paneli.

### Fáza 11: `Source` trait a archívy (4 týž.)
Najväčšia architektonická zmena po v1, preto ide pred sieť a nástroje.
- **`Source` trait:** `list(path)`, `metadata`, `open_read`, voliteľne `open_write`, `mkdir`,
  `remove`, `rename`. Implementácie `Local`, `Zip`, `Tar`, `SevenZip`, neskôr `Sftp`, `Ftp`.
  Cesta v tabe sa zmení z `PathBuf` na `Location { source, path }`, napr. `/home/a.zip` + `/dir`.
  Task engine číta zo zdroja a zapisuje do cieľa prúdom, kopírovanie z archívu je teda F5.
  Breadcrumb ukazuje hranicu archívu. Auto-refresh zostáva len pre `Local`.
- **Čítanie:** zip (`zip`), tar + gz/xz/zst/bz2 (`tar`, `flate2`, `liblzma`, `zstd`, `bzip2`),
  7z (`sevenz-rust2`), rar len na čítanie (`unrar`, licencia dovoľuje iba rozbaľovanie).
  Enter na archíve vojde dnu, F3 vo vnútri rozbalí do dočasného súboru.
- **Balenie** Alt+F5 (TC): zip, tar.gz, 7z, úroveň kompresie, voliteľne heslo pre zip (AES).
  **Rozbalenie** Alt+F9 (TC) do druhého panelu.
- **Riziká:** zmena typu cesty prejde celým kódom (panel, tasks, places, viewer), preto najprv
  refaktor s jedinou implementáciou `Local` a zelenými testami, až potom archívy.

### Fáza 12: Nástroje nad súbormi (2 týž.)
- **Multi-Rename** Ctrl+M (TC): masky `[N]` meno, `[E]` prípona, `[C]` počítadlo, `[D]` dátum,
  hľadať a nahradiť (aj regex), veľké a malé písmená, náhľad starého a nového mena pred spustením,
  detekcia kolízií, undo poslednej dávky.
- **Kontrolné súčty:** vytvoriť `.sha256` / `.md5` pre označené a overiť existujúci súbor
  s kontrolnými súčtmi. Beží ako úloha s progresom. Crates `sha2`, `md-5`, voliteľne `blake3`.
- **Práva a atribúty:** dialóg rwx a vlastník (Unix) alebo atribúty (Windows), rekurzívne,
  zmena dátumu. Návrh Ctrl+Shift+A.
- **Rozdelenie a spojenie súboru** podľa veľkosti (TC). Nízka priorita.

### Fáza 13: Sieť (3–4 týž.)
- **SFTP** cez `russh` + `russh-sftp` (čistý Rust, bez C a OpenSSL) a **FTP/FTPS** cez `suppaftp`,
  oboje ako `Source`. Kľúče z `~/.ssh` a ssh-agent, `known_hosts` s potvrdením nového hostiteľa.
- **Správca pripojení** Ctrl+F (TC): uložené servery, priečinky, posledné pripojenia.
  Heslá v systémovom keychaine (`keyring` crate, na Linuxe Secret Service), nikdy nie v config.json.
- Pripojenie je tab: odpojenie = zatvorenie tabu, výpadok spojenia = chyba v tabe, nie pád.
- SMB a WebDAV netreba robiť, na Linuxe sú cez GVfs vidieť ako lokálne cesty
  (`/run/user/<uid>/gvfs`), stačí ich ukázať v Places.

### Fáza 14: Viewer a náhľady (2–3 týž.)
- **Quick View** (TC Ctrl+Q): druhý panel ukazuje obsah súboru pod kurzorom (text, obrázok,
  Markdown). Konflikt s Ctrl+Q = Quit, pozri otvorené rozhodnutia.
- **Markdown** vykreslený cez markdown/text view z gpui-component.
- **Miniatúry** (TC Ctrl+Shift+F1): mriežka obrázkov, dekódovanie na pozadí, cache podľa
  freedesktop špecifikácie (`~/.cache/thumbnails`), takže sa zdieľa s Nautilusom.
- **Info o súbore:** EXIF (`kamadak-exif`), audio a video tagy (`lofty`).
- PDF len text (`lopdf`). Vykresľovanie PDF potrebuje pdfium, odložiť.

### Fáza 15: Personalizácia (2–3 týž.)
- **Stĺpce:** ťahaním meniť šírku, skryť a zobraziť, poradie. Ukladá sa (dokončí bod 3.10).
- **Nastavenia v GUI** Ctrl+,: téma, zoom, editor, terminál, potvrdzovanie, skryté súbory.
  Keymap editor v F1 helpe: klik na skratku → stlačiť novú → zapíše sa do keymap.json.
- **Editor tém** so živým náhľadom tokenov (originál ho má), uloženie do `themes/`.
- **Vlastný toolbar:** tlačidlá = actions alebo vlastné príkazy z fázy 7.
- **Preklady** SK/CZ/EN cez `rust-i18n` (už je v strome závislostí cez gpui-component).
- **Načítanie zmien bez reštartu** pre keymap.json, config.json a témy (už máme `notify`).

### Fáza 16: Prevádzka (1–2 týž.)
- **Auto-update:** kontrola GitHub Releases, stiahnutie, overenie podpisu, výmena binárky
  pri ďalšom štarte. Vypínateľné, bez telemetrie.
- **Podpisovanie:** Windows Authenticode, macOS podpis a notarizácia (cargo-packager).
- **Crash log:** panic hook zapíše stack do `<data_dir>/commander/crash.log`, pri ďalšom štarte
  ponúkne jeho otvorenie.
- **Testy:** UI toky cez GPUI `test-support` (klávesnica → stav panelu), výkonnostný test
  listingu 100 000 súborov a priepustnosti kopírovania v CI, aby sa regresie ukázali hneď.

### Navrhované nové skratky (overené proti keymap.json a GNOME)

| Skratka | Funkcia | Fáza | Poznámka |
|---|---|---|---|
| Shift+F10 | kontextové menu | 7 | TC |
| Ctrl+C / X / V | súbory cez systémovú schránku | 7 | v PlacesList majú Ctrl+X/V iný význam, OK |
| Ctrl+Shift+P | paleta príkazov | 8 | |
| `+` `-` `*` | označiť / odznačiť podľa masky, invertovať | 8 | TC Num+/-/*, overiť numerickú klávesnicu |
| Space na priečinku | označiť + veľkosť | 8 | TC |
| Alt+Shift+Enter | veľkosti všetkých priečinkov | 8 | TC |
| Alt+Enter | vlastnosti | 8 | TC |
| Alt+↓ | história priečinkov | 8 | TC |
| Ctrl+Shift+C | plné cesty do schránky | 8 | |
| Ctrl+F, F3, W, Ctrl+G | hľadanie, ďalší výskyt, zalamovanie, riadok (viewer) | 8 | len v kontexte Viewer |
| Alt+C | porovnať súbory | 9 | čaká na rozhodnutie |
| Shift+F2 | porovnať priečinky | 9 | TC |
| Ctrl+Shift+S | synchronizovať priečinky | 9 | |
| Alt+F7, Ctrl+Shift+F | Find Files | 10 | Alt+F7 v GNOME = presun okna |
| Ctrl+B | flat view | 10 | TC |
| Alt+F10, Ctrl+Shift+D | strom priečinkov | 10 | Alt+F10 v GNOME = maximalizovať |
| Alt+F5 / Alt+F9 | zabaliť / rozbaliť | 11 | TC |
| Ctrl+M | Multi-Rename | 12 | TC |
| Ctrl+Shift+A | práva a atribúty | 12 | |
| Ctrl+F | pripojenie na server | 13 | TC, v zozname, nie vo vieweri |
| Ctrl+Q | Quick View | 14 | konflikt s Quit, rozhodnúť |
| Ctrl+, | nastavenia | 15 | |

---

## 8. Známe dlhy a riziká

1. ~~**Strata konfigurácie**~~ opravené: pokazený config.json sa odloží ako `config.json.bak`
   a ukáže sa chyba.
2. **Build na Linuxe** potrebuje `libxkbcommon-x11-devel` aj na Waylande, lebo gpui-component
   zapína GPUI s X11 (je v README). Hotový balík potrebuje len bežné knižnice, `install.sh`
   upozorní, ak niektorá chýba.
3. **Ctrl+\\** sa na slovenskom a českom rozložení stlačiť nedá (\\ je AltGr+Q). Pridať druhú
   predvolenú skratku, napr. Ctrl+Shift+B.
4. **Zoom:** title bar a toolbar sa nezväčšujú (pevná výška v gpui-component), textové polia len
   čiastočne. F3 viewer má vlastný zoom.
5. ~~**Text v hlavičke viewera**~~ opravené: skratky sa berú z keymapy.
6. **Windows a macOS** sa zatiaľ iba kompilujú v CI, ručne neoverené: skryté a systémové súbory,
   F9, junctions pri kopírovaní (poznámka v `tasks.rs`), inštalátor, ikona v `.exe`. Balíky nie sú
   podpísané (fáza 16), macOS len pre Apple silicon.
7. **Viewer reže veľmi dlhé riadky** (poznámka vo `viewer/content.rs`), minifikovaný 1 MB súbor sa
   zobrazí skrátene.
8. **Žiadne UI testy:** testy pokrývajú triedenie, task engine, keymapu a strom záložiek.
   Klávesové toky treba overovať ručne (fáza 16).
9. **GPUI nemá prístupnosť** (čítačky obrazovky). Sledovať vývoj v Zede, sami to neriešiť.
10. **Licencie pred verejným vydaním:** projekt zatiaľ nemá vlastnú licenciu (rozhodnutie autora).
    Balíky obsahujú licencie fontov a ikon, ale nie texty licencií Rust knižníc (MIT/Apache ich
    vyžadujú pri šírení binárky). Riešenie: `cargo about generate` → `THIRD-PARTY.html` v `dist.sh`
    a v inštalátoroch.

---

## 9. Otvorené rozhodnutia

| Otázka | Možnosti | Návrh |
|---|---|---|
| Skratka pre porovnanie súborov | Alt+C, Ctrl+F2, iná | Alt+C |
| Ctrl+Q: Quit alebo Quick View | ponechať Quit / dať Quick View ako TC a Quit nechať na F10 a Alt+F4 | Quick View, ak chceme byť bližšie TC |
| Príkazový riadok pod panelmi | áno (MC/TC zvyk) / nie (máme F9 a vlastné príkazy) | najprv vlastné príkazy, riadok podľa spätnej väzby |
| SFTP knižnica | `russh` (čistý Rust) / `ssh2` (libssh2, C) | `russh` |
| Zápis do archívov | len zabaliť a rozbaliť / aj pridávať a mazať vnútri | najprv bez úprav vnútri |
| Pluginy (ako WCX/WLX v TC) | 4 úrovne, pozri [ARCHITECTURE.md](ARCHITECTURE.md) kap. 4 | dátové a externé (úroveň 1–2) s fázami 7–14, WASM najskôr po v2 |

---

## 10. Právne
Ide o inšpiráciu funkciami a rozložením, nie o kópiu. Nepoužiť ich meno, ikony ani grafiku.
Fonty Open Sans a JetBrains Mono (OFL) aj ikony Lucide (ISC) sa smú pribaliť. Binárku originálu
som nespúšťal ani nedekompiloval. Zoznam knižníc a modulov je z textových reťazcov v binárke
a z verejného webu.
