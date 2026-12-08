# Commander – architektúra a rozšíriteľnosť

Ako je kód rozdelený, aké pravidlá držíme, kde sa dá aplikácia rozširovať (aj pluginmi)
a čo treba zistiť pred väčšími krokmi. Plán funkcií je v [PLAN.md](PLAN.md).

---

## 1. Moduly a vrstvy (stav december 2026)

```
src/
  main.rs            composition root: štart, okno, Workspace (stav + koordinácia), listing,
                     navigácia, inline vstupy (cesta, filter, rename), toolbar, action bar, Render
  actions.rs         všetky príkazy (GPUI actions); doc komentár = text v F1
  keymap.rs          keymap.json → GPUI bindings, F1 help
  config.rs          config.json (pri chybe .bak + hlásenie, nič sa nestratí)
  theme.rs           tokeny z JSON, zoom (rem)
  fs.rs              lokálny disk: listing, metadata, triedenie, disky, malé blokujúce operácie
  tasks.rs           task engine: copy/move/delete/trash, konflikty, zrušenie (bez UI)
  task_ui.rs         úlohy v UI: spustenie, pás, detail
  panel.rs           stav panelu a tabu + vykreslenie zoznamu
  places.rs          Places a strom záložiek: dáta (testované) + popup
  dialog.rs          modálne dialógy: obsah, vzhľad, čo urobí OK
  external.rs        terminál, editor, predvolená aplikácia (všetky rozdiely platforiem)
  viewer/
    content.rs       súbor → riadky: mmap, kódovanie, dekódovanie na požiadanie (bez UI)
    highlight.rs     syntax: zabudované jazyky + používateľské .sublime-syntax
    mod.rs           viewer UI a jeho klávesy
```

Vrstvy, od najnižšej:

| Vrstva | Moduly | Pravidlo |
|---|---|---|
| Jadro (bez UI) | `fs`, `tasks`, `config`, `external`, `viewer/content`, `viewer/highlight`, dátová časť `places` a `keymap` | nepozná `Workspace` ani okno, testuje sa bez GPUI. Z GPUI smie použiť len hodnotové typy (`SharedString`, `HighlightStyle`) |
| Funkcie v UI | `panel`, `places`, `dialog`, `task_ui`, `viewer/mod` | každý modul pridá svoj `impl Workspace` blok a svoje vykreslenie, disk volá cez jadro, nikdy cez `std::fs` |
| Kompozícia | `main.rs` | drží stav, spája akcie s metódami, skladá obrazovku |

**Workspace** je zámerne jeden koordinátor (rovnaký vzor ako `Workspace` v Zede, z ktorého GPUI pochádza):
GPUI dáva jednu entitu s `Context<Self>` a rozbiť ju na viac entít by znamenalo veľa `update` volaní
a synchronizácie bez úžitku. Zodpovednosti sú preto rozdelené po moduloch (`impl Workspace` v každom),
nie po objektoch.

## 2. SOLID v praxi

- **S (jedna zodpovednosť):** modul = jedna funkcia aplikácie (viď tabuľku). Načítanie, zvýraznenie
  a kreslenie vo vieweri sú tri moduly; spúšťanie programov nie je v UI.
- **O (otvorené pre rozšírenie):** rozširuje sa pridaním dát, nie úpravou kódu, všade kde sa dá:
  nová skratka = riadok v `keymap.json`, nový jazyk = súbor v `syntaxes/`, nový terminál = riadok
  v tabuľke v `external.rs`. Pre zdroje (archívy, sieť) to príde so `Source` traitom.
- **L (zameniteľnosť):** dôležité až s traitmi. Každá implementácia `Source` musí prejsť tou istou
  sadou kontraktových testov (chyby, symlinky, neprepisovanie pri rename, zrušenie v polovici).
  Dnešné testy `tasks.rs` sú základ tejto sady.
- **I (malé rozhrania):** čítanie oddelené od zápisu (`Source` vs. `SourceWrite`), aby read-only
  formáty (rar, iso) nemuseli nič predstierať.
- **D (závislosť od abstrakcií):** panel a task engine budú závisieť od `Source`, nie od `std::fs`.
  Prvý krok je hotový: UI volá disk len cez `fs.rs`, takže výmena je na jednom mieste.

