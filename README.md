# Tabby

A guitar tablature editor, in Rust, with a [Slint](https://slint.dev)
interface on the desktop (Linux and Windows) and a native
[Jetpack Compose](https://developer.android.com/compose) one on Android, in
the style of its sibling, [Chippy](https://github.com/singularity098/Chippy).

![Tabby on the desktop, editing a song](docs/screenshot.webp)

<img src="docs/screenshot-android.jpg" alt="Tabby on Android, the same song" width="300">

* **Opens and saves tab files**: Guitar Pro 1 and 2 (GTP), Guitar Pro 3, 4
  and 5 (GP3, GP4, GP5), Guitar Pro 6 (GPX), Guitar Pro 7 and 8 (GP), Power
  Tab 1.5 and 1.7 (PTB), TablEdit 2 and later (TEF), and MusicXML
  (MUSICXML, XML, MXL). Saves as Guitar Pro 5 and MusicXML (plain or
  compressed), and exports MIDI files and plain-text tab. Guitar Pro 1-4
  and 6-8, Power Tab and TablEdit files can't be written back in their own
  format: they are saved as Guitar Pro 5, which every Guitar Pro since
  opens. Of a Power Tab file, each staff of the guitar score and then the
  bass score becomes a track, played by the guitar first put on it; its
  chord names, rhythm slashes and directions (coda, segno) are left out. Of
  a TablEdit file, its lyrics, fingering and page layout are left out. A
  file is read as what it holds, whatever its extension says: a misnamed one (a Guitar Pro 1 file called `.gp3`, say)
  opens all the same, with a note saying what to rename it so other
  programs open it too.
* **Imports MIDI files and chiptunes as tab**: every format Chippy can find
  the notes of (NSF, SPC, VGM, GBS, HES, KSS, AY, SAP, SGC, WSR, SID, the
  PlayStation, Nintendo DS and Game Boy Advance formats, GBA ROMs, DS
  cartridges and sound archives (SDAT), tracker modules, and the DOS MIDI
  formats: Doom's MUS, XMIDI, HMP and HMI...)
  becomes a new song, each channel a track fingered on a guitar or bass, in
  bars worked out from the music, each note as loud as it was. They are *imported*, never opened: there
  is no writing changes back into a game's music, so the result is saved as
  tab. A file holding several tunes (an NSF, a VGM with a track list, a GBA
  ROM or DS cartridge) opens like a folder in the file browser, listing
  them: pick one to import it, and another to switch to it (without asking,
  unless the tab was changed).
* **Plays the original game music**: a song imported from a chiptune or
  tracker module can be heard as the game plays it (through Chippy's
  emulators), the tab through the SoundFont, or both together, with the
  cursor following either, and at any practice speed (at its own pitch).
  The original file is kept in the song when it is saved as Guitar Pro 5
  (after the end of the file, where Guitar Pro doesn't look) or compressed
  MusicXML (as extra entries in its zip), so it plays again when the file
  is opened.
* **Full editing**: notes on any string and fret, chords, rests, note values
  from whole notes to sixty-fourths, dots and double dots, tuplets, two
  voices, ties, dynamics; hammer-ons and pull-offs, legato and shift slides,
  slides in and out, bends (full, half, bend and release, pre-bend),
  vibrato, palm muting, let ring, dead and ghost notes, accents, staccato,
  natural, artificial, pinch and tapped harmonics, tremolo picking, trills,
  grace notes, strums, pick strokes, tapping, slapping and popping, fade-in
  and whammy-bar dips; bars with time signatures, tempo changes, repeats,
  alternate endings, markers, keys and swing; tracks with their instrument,
  tuning (any number of strings, retuned with the notes kept at their
  pitch), capo, volume and pan; copy, cut and paste of bars; undo and redo.
* **Standard notation and tab**, together or either alone: the notes on a
  staff (guitar on the treble clef an octave up, bass on the bass clef, drums
  on a percussion staff) with the bar's key signature, accidentals, beams,
  rests, dots, ties and tuplets, drawn from the same beats as the tab.
* **Merges tracks**, as Chippy merges a tune's channels: a melody shared
  between two chip channels becomes one track, their notes together (a note
  both play kept once), fingered afresh on the first track's instrument.
  Undo takes it apart.
* **Screen view and printing**: rows as wide as the window (the default,
  with the song's title, artist, writers and tuning over them), or the
  song on A4 or Letter pages with all that on the first page and page numbers, as
  it prints (Print opens the pages as a PDF; Save as can write the PDF).
  A bar too long for a row (a shred run of thirty-seconds) wraps onto the
  next, broken on a beat. The view, the notation shown and dark or white pages are set in
  Settings. The pages are drawn dark by default; they always print on
  white.
* **Plays it through a SoundFont** (SF2), as Chippy plays MIDI, with every
  effect heard as well as MIDI allows (bends, slides and vibrato as pitch
  bends, a note bent in a chord on its own while the others stay, hammer-ons
  softer, palm mutes and staccato shorter...). Before any
  SoundFont is chosen it plays through a small built-in one (made in code:
  a plucked-string guitar and bass, sustained and overdriven tones, a drum
  kit), which stays in the list beside the others.
* **Unsaved changes survive** a crash, a power cut, or Android closing the
  app in the background: Tabby keeps a copy of them a few seconds after each
  change (and, on Android, as the app is left), and starts with them the next
  time, still unsaved. The song's own file is never written until you save;
  saving, or choosing not to, removes the copy.
* **Practice**: play slower (down to a quarter of the speed, to learn a
  passage) or faster (to practise it at speed), at the music's own pitch;
  loop the selected bars; a metronome and a count-in; mute and solo tracks;
  the cursor follows the playing, onto the string of each beat's lowest
  note.
* **Fretboard**, as in Chippy: a guitar's neck over the tab (hidden at
  first, each time Tabby starts) with the notes of the bar playing on it,
  each named (`Bb`), the ones sounding lit and the rest of the bar's
  dimmed; stopped, it shows the cursor's bar.

## Using it

The window is laid out as Chippy's: **tracks** along the top (click one to
edit it; **M** mutes, **S** solos, **+** adds a guitar, bass, drum or
7-string track), the **edit bar** under them (the note value,
dots, tuplet, rest, voice, dynamics, Fret and String buttons, the note's and
the beat's effects, inserting and deleting beats, the bar's time signature,
tempo, key, repeats, ending, marker and swing, and inserting, adding,
clearing, deleting, copying, cutting and pasting bars: choices that exclude
each other are lists, and the bar scrolls sideways with the wheel), the
**file browser** down the left (add folders with **+**, network shares too,
typed as `smb://server/share` and opened as Chippy opens them, with the
file manager's saved logins: they get a line of their own below the local
folders, a spinner turns while one is slow to answer, and Tabby starts
without waking them, at home rather than in a share and without
reopening a song from one; Back and Forward (Alt+Left and Alt+Right,
or the mouse's side buttons) go through the folders shown; click a tab
file to open it (tap it, on a touch screen; double-click it, with *Open
with a single click* off in Settings), a MIDI file or chiptune to import it, and a zip, 7z, RAR
or tar archive to look inside it as a folder; one box under the path
searches or filters, with a button for each side by side at its left:
Search, then Filter. A click on either is in that mode at once, and a click
in the empty box searches. Filter narrows what is listed, search results
too. Search looks through
the whole of the browser folder you are in, not only below the one shown
(outside those folders, only below it). Its words may come in any order,
in the name or in the folders it is in, at least one of them in the name:
"puppets metallica" finds `Metallica/Master of Puppets/02 - Master of
Puppets.gp5`. It does not look inside archives,
which can be slow to read, unless you are inside one: then it searches that
archive. Drag its right edge to
make it wider for long names; a file opened another way (Open, Open
Recent, dropped on the window, or named on the command line) is shown
there in its folder, among the files beside it; the folders it switches between, their
order and the one it starts in (marked with a house) are set in Settings), the **track and
song** down the right (hidden and shown again by the button beside the
gear; its **Merge** list merges another track into this one), the **tab**
(or its pages) in between, and the
**transport** along the bottom (where the song is across the whole width,
clicking it moving the cursor there too; then the practice speed on the
left, clicking the speedometer for 100% again; the metronome, count-in,
stop, previous bar, play, next bar, loop, the fretboard and follow in the
middle; and
the original music or SoundFont and the volume on the right). The
settings (the SoundFont folder or a single SoundFont file, hearing notes
as they are typed, reopening the last song, the file browser's folders and
single-click opening, the theme, the view (screen or pages; staff and tab, or
either alone), dark pages, the paper, the tab's zoom, the window's zoom,
only one instance, native Wayland) slide in from
the gear in the title bar. Ctrl+wheel
over the tab zooms it (its pages fit the width at 100%). The window opens
where it was last time, as big as it was, maximised if it was, and the song
open when Tabby was closed opens again, the cursor on its bar (turned off in
Settings, under Start-up; a file named on the command line opens instead).
Only one Tabby runs at a time (a setting, on by default): starting it again,
say by opening a tab file from the file manager, hands the file to the window
already open, which comes to the front. On a Wayland desktop Tabby runs
through XWayland, where it can restore its place and file drops work; *Native
Wayland* in Settings (or `TABBY_WAYLAND=1`) asks for Wayland itself, from the next start.

Click a beat and string to put the cursor there (Shift-click selects bars;
Ctrl-click picks out notes, as does dragging a box round them, for Delete,
Alt+Up/Down, Ctrl+Up/Down, the Fret and String buttons, how loud they are
and the effects (the beat's too) to work on them all; double-click plays from
there). What is typed in a box (the text above a beat, a tempo, a marker) goes
to the beat or bar the cursor was on when the box was clicked, on Enter or a
click anywhere else; Esc leaves it as it was. While playing, the
cursor follows the music, a click moves the playing there, and a new row
that isn't wholly in view comes to the top. A repeat (the bar's **:|**
list) goes round the bars selected, or the bars of the notes picked out,
from the first to the last. A song imported, or only muted and soloed,
doesn't ask to be saved until it is edited. Typing works as in Guitar Pro:

| Keys | |
| --- | --- |
| `0`–`9` | a fret on the cursor's string (two digits typed quickly: 10–24) |
| arrows | move (Shift+Left/Right selects bars) |
| Ctrl+Up/Down, Alt+Up/Down | the note to the string above or below at the same pitch; a half step up or down |
| Backspace, Delete, Insert, R | take the note (or the notes picked out) off; take the beat out (or the notes picked out); add a rest; make the beat a rest |
| Ctrl+1–7, `+`, `-`, `.`, T | whole note … 64th; longer; shorter; dotted; triplet |
| H S B V P I X G A N L | hammer-on/pull-off, slide, bend, vibrato, palm mute, let ring, dead, ghost, accent, harmonic, tie |
| Space, `<`, `>`, M, Ctrl+L | play/pause; slower; faster; metronome; loop |
| `[`, `]` | the previous or next SoundFont |
| Page Up/Down, Ctrl+Insert, Ctrl+Enter, Ctrl+Delete | previous/next bar; insert, add, delete bars |
| Ctrl+Z/Y, Ctrl+C/X/V, Ctrl+A | undo/redo; copy, cut, paste bars; select all |
| Ctrl+N/O/I/S, Ctrl+Shift+S, Ctrl+P | new, open, import, save; save as; print |
| Ctrl+F | search: the file browser opens at its home folder, typing in its search box (on Android too, with a keyboard) |
| F11, Ctrl+plus/minus/0, Ctrl+wheel | fullscreen; zoom everything; zoom the tab |

On Android the edit bar under the tracks has two rows, each scrolling
sideways: the first puts notes in (the cursor's arrows, the fret keypad,
note values and the **Effects** menu, which holds the note's and the beat's
effects), the second edits the note, the beat, the bar and the song. Press
and hold **0–9** and a keypad shows: slide to a number and let go; a tap
keeps the keypad open for tapping numbers (two quickly: 10–24). Choices that
exclude each other are lists: tap one, or press and slide to an item and let
go. The tab pans freely in every direction (a fling glides on). Tap it to
move the cursor (and the playing, while it plays), long-press to select
bars, double-tap to play from there; with **Pick notes** on, taps pick notes
out and a drag draws a box round them. The panel button at the left of the
title bar slides the file browser in from the left, and, its arrow turned
round, slides it away again (it asks for "All files
access", as Chippy does; its folders are set in Settings; it goes into
archives too; Back and Forward go through the folders shown, and the
system's Back gesture goes back through them before closing it), and the button at the right slides Settings in from the right
(the view, the notation and dark pages are there); both cover nearly the
whole screen, the transport too, can be swiped in from their edge and
swiped away. The **Track…** button holds the track's
sound, tuning and merging, Save as writes the pages as a PDF too, opening
another song over changes asks about saving them first, and the transport
has the same seek bar, speed, centred play button, original music and
follow as the desktop's, with the fretboard button and the metronome at the
bottom left. A file holding several tunes opens in the file browser, listing
them, as on the desktop.

**SoundFonts**: Tabby plays with the SF2 files in the folder chosen in
Settings (on Linux it also looks where distributions install them, such as
`/usr/share/sounds/sf2`). On Android, Settings picks the folder too (any
folder on the device's storage, with "All files access"), or *Add one
SoundFont file* copies one into the app. Pick one from the list in the
transport. Until there are any, the built-in SoundFont plays; it stays last
in the list, to be chosen again.

Settings are kept in `~/.config/tabby/settings.json` (on Windows
`%APPDATA%\tabby\config\settings.json`, or the `tabby-settings` folder
beside `tabby.exe` in the portable zip; `TABBY_HOME` overrides both).
Unsaved changes are kept in the `recovery` folder beside it, in a numbered
folder for each Tabby running.

The command line opens or imports a file: `tabby song.gp5`,
`tabby --fullscreen` (or `--windowed`), `tabby --version`, `tabby --help`.

## Downloads

No GitHub account needed:

- [Latest release](https://github.com/singularity098/tabby/releases/latest)
- [Development build](https://github.com/singularity098/tabby/releases/tag/dev): the newest code, less tested

Once a day the desktop app looks whether there's a newer build and shows a
notice that opens its release page; turn that off, pick development builds or
check at once with Check Now in About. It never downloads or installs anything. The
Android app has no network access, so it doesn't check: look at the pages
above.

Every push builds, on the repository's Actions tab:

* `Tabby-<version>-linux-x86_64.tar.gz`: the `tabby` binary, its icon and
  desktop entry, and the tab file types it opens (needs glibc 2.35 or newer,
  ALSA and fontconfig);
* `Tabby-<version>-windows-x86_64.zip`: a portable `tabby.exe`;
* `Tabby-<version>-android-arm64.apk`: Android 8 or newer, arm64.

A passing build of main replaces the `dev` pre-release, and a `v*` tag makes a release.

**File types on Linux**: the tarball defines Guitar Pro (GTP, GP3, GP4,
GP5, GPX, GP), Power Tab (PTB), TablEdit (TEF) and MusicXML (MUSICXML, MXL, and XML files holding a score) as
file types for the desktop (`tabby.xml`, for shared-mime-info), each with an
icon (in `mimetypes/`), and Tabby's desktop entry says it opens them, so
Dolphin and other file managers open tab files in Tabby and show their
icon. [Yoink](https://github.com/singularity098/Yoink) installs and
registers them with Tabby's desktop entry; without Yoink, `./install.sh` in
the unpacked tarball installs Tabby, its entry and the file types in your
home folder (`./install.sh --uninstall` removes them). If another app is
already the default for a type (MuseScore for MusicXML, say), pick Tabby
with *Open With* or in System Settings → File Associations. Each type has
its own icon, a dark page with a colour band naming the format, in a
colour for each Guitar Pro generation (GP1 to GP6, and GP7+ for the `.gp`
files of Guitar Pro 7 and 8) and red for Power Tab; `packaging/linux/make-icons.py` draws them
into `packaging/linux/mimetypes/`. Their names start with `tabby-`
(`tabby-application-x-tef`): KDE shortens an icon name its theme lacks to a
generic one before it looks in hicolor, so an unprefixed icon never showed.
TEF files are claimed with a heavier glob than the plain `*.tef` types other
programs define (Guitar Pro under Wine, say), since TablEdit 2's files have
no header to tell them by.

## Building

```bash
sudo apt install cmake clang pkg-config libasound2-dev libxkbcommon-dev libfontconfig-dev zlib1g-dev
cargo run --release -- song.gp5
```

Chippy's crates (for importing) are fetched by Cargo from its repository,
its emulators' C and C++ built with them. The Android APK:
`android/build-apk.sh release`, with the Android SDK and NDK, cargo-ndk and
Gradle (see `.github/workflows/android.yml`). `cargo run -p tabby-core
--example demo -- demo.gp5` writes a demo song.

### Fuzzing

`fuzz/` holds [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz)
targets for the tab readers, fed made-up and broken files: `tab_read`
reads a file in every format Tabby opens, writes it back out in every
format it saves and reads that again; `tab_layout` lays out what it read.
Run them now and then, by hand (nothing runs them on a schedule):

```bash
rustup toolchain install nightly
cargo install cargo-fuzz
cd fuzz
cargo +nightly fuzz run -O tab_read corpus/tab_read seeds -- -max_total_time=1200
```

or from GitHub: Actions, *Fuzz*, *Run workflow* (pick a target and how
long; files that crash it are kept as the run's `fuzz-artifacts`). A crash
is replayed with `cargo +nightly fuzz run -O tab_read artifacts/tab_read/crash-...`.
`seeds/` is where each run starts: Tabby's test files, saved again as Guitar
Pro 5 and MusicXML.

## Layout

```
crates/
  tablature/      no audio, no UI: the tab as an editable document (bars,
                  beats, notes, effects), Guitar Pro and MusicXML read and
                  written, MIDI and text written, played as MIDI events;
                  notes in milliseconds, bars, fingering, notation (Chippy
                  uses it from here)
  tabby-core/     the editor, the tab's layout and painting, SoundFont
                  playback with practice speed, files, settings, and the
                  session both apps drive
  tabby/          the desktop app: Slint UI (ui/) and what drives it
  tabby-android/  the Android app's engine, exposed to Kotlin through UniFFI
  uniffi-bindgen/ generates tabby-android's Kotlin bindings
android/          the Android app: the Compose UI in Kotlin, and build-apk.sh
fuzz/             fuzz targets for the file readers (see Fuzzing)
packaging/        the Linux desktop entry, file types and install.sh, the
                  Windows icon and manifest
```

Importing MIDI files and chiptunes lives in Chippy, in its `chippy-tab`
crate (Chippy's engine finds the notes; this repository's `tablature`
fingers them and writes them into bars).

## Licence

Tabby's own code is under the [MIT licence](LICENSE), the `tablature` crate
included. The app as a whole (the packages, and what `cargo build` makes) is
under the GPL 3 ([licenses/GPL-3.0.txt](licenses/GPL-3.0.txt)), because it
plays chiptunes with Chippy's engine, some of whose players are under the GPL,
and uses Slint under its GPL-3.0 option. The Jost font is under the SIL Open Font
Licence (`assets/fonts/OFL.txt`).

<p align="center">
  <sub>Tabby is free software by</sub><br><br>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/lunar-magma/lunar-magma-dark.svg">
    <img src="assets/lunar-magma/lunar-magma-light.svg" alt="Lunar Magma" width="200">
  </picture>
</p>
