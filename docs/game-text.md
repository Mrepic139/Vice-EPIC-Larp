# Game text: the game in Arabic

The `game_text` option (F10, Display, Language; the launcher's Language
page, Game text) puts the game's own text in Arabic: the story's
subtitles, the menus and the phone. It reads **Tetn_5's Arabic
localization** ([github.com/Tetn5/GTA6-Arabic](https://github.com/Tetn5/GTA6-Arabic)),
which the launcher downloads from its release into `arabic\` beside
`bin\`. Nothing of the pack is in this repository.

| Value | Text |
|---|---|
| `english` (default) | the game's own |
| `arabic` | Arabic, IBM Plex Arabic |
| `arabic-sans` | Arabic, Thmanyah Sans |
| `arabic-serif` | Arabic, Thmanyah Serif |
| `arabic-tahoma` | Arabic, Tahoma |

It is read once, at the start; game build 1.0.2.1 only. Another build, a
missing or damaged pack, or title code that is not as expected places
nothing, and the game keeps its English. The F10 row says which.

## What it does (`crates/larp-hle/src/gametext.rs`)

- The title's string lookup (title+0x375d280) returns the pack's string
  for each hash the pack has (569,068 in v0.5), whole.
- The text widget resolver (title+0xc3f49e) gets the same swap.
- The subtitle formatter (title+0x27f7a70) puts a speaker's name after the
  first Arabic line, so it stands on the right.
- The font library's chunks in `data.rpf` become the pack font's as
  DirectStorage writes them (`modules/dstorage.rs`, `font_chunk`); the
  decoded-result store keeps the title's own bytes.

The hook sites, what the title passes at each and the pack formats
(`LAR1` strings, `LAF1` font) are Tetn_5's findings; larp's code is its own.

## The download (`apps/launcher/src/ready.rs`, `Fetch::Arabic`)

Release v0.5, its zip pinned by size (19,902,596 bytes) and
SHA-256. Only `ar_strings_packed.bin`, the four `fonts\ar_font_*.bin`, the
README and `font_preview.png` (the pack's picture of its fonts, which the
Language page cuts into its font list, `apps/launcher/src/fontpreview.rs`)
are taken, each checked by SHA-256 before it is moved in. The
zip's batch file and scripts (which patch and rebuild a port's source) are
never written: larp reads the pack itself.

## Before the start (`apps/launcher/src/ready.rs`, `gametext.rs`)

The ready checks say when Arabic is picked but the pack is not in
`arabic\` (with its download), and when `bin\larp.exe` was built before
game text: such a build does not name the pack's strings file, which the
launcher looks for once per larp.exe (by its size and time).