**Kedy trait:** až keď príde druhá implementácia. Trait s jednou implementáciou je len réžia navyše
a zle navrhnutý, lebo ešte nevieme, čo budú implementácie zdieľať. Výnimka: keď jeho tvar presne
poznáme vopred (`Source`, lebo poznáme zip aj SFTP).

## 3. Body rozšírenia

Total Commander má štyri druhy pluginov. Rovnaké miesta potrebujeme aj my:

| Oblasť | TC | Dnes | Ďalší krok | Fáza |
|---|---|---|---|---|
| Skratky | – | `keymap.json` (používateľ prepíše aj zruší) | akcie s parametrami (vlastné príkazy) | 7 |
| UI témy | – | `themes/dark.json`, `light.json` | editor tém, viac tém | 15 |
| Jazyky vo vieweri | (WLX) | **`syntaxes/*.sublime-syntax`** | farebné schémy `.tmTheme`, cache skompilovanej sady | 14 |
| Externé programy | usercmd | `terminal`, `editor` v config.json | vlastné príkazy `{path}`, `{marked}` | 7 |
| Zdroje súborov | WFX | len lokálny disk (`fs.rs`) | `Source` trait: `Local`, potom archívy, SFTP | 11, 13 |
| Formáty archívov | WCX | – | `ArchiveFormat` v rámci `Source`: detekcia podľa magic bytes a prípony, zabudované zip/tar/7z + externý adaptér | 11 |
| Náhľady | WLX | `viewer::Mode` (text/hex/obrázok) | `Previewer`: `score(path, head) -> u8` a obsah; zavedie sa s Markdownom | 14 |
| Stĺpce | WDX | pevné stĺpce | `Column` provider (git stav, EXIF) | 7 |
| Operácie | – | `tasks::Op` (4 druhy) | `Job` trait, keď pribudne balenie, kontrolné súčty, sync | 9–12 |

## 4. Pluginy: štyri úrovne

Od najlacnejšej a najbezpečnejšej. Každá ďalšia sa oplatí až vtedy, keď predchádzajúca nestačí.

1. **Dátové rozšírenia** (súbory v `<config>/commander/`): keymap, témy, jazyky (už funguje),
   neskôr farebné schémy, vlastné príkazy, šablóny nových súborov. Bez rizika a bez ABI, zdieľané
   s ekosystémom (Sublime/bat gramatiky).
2. **Externé programy cez jednoduchý protokol** (ako `extfs` v Midnight Commanderi): skript alebo
   binárka s príkazmi `list`, `extract`, prípadne `add`, `rm`, výstup ako JSON lines. Takto sa dajú
   pokryť exotické archívy (cez `7z`, `bsdtar`, `unrar`), náhľady (`pdftotext`, `mediainfo`)
   aj stĺpce. Plugin je samostatný proces: pád ani zaseknutie neohrozí aplikáciu, napísať sa dá
   v čomkoľvek. Vstupný bod je vždy náš trait (`ArchiveFormat`, `Previewer`), externý adaptér je
   len jedna z jeho implementácií.
3. **Zabudované moduly** (Rust traity + register, voliteľne cez cargo features): naše vlastné
   implementácie (zip, tar, 7z, SFTP, Markdown). Rýchle, typovo bezpečné, bez izolácie.
4. **Dynamické pluginy tretích strán:**
   - **WebAssembly** (wasmtime + WIT component model, alebo extism): sandbox, stabilné rozhranie,
     jedna binárka pre všetky OS. Zed takto robí svoje rozšírenia (jazyky, témy, nástroje).
     Plugin dodáva **dáta** (položky zoznamu, text, farby), nikdy nekreslí: UI ostáva naše.
   - **Natívne knižnice** (`abi_stable`, C ABI ako TC): bez sandboxu, binárka na každý OS
     a architektúru, pád pluginu zhodí aplikáciu. Neodporúčam.

**Odporúčanie:** úrovne 1 a 2 postupne s fázami 7–14, úroveň 3 pre naše vlastné implementácie,
úroveň 4 najskôr po v2 a len ak budú pluginy písať tretie strany. Rozhrania z úrovne 3
navrhovať tak, aby sa dali neskôr vystaviť cez WIT bez zmeny (len dáta, žiadne GPUI typy, chyby
ako hodnoty, nie paniky).

