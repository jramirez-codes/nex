# Architecture

nex is a single Rust crate (`src/`, a library with the `nex` program on top) plus `nex-host`
(`nex-host/`), a small helper nex installs on ssh hosts, `egui-glass/` (its Liquid Glass), and `nex-android/` and `nex-ios/`, which
wrap the same library as the Android and iPhone apps. The terminal engine is [`alacritty_terminal`](https://crates.io/crates/alacritty_terminal);
everything on screen is drawn with [egui](https://github.com/emilk/egui) on eframe, which nex
runs on its own winit event loop (`src/platform/event_loop/winit_app.rs`).

Every module root starts with a `//!` doc saying what it does and how its files divide the work.
Read those first; this page is the map.

## Finding your way

The top-level folders:

- `src/`: nex itself, the library and the desktop program.
- `nex-host/`: the helper on ssh hosts: keeps agents running, passes their mail, runs pipelines.
- `egui-glass/`: the Liquid Glass effect, a crate of its own.
- `nex-android/`, `nex-ios/`: the phone apps around the library in `src/`.
- `assets/`, `packaging/`: fonts and icons; what makes the macOS app.
- `site/`: the website.
- `bench/`, `tools/`: benchmarks; the demo recordings and a nex-host handover script.
- `scripts/`: checks CI runs on the repository itself.

Where to start reading:

- **How the app runs:** `src/app/state.rs` (everything a window holds), then `src/app/frame.rs`
  (what happens each frame, in order).
- **A new pane:** `src/pane.rs` (`PaneKind`) and `src/app/workspace/panes/store.rs` (`Pane`),
  with `src/git_diff/` as a compact example.
- **A new nex-host command:** `nex-host/src/commands/command_line.rs` (reading the command line,
  and the help), then `nex-host/src/proto/request.rs` (what it asks the daemon) and
  `nex-host/src/daemon/serve/` (the answer).
- **A new setting:** `src/config/schema.rs` (`Config` and its defaults), then
  `src/config/load.rs` (`Config::apply`, which reads each key).

The steps for each are under [Where to start for common changes](#where-to-start-for-common-changes).
No source file reaches 600 lines and no folder holds 12 of them; `scripts/check-layout.sh`
checks it.

## Source tree

```
src/
├── main.rs           the `nex` program: hands over to lib.rs
├── lib.rs            command line, window setup (eframe / winit), the Android entry point
├── cli.rs            command-line flags
├── config/           the config: every key and its default (schema.rs), reading the file (load.rs)
├── pane.rs           what names a pane and where it goes (PaneId, PaneKind, Axis, Direction)
├── uri.rs            paths as text: file:// URIs (percent decoding, `file_path`, uri-lists,
│                     writing a path as a URI) and `tilde` (a path with `~` for home)
├── link.rs           nex's own links: reading `nex://agent/<host>/<agent-id>` (`AgentLink`)
├── jobs.rs           background jobs: `Job` (one at a time; a superseded one's result is
│                     dropped) and `Jobs` (many at once), each repainting when done
├── startup_trace.rs  `NEX_TRACE_STARTUP=1`: how long each step of starting took, to stderr
├── session/          the saved window layout (session.json): its format, saving and loading,
│                     the single-writer lock
├── app/              the application. `App` keeps its state in groups, each in the module that
│   │                 owns it: `InputState` in input/, `Chrome` in chrome/, `LaunchState` in
│   │                 launch.rs, `FrameLayout` in workspace/draw/, `Animations` in animation/,
│   │                 `AgentsState` in workspace/agents/tracking.rs
│   ├── state.rs          the `App` struct: everything a window holds
│   ├── frame.rs          the frame loop and eframe's entry points
│   ├── poll.rs           terminal output, process names and the config file, watched
│   ├── draw.rs           the window's backdrop, connect screen, bars, panes, toasts and title
│   ├── attention.rs      bells and agents that want the user, and their notifications
│   ├── closing.rs        what happens once the last tab is gone
│   ├── actions.rs        the actions and carrying them out
│   ├── reload.rs         live config reload
│   ├── restore/          saving the window into a session (snapshot.rs, autosave.rs) and
│   │                     restoring one at launch (rebuild.rs)
│   ├── connect/          the connect screen, where panes can't run local shells (Android):
│   │                     logging in (model.rs), drawing the card (view.rs), the on-screen
│   │                     keyboard's typing (keys.rs)
│   ├── launch.rs         one-shot state from the command line for the first panes
│   ├── links.rs          opening a `nex://` link the platform hands over: connect, then show
│   │                     the agent (`platform::opened_links`)
│   ├── input/            keyboard, keymap (shortcut tables per OS), mouse/, zoom, swipes, the
│   │                     press/hold timings the touch controls share (press.rs), and the
│   │                     edit menu over a touch selection (edit_menu.rs)
│   ├── chrome/           title bar, tabs/ (the tab strip), mobile sidebar, keyboard_button/,
│   │                     window edges and drops
│   ├── workspace/        opening, moving and closing panes, and the binary split tree +
│   │   │                 directional focus (layout.rs)
│   │   ├── tabs/             a tab, the set of them, Back to the previous tab (history.rs)
│   │   ├── panes/            the pane store (store.rs), pane drag, sticky panes and the
│   │   │                     places every tab shares for them (pins/, which also keeps the
│   │   │                     panes a tab has sharing a pinned one's side), note panes, running
│   │   │                     a note's code block (run_code.rs)
│   │   ├── draw/             drawing the shown tab's panes, their headers and cell metrics
│   │   └── agents/           which agents run where (tracking.rs), those nex-host keeps on a
│   │                         host or this machine (hosted.rs), starting one under another
│   │                         (spawn_sub.rs); opening Agents panes and tabs,
│   │                         showing an agent (mod.rs); carrying out what an Agents pane
│   │                         asks for, in a tab of its own or the one on screen, and where
│   │                         in that one it goes (opens.rs)
│   ├── animation/        pane motion, tab close, tab-switch transitions (transition/),
│   │                     agent panes' titles rolling over (title_roll.rs), a held header's
│   │                     long title scrolling sideways to be read (title_scroll.rs)
│   ├── ssh/              following ssh sessions (follow), uploads, the mic button, the hosts
│   │                     whose agents the Agents pane shows, and this machine's own
│   │                     nex-host daemon (hosts/), connection sharing (sharing)
│   └── tests/            whole-App tests driven through egui: harness/ (`TestApp` and its
│                         helpers), then a folder per subject: agents/, explorer/, input/,
│                         notes/, window/
├── terminal/         one terminal per pane
│   ├── mod.rs            the `Terminal`: VT state, writing, scrolling, resizing, cached shapes
│   ├── spawn.rs          starting one: a local shell, or a session on a host
│   ├── events.rs         what the PTY thread reports, handled on the UI thread
│   ├── process.rs        what runs in it and in which folder, here or over ssh
│   ├── title.rs          the pane's title
│   ├── input.rs          keyboard & mouse → xterm escape sequences
│   ├── osc7.rs           PTY wrapper that picks up OSC 7 (the shell's working directory)
│   ├── remote.rs         a pane whose shell is a nex-host session on a host nex connects
│   │                     to itself (the Android app, `--remote`)
│   ├── run/              a note's code block: when its shell may be sent it, and why not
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
│   ├── mod.rs            the pane's state, and an `Entry` of its listing
│   ├── listing.rs        reading the folder in the background, and again when it changes
│   ├── navigation.rs     opening folders, Up, Back and Forward
│   ├── selection.rs      the cursor and marked items, opening one, hidden files, list or grid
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
│   ├── mod.rs            the pane's state, and what it asks the app for
│   ├── loading.rs        reading the status and diffs in the background
│   ├── selection.rs      the selected file, filters and sections, and the keys
│   ├── git/              running git and reading what it prints: mod.rs (`run`), status.rs,
│   │                     diff.rs, emphasis.rs (word-level highlights), remote.rs (on an ssh host),
│   │                     backend.rs (GitBackend: on a remote::Machine, which picks between them)
│   ├── syntax.rs         syntax colors (syntect with bat's grammars)
│   └── view/             drawing and the mouse: the layout, toolbar, file list and diff
├── project_notes/    markdown notes per agent folder: note panes, opened from the Agents pane
│   ├── library/          each watched folder's notes, listed in the background
│   ├── store/            where a note is read and saved: this machine, or a host's nex-host
│   ├── merge/            a note changed in two places, made one (three-way, lines then words)
│   ├── pane/             the note pane (its notice row, saving as you type)
│   └── editor/           its live-preview editor: model/ (what the markdown means), input/,
│                         view/ (laying out and painting), reading/ (word by word, at a speed),
│                         find.rs (Ctrl+F), formatting.rs (bold, italic, links, ticking),
│                         moving.rs (lines up and down)
├── agents/           the Agents pane: every coding agent at a glance
│   ├── mod.rs            the pane's state and keys
│   ├── model/            which panes are agents and what they're doing (`Tracker`, tracker.rs),
│   │                     and the messages between them (`Traffic`, traffic.rs)
│   ├── local.rs          the agent CLIs (nex-host's `clis`) as they run in this machine's panes
│   ├── group/            teams, and the pane's board (board.rs): pipelines in a section of
│   │                     their own
│   ├── motion.rs         rows gliding and fading, teams opening, a followed link's flash
│   ├── notify.rs         the Agents tab's badge, and when to send a system notification
│   └── view/             drawing and the mouse
│       ├── mod.rs            the frame, orchestration
│       ├── layout.rs         where things go
│       ├── rows/             what each row shows, worked out once per change of the list
│       ├── list/             the list's painters in order, and clicks on rows
│       ├── paint/            leaf painters: cards, rows, badges, connectors, notices, titles
│       ├── state/            what the view keeps between frames: what glides
│       │                     (motion_state.rs), the floating notices and their swipes
│       │                     (notes.rs), the 12-a-second clock badges breathe on (pulse.rs),
│       │                     press and hold to scroll cut-off lines (reveal.rs), what's on
│       │                     screen (viewing.rs)
│       └── tests/            by subject; frame/ draws whole frames
├── remote/           ssh: nex's own connections, uploads, mic sharing (+ audio capture),
│                     installing and watching nex-host; ssh/ is nex's own ssh client (russh):
│                     host keys, the one-time password and device key, reconnecting (wake.rs,
│                     connect.rs, channel.rs: a command's I/O, its output bounded by a byte
│                     budget so a stuck reader holds the host back); transport.rs is the one way a script
│                     reaches a host, over `ssh` or nex's own connection, for exec.rs (shell
│                     scripts for Files and Changes panes opened from an ssh pane), host/ and
│                     mic/; pump.rs: the reader threads they share; machine.rs: Machine (here
│                     or a host) and Location for the Files and Changes panes, and LoginLatch
├── ui/               shared UI kit: theme.rs, widgets.rs (with PaneFrame and Segmented), nav.rs
│   │                 (NavKey), search_bar.rs (the search field of a terminal and a note)
│   ├── motion/           glide.rs (easing and tweens), scroll.rs (ScrollView: wheel, finger,
│   │                     fling, scrollbar), fling.rs, press and hold, touch pans
│   ├── overlays/         toasts, notices, alerts, sheet.rs (glass dialogs), edit_menu.rs (the
│   │                     glass edit menu over text on a touch screen), dropdown.rs (a glass
│   │                     dropdown menu under a button)
│   ├── surfaces/         glass.rs (the glass materials by role: pill, pane, notice, sheet,
│   │                     and a sheet's well, pick, button and action), backdrop.rs, ink
│   │                     animation, painting
│   ├── icons/            icons, file icons, the agents' app tiles (tile.rs)
│   └── mascot/           the dog
└── platform/         everything OS-specific, behind one API (see platform/mod.rs)
    ├── mod.rs            the map and the per-OS switch
    ├── types.rs          the shared types
    ├── contract.rs       pins each platform item's signature
    ├── unix.rs           POSIX pieces shared by Linux and macOS
    ├── pty.rs, drag.rs   shared pieces for PTYs and for drags
    ├── event_loop/       nex's own winit event loop driving eframe (winit_app.rs)
    ├── text/             font lookup without fontconfig (fontdb.rs: macOS, Windows), text input
    ├── files/            the desktops' Downloads folder (downloads.rs: XDG user dirs on Linux),
    │                     the state folder, pasted images, the nex-host builds in the phone
    │                     apps (bundled.rs; build.rs lists the targets)
    ├── stubs/            stand-ins for what an OS lacks: no_dnd.rs (winit handles drag and
    │                     drop), no_watch.rs (no inotify), phone.rs (Android and iOS: no local
    │                     processes, apps or window title), desktop.rs (Linux, macOS and
    │                     Windows: no soft keyboard, haptics, mic prompt or system bars)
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
                      `src/ui/surfaces/backdrop.rs` says each frame whether the wallpaper shows.
                      A glass keeps its blurred backdrop between frames while the shapes
                      under it are unchanged (backdrop/ tracks them, gl/cache.rs keeps the
                      blur; `egui_glass::invalidate` for what egui's shapes don't show), and
                      `egui_glass::restyle` lets a transition move and fade glass (restyle.rs)
nex-android/          the Android app: nex's library as NativeActivity's shared library, under
                      NexActivity (java/), which hands it new intents; build-apk.sh builds the
                      APK and adds that class (see nex-android/README.md)
nex-ios/              the iPhone app: nex's library as a static library, linked and signed by
                      a small Xcode project (see nex-ios/README.md)
nex-host/             the helper on ssh hosts (see nex-host/README.md); nex itself links only
                      its library, built without the `daemon` feature: the protocol and the
                      agent CLIs (`proto`, `clis`, `subagents`, `transcript`), project notes
                      (`notes`) and small helpers (`paths`, `util`, `sys`)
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
| `scripts/` | checks on the repository: `check-layout.sh` (file and folder sizes) |
| `tools/demo/` | scripts that film the trailer and the demo clips, and the App Store's iPhone screenshots (`appstore.py`) |

## Rules the code follows

- **Nothing outside `platform/` checks the OS.** Porting nex to another OS means adding a folder
  there that provides the same items (`platform/mod.rs` lists them, and `platform/contract.rs` pins each one's
  signature, so a backend that lacks one fails to compile on its target). Code elsewhere asks a
  platform item instead (`platform::REMOTE_PANES`, `platform::state_dir()`,
  `platform::private_file_options()`, …). The sanctioned exceptions: the crate-root entry points
  in `lib.rs` (`android_main`, `ios_main`), and eframe's `on_exit` in `app/frame.rs`, whose
  signature differs per renderer. Code using a type that exists on one OS only (`terminal/remote.rs`'s
  `RemotePane`, unix-only) keeps its `cfg(unix)` gate.
- **No `.unwrap()` outside tests** (clippy's `unwrap_used`; `clippy.toml` allows it in tests):
  handle the error, take a poisoned lock with `nex_host::util::Locked::locked()`, or `expect`
  a true invariant with the reason.
- **Panes live in the split tree** (`app/workspace/layout.rs`), keyed by `PaneId` (`pane.rs`).
  A pane is a terminal, a file explorer, a Changes pane, an Agents pane or a note pane (`pane::PaneKind`);
  `App::panes` keeps them all in one store, each as a `Pane` (`app/workspace/panes/store.rs`). Code
  that treats kinds differently matches on `Pane` (or `App::pane_kind(id)`) rather than testing
  one kind after another, so the compiler finds every place a new kind needs handling; code
  that wants one kind uses the store's typed lookups (`panes.terminal(id)`, `panes.explorer_mut(id)`, …).
- **`ui/` is stateless and shared.** Colors shared across the chrome belong in `ui/theme.rs`;
  easing curves, `smoothstep`, `Lerp` and `Tween` in `ui/motion/glide.rs`; font size limits in
  `config/`. A pane that draws its own list scrolls it with `ui::motion::scroll::ScrollView`, reads
  its keys through `ui::nav::NavKey` and shows dialogs with `ui::overlays::sheet`, so every pane scrolls,
  flings and navigates alike.
- **Background work never blocks a frame.** Git, file copies, ssh jobs and process polls run on
  threads and hand results back; the frame loop picks them up (`App::poll_background`). New
  background work goes through `jobs.rs`: `Job` for one at a time (starting another drops
  the old one's answer), `Jobs` for many at once; both wake the UI when a result is in.

## Where to start for common changes

- **A new action or shortcut:** `app/actions.rs` (the action), `app/input/keymap.rs` (the key).
- **A new pane kind:** add it to `pane::PaneKind` and as a variant of `Pane`
  (`app/workspace/panes/store.rs`), with a typed lookup on `Panes` if code needs that kind alone and
  a `PaneRequest` variant if it asks for things while painting (handled in
  `App::drain_pending`). Then follow the compiler through every `match` on `Pane` and
  `PaneKind` (drawing, labels, keys, zoom, background refresh, Escape, the session).
  Add it to `PaneKind::ALL` (`pane.rs`) too: neither the compiler nor a test notices when it's
  missing, but a saved session then can't bring the pane back.
  Open it with `App::add_pane` (`app/workspace/`), the one way a pane comes in, and read
  it back from a session in `App::restore_pane` (`session/mod.rs`, `app/restore/rebuild.rs`).
  The Changes pane (`git_diff/`) is a compact example.
- **Something on an ssh host:** the work goes in `remote/` (no UI), the buttons, dialogs and
  toasts in `app/ssh/`. nex reinstalls `nex-host` when its version differs (`remote/host/`);
  the daemon already running hands over to the new one only once none of its agents is
  running, a sleeping one included (`nex-host/src/daemon/retire.rs`, `nex-host/src/client/mod.rs`;
  sleeping is `nex-host/src/daemon/sleep/`), and until then
  `watch` marks its lines with `daemon_version` so the Agents pane says an update is pending.
- **A new agent CLI** (beside Claude Code, Codex, Pi and OpenCode): a module in
  `nex-host/src/clis/` that implements `AgentCli` (`clis/pi/` is the smallest example), listed in
  `clis::ALL`. nex,
  the daemon, `spawn`, the shim and `skill install` all ask the registry; `clis/tests.rs`
  checks what every registered CLI must do. Its app tile's color is in `ui/icons/tile.rs`.
- **A nex-host command:** a `Command` variant, its parsing and its help in
  `nex-host/src/commands/command_line.rs`, what it does in a module beside it, and its arm in
  `run` (`nex-host/src/main.rs`). If the daemon has to answer it, add a `Request` variant
  (`nex-host/src/proto/request.rs`), handled by `answer` in `nex-host/src/daemon/serve/`. Then
  raise `PROTOCOL` and say why in its doc (`nex-host/src/proto/mod.rs`), and pin the request: its
  value in `nex-host/src/proto/tests/pinned.rs`, its line in a `protocol-<n>.jsonl` for the new
  version in `nex-host/src/proto/fixtures/`. No test fails when the version stays the same. A
  daemon from before the request answers `bad request`, so the command has to cope with that.
- **A config option:** a field on `Config` with its default (`config/schema.rs`) and its key in
  `Config::apply` (`config/load.rs`), then document it in `config.example` and the README.

## Demo recordings

Everything in `site/public/demo/` is the real app, filmed and edited by the scripts in `tools/demo/`.
They need no display: nex runs in a private headless sway session with a throwaway home and "server"
(`session.py`), and gets its keys and pointer from `wayland.py`.

- `trailer.py` makes the trailer (`promo.mp4`, `promo-720.mp4` for phones, `promo.webp` for the README, `promo.jpg`, and `og.jpg`,
  the picture shown with a link to the site) in one command:
  it builds nex, films the shots in `shots.py`, synthesizes the score (`music.py`) and cuts them together.
  `--only SHOT` films one again; `--edit` only cuts. Its agents are `agents/team-agent`, which works for
  as long as a shot films it and waits for the shot's cues; the shorter clips use `agents/stub-agent`.
- `record.py` films the site's shorter clips (`scenes.py`), and `make_clips.py` cuts them.
- `appstore.py` takes the App Store screenshots, on a headless output of a Hyprland session.
- `python3 -m unittest discover -s tools/demo/tests` tests the parts that need neither a GPU nor nex.
