# Architecture

nex is a single Rust crate (`src/`, a library with the `nex` program on top) plus `nex-host`
(`nex-host/`), a small helper nex installs on ssh hosts, `egui-glass/` (its Liquid Glass), and `nex-android/` and `nex-ios/`, which
wrap the same library as the Android and iPhone apps. The terminal engine is [`alacritty_terminal`](https://crates.io/crates/alacritty_terminal);
everything on screen is drawn with [egui](https://github.com/emilk/egui) on eframe, which nex
runs on its own winit event loop (`src/platform/winit_app.rs`).

Every module root starts with a `//!` doc saying what it does and how its files divide the work.
Read those first; this page is the map.

## Source tree

```
src/
├── main.rs           the `nex` program: hands over to lib.rs
├── lib.rs            command line, window setup (eframe / winit), the Android entry point
├── cli.rs            command-line flags
├── config.rs         config parsing and reloading
├── pane.rs           what names a pane and where it goes (PaneId, PaneKind, Axis, Direction)
├── uri.rs            paths as text: file:// URIs (percent decoding, `file_path`, uri-lists,
│                     writing a path as a URI) and `tilde` (a path with `~` for home)
├── link.rs           nex's own links: reading `nex://agent/<host>/<agent-id>` (`AgentLink`)
├── jobs.rs           background jobs: `Job` (one at a time; a superseded one's result is
│                     dropped) and `Jobs` (many at once), each repainting when done
├── startup_trace.rs  `NEX_TRACE_STARTUP=1`: how long each step of starting took, to stderr
├── session/          the saved window layout (session.json): its format, saving and loading,
│                     the single-writer lock
├── app/              the application: state and frame loop (mod.rs; `App` keeps its state
│                     in groups, each in the module that owns it: `InputState` in input/,
│                     `Chrome` in chrome/, `LaunchState` in launch.rs, `FrameLayout` in
│                     workspace/draw.rs, `Animations` in animation/, `AgentsState` in
│                     workspace/agents/tracking.rs), plus
│   ├── actions.rs        the actions and carrying them out
│   ├── reload.rs         live config reload
│   ├── restore.rs        saving the window into a session and restoring one at launch
│   ├── connect/          the connect screen, where panes can't run local shells (Android):
│   │                     logging in (model.rs), drawing the card (view.rs), the on-screen
│   │                     keyboard's typing (keys.rs)
│   ├── launch.rs         one-shot state from the command line for the first panes
│   ├── links.rs          opening a `nex://` link the platform hands over: connect, then show
│   │                     the agent (`platform::opened_links`)
│   ├── input/            keyboard, keymap (shortcut tables per OS), mouse, zoom, the
│   │                     press/hold timings the touch controls share (press.rs), and the
│   │                     edit menu over a touch selection (edit_menu.rs)
│   ├── chrome/           title bar and tab strip, mobile sidebar, window edges and drops
│   ├── workspace/        tabs, splits, opening and closing panes, the pane store (panes.rs),
│   │                     the binary split tree + directional focus (layout.rs),
│   │                     drawing panes, pane drag, sticky panes, Back to the previous tab
│   │                     (history.rs), and agents/ (tracking.rs: which agents run where;
│   │                     mod.rs: opening Agents panes and tabs, jumping to an agent)
│   ├── animation/        pane motion, tab close, tab-switch transitions, sticky glide,
│   │                     agent panes' titles rolling over (title_roll.rs), a held header's
│   │                     long title scrolling sideways to be read (title_scroll.rs)
│   ├── ssh/              following ssh sessions (follow), uploads, the mic button, the hosts
│   │                     whose agents the Agents pane shows (hosts), connection sharing (sharing)
│   └── tests/            whole-App tests driven through egui
├── terminal/         one terminal per pane
│   ├── mod.rs            PTY + VT state, title and cwd
│   ├── input.rs          keyboard & mouse → xterm escape sequences
│   ├── osc7.rs           PTY wrapper that picks up OSC 7 (the shell's working directory)
│   ├── remote.rs         a pane whose shell is a nex-host session on a host nex connects
│   │                     to itself (the Android app, `--remote`)
│   ├── search.rs         scrollback search, URL and OSC 8 link detection
│   └── snapshot.rs       copy of the visible screen, taken under the lock
├── render/           drawing the terminal grid
│   ├── mod.rs            runs, colors, selection, search highlights; the pane's shapes,
│   │                     cached until what's drawn changes (`FrameKey`)
│   ├── cursor.rs         the cursor, drawn each frame over the cached shapes (a blink
│   │                     rebuilds nothing)
│   ├── moved.rs          a pane's cached shapes moved for one frame, without copying them
│   ├── glyphs.rs         glyph cache + per-pane mesh (its buffers reused between rebuilds)
│   ├── boxdraw.rs        procedural box / block / braille / Powerline glyphs, a table of
│   │                     specs; rects go into the pane's mesh
│   └── fonts.rs          font setup + embedded Nerd Font
├── file_explorer/    the explorer pane
│   ├── mod.rs            state, navigation, selection
│   ├── fs/               listing, copying, moving, path quoting; file clipboard and jobs;
│   │                     remote.rs: the same on an ssh host, as shell scripts run there;
│   │                     backend.rs: FsBackend (on a remote::Machine), which picks between
│   │                     them; error.rs: FsError, why one failed
│   ├── input/            clicks, touch gestures, drags, keys; renaming, location bar, zoom
│   ├── view/             mod.rs (scrolling, drops, the type-to-find pill), listing.rs
│   │                     (what's in the listing), items.rs (rows and tiles), glass.rs (the
│   │                     pane's glass), glide.rs (the selection's glass gliding),
│   │                     path_bar.rs (Back / Forward / Up, breadcrumbs), menu.rs (what the
│   │                     right-click menu offers), glass_menu.rs (drawing it), action_bar.rs
│   │                     (status, progress, delete dialog), properties.rs (the Properties
│   │                     dialog)
│   └── tests/            the folder fixture, unit tests and egui-driven UI tests
├── git_diff/         the Changes pane (Ctrl+G): read-only git diff viewer
│   ├── mod.rs            state, background loading, keys
│   ├── git/              running git and reading what it prints: mod.rs (`run`), status.rs,
│   │                     diff.rs, emphasis.rs (word-level highlights), remote.rs (on an ssh host),
│   │                     backend.rs (GitBackend: on a remote::Machine, which picks between them)
│   ├── syntax.rs         syntax colors (syntect with bat's grammars)
│   └── view/             drawing and the mouse: the layout, toolbar, file list and diff
├── project_notes/    markdown notes per agent folder: note panes, opened from the Agents pane
│   ├── library.rs        each watched folder's notes, listed in the background
│   └── pane.rs           the note pane (byline, saving as you type); editor/ is its live-preview editor
├── agents/           the Agents pane: every Claude Code / Codex agent at a glance
│   ├── mod.rs            the pane's state and keys
│   ├── model.rs          which panes are agents and what they're doing (Tracker)
│   ├── local.rs          the agent CLIs (nex-host's `clis`) as they run in this machine's panes
│   ├── group.rs          teams, and the pane's board: pipelines in a section of their own
│   ├── motion.rs         rows gliding and fading, teams opening, a followed link's flash
│   ├── notify.rs         the Agents tab's badge, and when to send a system notification
│   └── view/             drawing and the mouse: mod.rs (state, the frame, orchestration),
│                         list.rs (the list's painters in order: headers, team cards, the
│                         selection's glass, connectors, rows), motion_state.rs (what glides
│                         between frames), notes.rs (the floating notices and their swipes),
│                         pulse.rs (the 12-a-second clock badges breathe on), titles.rs
│                         (long titles, kept between frames), rows.rs (what each row shows, worked out once per change of the
│                         list), text.rs (the rows' words), layout.rs (where things go, the
│                         tree connectors), paint.rs (leaf painters), viewing.rs (what's on
│                         screen), reveal.rs (press and hold to scroll cut-off lines), tests/
│                         (one file per view file, shared fixtures in tests/mod.rs)
├── remote/           ssh: nex's own connections, uploads, mic sharing (+ audio capture),
│                     installing and watching nex-host; ssh/ is nex's own ssh client (russh):
│                     host keys, the one-time password and device key, reconnecting (wake.rs,
│                     connect.rs, channel.rs: a command's I/O, its output bounded by a byte
│                     budget so a stuck reader holds the host back); transport.rs is the one way a script
│                     reaches a host, over `ssh` or nex's own connection, for exec.rs (shell
│                     scripts for Files and Changes panes opened from an ssh pane), host/ and
│                     mic/; pump.rs: the reader threads they share; machine.rs: Machine (here
│                     or a host) and Location for the Files and Changes panes, and LoginLatch
├── ui/               shared UI kit: theme, glide/ink animation, painting, icons, widgets, toasts, notices;
│                     glass.rs (the glass materials by role: pill, pane, notice, sheet);
│                     for the panes that draw their own content: scroll.rs (ScrollView: wheel,
│                     finger, fling, scrollbar), nav.rs (NavKey), sheet.rs (glass dialogs),
│                     PaneFrame and Segmented in widgets.rs, fling.rs (`ui::Fling`);
│                     edit_menu.rs (the glass edit menu over terminal text on a touch screen),
│                     dropdown.rs (a glass dropdown menu under a button)
└── platform/         everything OS-specific, behind one API (see platform/mod.rs)
    ├── mod.rs            the shared types and the per-OS switch
    ├── unix.rs           POSIX pieces shared by Linux and macOS
    ├── winit_app.rs      nex's own winit event loop driving eframe
    ├── fontdb.rs         font lookup without fontconfig (macOS, Windows)
    ├── downloads.rs      the desktops' Downloads folder (XDG user dirs on Linux)
    ├── no_dnd.rs         drag and drop stub where winit handles it
    ├── no_watch.rs       folder-watch stub where there is no inotify
    ├── phone.rs          stubs shared by Android and iOS (no local processes, apps or window title)
    ├── desktop.rs        stubs shared by Linux, macOS and Windows (no soft keyboard, haptics,
    │                     mic prompt or system bars)
    ├── bundled.rs        the nex-host builds in the phone apps (build.rs lists the targets)
    ├── linux/            /proc process info, fontconfig, Wayland drag and drop, inotify,
    │                     clipboard, Open With, the FileManager1 D-Bus service
    ├── macos/            libproc process info, traffic lights, app menu, clipboard,
    │                     Open With, starting from nex.app
    ├── windows/          compiles, not supported yet
    ├── android/          app folders, stdout/stderr to logcat, no local shells (a thin
    │                     client: every pane works on an ssh host)
    └── ios/              the same thin client: full-screen window with the safe area and
                          keyboard as the content rect, UIPasteboard, haptics

egui-glass/           nex's Liquid Glass for egui: a GL glass shader ported from
                      rust-glass, with a flat fallback (see egui-glass/README.md).
                      Layered bottom to top: wallpaper, the OS's blur, pane glass
                      (`egui_glass::panel`), chrome glass (`egui_glass::paint`);
                      `src/ui/backdrop.rs` says each frame whether the wallpaper shows
                      A glass keeps its blurred backdrop between frames while the shapes
                      under it are unchanged (backdrop.rs tracks them, gl/cache.rs keeps the
                      blur; `egui_glass::invalidate` for what egui's shapes don't show), and
                      `egui_glass::restyle` lets a transition move and fade glass (restyle.rs)
nex-android/          the Android app: nex's library as NativeActivity's shared library, under
                      NexActivity (java/), which hands it new intents; build-apk.sh builds the
                      APK and adds that class (see nex-android/README.md)
nex-ios/              the iPhone app: nex's library as a static library, linked and signed by
                      a small Xcode project (see nex-ios/README.md)
nex-host/             the helper on ssh hosts (see nex-host/README.md); nex itself links only
                      its protocol and the agent CLIs (`proto`, `clis`, `subagents`, `transcript`,
                      `paths`), built without the `daemon` feature
```

Outside the Rust code:

| Path | What it is |
|---|---|
| `assets/` | fonts, icons, `.desktop` files and the D-Bus service file |
| `packaging/macos/` | `nex.app`'s `Info.plist`, icon and `make-app.sh` (used by `install.sh` and the release workflow) |
| `site/` | the website (Vite + React, prerendered), deployed by `.github/workflows/pages.yml` |
| `bench/` | latency and memory benchmarks against other terminals (see `bench/README.md`) |
| `build.rs` | for the phone apps: bundles the nex-host builds (its `TRIPLES` is the one list of them) and compiles the Android Java to a dex (skipped, with a warning, without an Android SDK) |
| `rust-toolchain.toml` | the Rust toolchain CI and the release builds use |
| `.github/workflows/` | `ci.yml` (tests, fmt, clippy on Linux, macOS, Windows, Android and iOS), `release.yml` (the release builds) |
| `tools/demo/` | scripts that record the demo GIFs, and the App Store's iPhone screenshots (`appstore.py`) |

## Rules the code follows

- **Nothing outside `platform/` checks the OS.** Porting nex to another OS means adding a folder
  there that provides the same items (`platform/mod.rs` lists them, and pins each one's
  signature, so a backend that lacks one fails to compile on its target). Code elsewhere asks a
  platform item instead (`platform::REMOTE_PANES`, `platform::state_dir()`,
  `platform::private_file_options()`, …). The sanctioned exceptions: the crate-root entry points
  in `lib.rs` (`android_main`, `ios_main`), and eframe's `on_exit` in `app/mod.rs`, whose
  signature differs per renderer. Code using a type that exists on one OS only (`terminal/remote.rs`'s
  `RemotePane`, unix-only) keeps its `cfg(unix)` gate.
- **No `.unwrap()` outside tests** (clippy's `unwrap_used`; `clippy.toml` allows it in tests):
  handle the error, take a poisoned lock with `nex_host::util::Locked::locked()`, or `expect`
  a true invariant with the reason.
- **Panes live in the split tree** (`app/workspace/layout.rs`), keyed by `PaneId` (`pane.rs`).
  A pane is a terminal, a file explorer, a Changes pane, an Agents pane or a note pane (`pane::PaneKind`);
  `App::panes` keeps them all in one store, each as a `Pane` (`app/workspace/panes.rs`). Code
  that treats kinds differently matches on `Pane` (or `App::pane_kind(id)`) rather than testing
  one kind after another, so the compiler finds every place a new kind needs handling; code
  that wants one kind uses the store's typed lookups (`panes.terminal(id)`, `panes.explorer_mut(id)`, …).
- **`ui/` is stateless and shared.** Colors shared across the chrome belong in `ui/theme.rs`;
  easing curves, `smoothstep`, `Lerp` and `Tween` in `ui/glide.rs`; font size limits in
  `config.rs`. A pane that draws its own list scrolls it with `ui::scroll::ScrollView`, reads
  its keys through `ui::nav::NavKey` and shows dialogs with `ui::sheet`, so every pane scrolls,
  flings and navigates alike.
- **Background work never blocks a frame.** Git, file copies, ssh jobs and process polls run on
  threads and hand results back; the frame loop picks them up (`App::poll_background`). New
  background work goes through `jobs.rs`: `Job` for one at a time (starting another drops
  the old one's answer), `Jobs` for many at once; both wake the UI when a result is in.

## Where to start for common changes

- **A new action or shortcut:** `app/actions.rs` (the action), `app/input/keymap.rs` (the key).
- **A new pane kind:** add it to `pane::PaneKind` and as a variant of `Pane`
  (`app/workspace/panes.rs`), with a typed lookup on `Panes` if code needs that kind alone and
  a `PaneRequest` variant if it asks for things while painting (handled in
  `App::drain_pending`). Then follow the compiler through every `match` on `Pane` and
  `PaneKind` (drawing, labels, keys, zoom, background refresh, Escape, the session).
  Open it with `App::add_pane` (`app/workspace/`), the one way a pane comes in, and read
  it back from a session in `App::restore_pane` (`session/mod.rs`, `app/restore.rs`).
  The Changes pane (`git_diff/`) is a compact example.
- **Something on an ssh host:** the work goes in `remote/` (no UI), the buttons, dialogs and
  toasts in `app/ssh/`. nex reinstalls `nex-host` when its version differs (`remote/host/`);
  the daemon already running hands over to the new one only once none of its agents is
  running, a sleeping one included (`nex-host/src/daemon/retire.rs`, `nex-host/src/client.rs`;
  sleeping is `nex-host/src/daemon/sleep/`), and until then
  `watch` marks its lines with `daemon_version` so the Agents pane says an update is pending.
- **A new agent CLI** (beside Claude Code, Codex and Pi): a module in `nex-host/src/clis/` that
  implements `AgentCli` (`clis/codex/` is the smaller example), listed in `clis::ALL`. nex,
  the daemon, `spawn`, the shim and `skill install` all ask the registry; `clis/tests.rs`
  checks what every registered CLI must do. Its app tile's color is in `ui/icons.rs`.
- **A config option:** `config.rs`, then document it in `config.example` and the README.

## Demo recordings

The GIFs in `site/public/demo/` are recordings of the real app: `tools/demo/record.py` plays the
scenes in `tools/demo/scenes.py` (Hyprland), `tools/demo/make_gifs.py` cuts them into clips, and
`tools/demo/promo.py` puts the promo clip on a backdrop (`--no-captions` makes the README's `hero.gif`).