## 5. Čo treba zistiť

### Produktové otázky (rozhodnutie, nie výskum)
1. **Kto bude písať pluginy?** Len my, pokročilí používatelia (skripty) alebo tretie strany
   (distribúcia, podpora)? Rozhoduje medzi úrovňou 2 a 4.
2. **Ktoré archívy naozaj treba** a v akom rozsahu: zip, tar.gz/xz/zst, 7z, rar, iso, deb/rpm,
   cab? Len čítať a rozbaliť, alebo aj zapisovať dovnútra?
3. **Distribúcia pluginov:** priečinok, ktorý si používateľ naplní sám, alebo katalóg
   s inštaláciou, aktualizáciami a podpismi?
4. **Dôvera:** smie plugin čítať všetky súbory a púšťať procesy? Pri úrovni 2 áno (je to program
   používateľa), pri katalógu tretích strán to chce sandbox (WASM s povolenými priečinkami).

### Technické overenia (spike, 1–3 dni každý)
5. **`Source` API synchrónne alebo asynchrónne?** Task engine beží na vláknach a je synchrónny,
   SFTP je sieťové. Spike: listing a stream cez `russh-sftp` vo vlákne úlohy, zrušenie počas čakania
   na sieť. Výsledok rozhodne tvar traitu.
6. **Model cesty:** `Location { source, path }` s vnorením (zip v tar na SFTP). Ako ju uložiť
   do taby a záložiek v config.json, ako ju ukázať v breadcrumbe, čo robí `..` na koreni archívu.
7. **Streamovanie z archívov:** dá sa čítať jeden súbor zo solid 7z alebo rar bez rozbalenia
   celého archívu? Zmerať `sevenz-rust2` a `unrar` na 1 GB archíve (čas, pamäť).
8. **Výkon jazykov vo vieweri:** koľko trvá `SyntaxSet::into_builder().build()` so 100+ vlastnými
   gramatikami. Ak veľa, cache skompilovanej sady (`dump-create` už máme) v `~/.cache/commander/`
   podľa času zmeny priečinka.
9. **syntect, alebo tree-sitter?** Pre viewer stačí syntect. Tree-sitter (ako Zed) sa oplatí
   len pre funkcie typu „skok na funkciu“ alebo zbalenie blokov. Rozhodnúť pred fázou 14.
10. **WASM:** veľkosť binárky a čas kompilácie s `wasmtime`, extism vs. vlastné WIT rozhranie,
    ako sa plugin zruší (fuel/epoch), ako dlho trvá volanie na položku pri 100 000 položkách.
    Pozrieť si, ako to rieši Zed (`extension_api`), prevziať vzor, nie kód.
11. **Externý protokol (úroveň 2):** formát (JSON lines), chyby, kódovanie mien súborov (nie UTF-8
    na Linuxe), časový limit, zrušenie (kill procesu), Windows (bez shebangu).
12. **UI testy:** či `gpui` s `test-support` dovolí poslať akciu do `Workspace` a overiť stav
    panelu bez okna. Bez toho je refaktor UI vrstvy bez záchrannej siete.
13. **Akcie s parametrami** pre vlastné príkazy: `#[derive(Action, Deserialize)]` a načítanie
    `["commander::Run", {"cmd": "…"}]` cez náš keymap parser, a ako ich ukázať v F1.

## 6. Známe miesta na upratanie

- `tasks.rs`: pri odložených konfliktoch čaká v slučke s `sleep(50 ms)`. Pri `Source` prejsť
  na blokujúci výber z dvoch kanálov (odpoveď alebo zrušenie).
- `tasks.rs` a `viewer/content.rs` volajú `std::fs` priamo: to je správne (sú to lokálne
  implementácie), so `Source` sa stanú implementáciou `Local`.
- Navigácia (`navigate`, `history`, `go_up`, taby) je v `main.rs`. Ak `main.rs` znova narastie,
  presunie sa do `panel.rs` ako ďalší `impl Workspace` blok.
- `viewer::is_image` a `fs::Kind::Image` majú podobné zoznamy prípon zámerne: prvý hovorí, čo GPUI
  vie dekódovať, druhý len vyberá ikonu. S `Previewer`om zmizne prvý.
