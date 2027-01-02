# Changelog

All notable changes to nex are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and nex uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Agents pane: Shift+click opens an agent, a sub-agent, a note or `+ New note` in the tab you're on
  instead of a new one, beside the pane you were last working in. One open in another tab moves
  over. `agents-same-tab-key` (`shift`, `ctrl`, `alt` or `none`) picks the key.
- Agents pane: the agents and pipelines of this machine's `nex-host` (a `nex-host pipe` run, and the
  agents `nex-host spawn` starts) are listed like those on ssh hosts, grouped by pipeline. Click one
  to open a tab attached to it (closing the tab leaves it running, and a restored session attaches
  again), or press Delete to stop it. Linux
  and macOS, when `~/.nex/bin/nex-host` is installed; nex never installs or starts it here.
- Notes: typing the opening ```` ``` ```` of a code block adds the closing one on the line below.
  Backspace on the opening one takes both away while the block is empty.
- OpenCode agents. The Agents pane lists them, on this machine and on ssh hosts, with what they
  say of themselves: working, needs you (a permission or a question) or idle. `nex-host spawn
  --kind opencode`, messages, pipeline stages and `nex-host skill install` work with them, and a
  restored pane goes back into its conversation. Best with OpenCode 2; OpenCode 1 doesn't report
  its status, so nex goes by its bell and output; its permission prompt shows as needs you only
  when it runs through `nex-host`, which reads its screen. On ssh hosts that already have the
  lines that start agents through `nex-host`, run `~/.nex/bin/nex-host shim install` once more to
  add `opencode`, then open a new shell.
- nex-host: Claude Code agents carry on by themselves once a usage limit resets, also when they
  were put to sleep meanwhile (which ended Claude Code's own timer for it). The daemon wakes them
  shortly after the reset, a few seconds apart, and tells each one once to continue its task. An
  agent that has moved on since, or was only idle, is left alone. While an agent is limited it
  isn't reminded to report on its task, and the wait doesn't count toward a pipeline stage's
  timeout.

### Changed

- A pinned pane stays put when you switch tabs: its side and its width (its height, along the top or
  bottom) are the same in every tab, the Agents and Files tabs too, so moving or resizing it in one
  does it in all of them, and its terminal no longer reflows on a switch. It runs along a whole side
  of the window: dropped next to one pane, it takes the nearest side, and splitting it puts the new
  pane with the tab's others. Drop another pane on its top or bottom edge (its left or right one,
  for a pinned pane along the top or bottom) and the two share that side in this tab; the other tabs
  keep the pinned pane at its full length, and it eases from one length to the other as you switch,
  its text moving with it.
  Several pinned panes keep their order in every tab, and
  equalizing the splits leaves them at their size. Where the tabs of a saved session disagree, the
  one on screen wins.
- The trailer on the website and in the README opens with the agents and the project notes, and gives
  them most of its time; changes, ssh, splits and search follow, quicker.
- Notes: a change an agent makes to a note while you type in it is merged by itself, and
  nothing is asked any more. Both changes are kept, on the same line too; where both changed
  the same words both lines stay, yours first. Your caret and undo stay yours, and closing
  the note in the middle of it merges instead of leaving a copy. A file found empty is
  looked at once more first, so a tool in the middle of writing it loses nothing.
- Agents pane: the highlight means the agent you are viewing. Folding a card, the Notes group
  or a folder with the mouse, opening a note or its menu, and opening the pane no longer
  highlight a row. The arrow keys still show where the keyboard is, until the next click or
  jump, and `Delete` acts only on a row highlighted that way; if you scrolled it out of view, the
  first `Delete` just brings it back.
- Agents pane: inside each section, the cards are sorted by the agent's type (Claude Code, Codex,
  OpenCode, Pi), then by name, not by tab number. Capital letters and symbols at the start of a
  name don't matter, and numbers count as numbers (2 before 10). Pipelines stay newest run first.

### Fixed

- Notes: the lines an agent changed by writing the `.md` file itself are highlighted too, not only
  those it changed with `nex-host note edit`, also in a note that was closed at the time. What
  you type in nex never is, but an edit you make in another editor is: nex can't tell who made it.
  A note is compared with how nex last saved or opened it, so one it has done neither with
  (or only an older nex has) is highlighted from the next change on. On an ssh host this needs the
  host's nex-host to be this version.
- Notes: when an agent moves an item, the item is highlighted where it landed, with its sub-bullets,
  and no longer the heading or the items it went past. Of two neighbours that swap places, the one
  that went up is highlighted.
- Notes: the text of a list item is level with its bullet, number or checkbox. It sat a few pixels
  too high, as all of a note's text did in its line.
- nex-host: an agent that is asleep, going to sleep or waking keeps the name its CLI gave it in
  the list, instead of going back to the one it was spawned with, and `send`, `read` and
  `recv --from` find it by that name.

## [0.21.0] - 2026-12-24

### Added

- Messages between agents show in the Agents pane: on an open card, a small glowing ball runs
  along the connector from a parent down to its child when it messages it, and up when the
  child writes back, colored by what it is (a task or note, a question, an answer or finished
  task, a report asking for changes, a failure). Between two agents under the same parent it
  runs from the sender's arm along their shared line to the receiver's. Built-in sub-agents get one as they start
  and one as they finish. nex-host's `watch` lines now say which messages were just sent (who,
  to whom and what kind, never the text); with an older nex-host on a host, its agents'
  messages aren't shown. `animations = false` turns the balls off.
- Project notes: markdown notes for the folder an agent works in, kept as plain `.md` files
  in `<folder>/.nex/notes/` (who started and last edited each one is kept beside them, in
  `index.json`, so the files stay clean markdown). A local agent's card in the Agents pane
  shows its folder's notes as a foldable **Notes** group after its other rows, placed as a
  pipeline the agent ran is (the Notes row where the run's row sits, the notes on connector
  lines as its stages): each note with who started it and its ticked checkboxes, and a last
  **New note** row. The group is part of the card's accordion: it
  shows only while the card is open, and every agent card that works in a folder has the
  expand chevron (a card that has it only for its notes starts closed). So a folder's first
  note starts there too (its Notes row says "No notes"), and a card's right-click menu has
  **New note**, which opens the card to show it. Pipelines never get one.
- Notes for agents on other machines: nex-host (protocol 5) serves a folder's notes to nex, so
  the cards of agents on an ssh host, on the desktop and on Android, show and edit that
  folder's notes, read and saved through the host in the background. A note pane that loses
  its connection keeps the text and says so. With an older nex-host on the host, its agents'
  cards simply show no notes until it's restarted.
- A note opens in a tab of its own (opening one that's already open shows the tab that has
  it, even after the note was renamed), and its pane is like any other: drag it by its
  header to another tab or split, move, split, zoom, pin or close it, and it keeps its text,
  caret and unsaved edits. It has a live-preview markdown
  editor in the style of Obsidian: markdown renders as you type, and raw syntax shows only
  where the caret is. Headings, bold, italic, inline code, links,
  lists, checkboxes (ticked with a click), quotes and code blocks; Enter continues a list and
  ends it on an empty item. It saves as you type, and note panes come back with the session.
  The page starts with the note's text (no header above it); its rendering matches Obsidian's
  live preview with the default theme (heading sizes and weights, bullets with indent guides,
  tasks that strike through when ticked, quotes, rules, inline code and code blocks), and an
  empty line is as tall as a line of text, so typing
  on it moves nothing. A code block with a language is syntax-coloured by the Changes pane's
  highlighter. `->` outside code is drawn as an arrow (→), stays `->` in the file, and shows as
  typed with the caret beside it.
- Notes draw lists, checkboxes and headings with the sizes and positions of Obsidian's live
  preview, and the text stays put when the caret comes onto a line: a heading's `#` hangs in
  the margin, a list's or task's marker shows only with the caret inside it, `**` and the like
  only for the piece of text the caret is in, and a code block's fences always have their rows.
  A heading takes its size from the first `#`. Headings and list items with something under
  them fold: click the arrow that shows beside them on hover (always, on a phone), and again,
  or the `…`, to open them.
- Tables in notes show as tables: a header with a line of dashes under it, then the rows, as on
  GitHub, with aligned columns, and bold, code and links in the cells. With the caret in it a
  table shows its markdown, whole. In a narrow pane the text wraps inside the columns, and where
  even that would be cramped (many columns, a phone) each row shows by itself, every cell under
  its column's header, so nothing is cut off or needs scrolling sideways.
- Links in notes open: Ctrl+click (Cmd+click on macOS) one, as in the terminal; on a phone, arm
  Ctrl on the keyboard button and tap it, as on a terminal's link (a plain tap places the caret).
  That goes for `[text](address)` links and for bare `https://` addresses, which are now drawn as
  links too. A link in a table's cell opens also while the table shows its markdown. A plain click
  still places the caret, links in code stay plain text, and only web (`https`, `http`) and
  `mailto` addresses open. An address written without a scheme that starts with a web host
  (`[docs](example.com)`, `www.example.com/page`) opens as `https://`; one that looks like a file
  next to the note (`plan.md`) doesn't.
- On Windows, links open without going through `cmd`, which cut an address at an `&` and ran what
  followed it.
- Zoom a note pane's text with Ctrl/Cmd `+`, `-` and `0`, or pinch on a phone, as a terminal's
  font zooms; each note pane keeps its own zoom.
- Run a note's shell commands: a code block marked `sh`, `bash`, `zsh` or `console` has a **Run**
  button left of Copy. It opens a terminal in a new tab, in the project's folder (on the note's ssh
  host, when it has one), and pastes the commands into your shell there, so output, prompts and
  history work as usual; each press opens another tab. Comments are left out, and of a `console`
  block only the commands after a `$ ` run (an output line that starts with `$ ` counts as one).
  Nothing runs unless you press the button. A block nex can't follow for certain, such as one
  with quotes nested in `$(…)`, a prompt other than `$ `, or a `!` that zsh would take from the
  history (`"Done!"`), has no Run button. The commands are sent only once the shell is
  at its prompt, in the project's folder; type in the tab first, lose the connection, or have a
  startup file go to another folder, and they are dropped with a message that says why (on a
  host, the folder is checked only when its shell reports one). It needs a shell nex knows that
  has bracketed paste (zsh, fish, bash 5.1 or later; not nu, dash or the bash that comes with
  macOS), and isn't there on Windows. As with any paste, the lines after a command that opens
  another shell (`ssh devbox`) run in your own shell once that one ends, not inside it.
- **Copy** on a note's code block is always visible, not only on hover. It and Run are Liquid
  Glass. A press on either counts once the button has been in its place, with nothing on top,
  for a moment (0.3 s), so one that slides under your finger, or that a closing menu uncovers,
  isn't pressed.
- A Reading aid for notes: select text and pick **Read** in the menu over it. The words that
  matter light up one after another where they are, the next one faintly, held longer on long
  words and at punctuation; filler words are passed over (never a "not" or a "without"), and
  markdown markers and code blocks are skipped. The note scrolls to follow, unless you've just
  scrolled it. A small glass bar has play/pause, the speed (150 to 700 words a minute,
  remembered) and close; Space plays and pauses, Left and Right go to the previous and next
  sentence, Up and Down change the speed, Escape stops, a click on a word goes on from there,
  and nothing edits the note meanwhile. On a phone the round keyboard button plays and pauses,
  and dragging it does what the arrow keys do, until the reading is closed. Folded text is
  skipped and stays folded.
- Find in a note: Ctrl+F (Cmd+F on macOS) opens the terminal's search field over the note. Every
  match is highlighted, Enter and Shift+Enter go to the next and the previous one, a match in a
  folded section opens the fold while it is the current one, and Esc closes the field with the
  match selected. On a light background the field, in terminals too, is now light.
- Formatting keys in notes (Cmd on macOS): Ctrl+B and Ctrl+I make the selection or the caret's
  word bold or italic, and take it off again, only the selected part of it when part is
  selected; Ctrl+K makes it a link; Ctrl+Enter ticks or unticks the checkboxes on the selected
  lines. A URL pasted over selected text makes that text
  a link.
- Alt+Up and Alt+Down (Option on macOS) move the line or the selected lines of a note. A list
  item takes its sub-bullets with it, and a folded line what it hides; a folded heading goes past
  whole sections.
- Delete a note from the Agents pane: click the ⋮ on its row (or right-click the row) and pick
  **Delete** from the glass menu, or press Delete on it. After you confirm, its file goes, and
  an open pane of it closes without writing it back. nex-host (protocol 6) deletes notes on an
  ssh host; an older one says it can't.
- Note folders: the Notes group shows the folders under `.nex/notes/` as rows that open and close
  with a click, one inside another as on disk, each with how many notes it holds. **Move to
  folder…** in a note's ⋮ menu moves it into one, or into a new one you type (`plans/q1` makes a
  folder in a folder); a pane that has the note open follows it. The dialog is Liquid Glass: a
  click or an arrow key picks a folder, which a glass highlight glides to, and Move or Enter moves
  the note there. A folder is removed when its last note leaves, and one with no notes isn't
  shown. `nex-host note ls`, `show`, `edit` and `rm` take a note in a folder by its path
  (`plans/alpha.md`) or a bare name; folders can share a bare name, and then `edit` and `rm`
  refuse it. nex-host (protocol 8) lists and moves them on an ssh host; an older one shows only
  the notes at the top and says it can't move them.
- See what an agent changed in a note: the lines it added or changed with `nex-host note edit`
  are highlighted, with a green bar beside them, until you've read them, which is once they have
  been on screen in the focused note for as long as reading them takes. That also goes for a note
  that was closed at the time, and for notes on an ssh host (nex-host protocol 7; with an older
  one nothing is highlighted). Your own edits never are, and the note's file isn't touched: which
  lines are unread is kept in `index.json`. `nex-host note` now knows an agent (Claude Code, Codex
  or Pi) in any terminal, and what you type yourself in a shell nex-host runs is yours. Not
  highlighted: an agent's edit of the `.md` file itself, or one it makes over its own `ssh`. A
  command you run from inside an agent (Claude Code's `!`) counts as the agent's, and so does one
  in a nex window that an agent started, or in a nex-host session of any program but a shell. When
  more than about 2000 lines change at once, moved lines aren't marked, and an older nex or
  nex-host that saves any note in a folder drops the folder's highlights. A line you take out keeps its highlight
  if it is back within ten minutes.
- `nex-host note edit NAME --base VERSION` saves only if the note is still the one that was read, so
  an agent can't wipe out what you typed meanwhile. `note show` tells an agent the version, and the
  agents' manual says to use it.
- `nex-host note new "TITLE" [--file F | -]`, `note ls`, `note show NAME`,
  `note edit NAME [--file F | -] [--append]` and `note rm NAME` let agents keep notes for the
  folder they work in, recorded under their name.

### Changed

- A new 30-second trailer, with music and captions, replaces the 10-second promo on the website
  and in the README, and the other clips are re-recorded. One script films and edits it
  (`tools/demo/trailer.py`), without a display.
- The Files pane has the Agents pane's Liquid Glass, in list and grid view. The selected item
  is marked by a piece of accent-tinted glass that glides to the next one as the selection
  moves; when several are marked, each has still glass. The right-click menu (a long press on
  a touch screen) is a glass dropdown with icons, the action bar floats over the listing as a
  glass pill with the list scrolling under it, the type-to-find pill and the path bar's
  current folder are glass, and the folder a drag would drop into lights up with an accent rim.

- The Changes pane has the same Liquid Glass. The selected file is marked by accent-tinted
  glass that glides to the next one (fainter while the keys scroll the diff), the picked
  filter (All, Changes, Staged) is glass too, and the file's header is a glass pill the diff
  scrolls under. The selected file keeps its colored change badge and line counts. The diff's
  lines stay on their plain background. `glass = false` and iOS get a flat look.

- In a pane showing an agent (local or over ssh), a mouse drag or double or triple click
  selects text and shows the edit menu without holding Shift, though the agent takes the
  mouse; a plain click still reaches it.

- A pipeline's icon is now a 3x3 grid of rounded blocks instead of three steps. While the
  pipeline runs, a bright block travels the grid in a snake (along the top row, back along
  the middle, along the bottom) with a fading trail, one lap about every 2.7 seconds. At rest
  all nine blocks are evenly dim.

- In the Agents pane, until a pipeline run an agent started has ended, that agent's status badge
  is a glossy blob that morphs like a drop of liquid, in the color of the agent's own status
  (with its check or cross when it's done or failed). The more agents are at work under it, the
  livelier it moves. With `animations = false` it's a still disc.

- A pipeline run that ends on an error (a later stage can't start, say) now says
  `✗ stopped: <why>` in its title, so the Agents pane shows it as failed instead of still
  going. This needs the new nex-host on the machine the run is on.

- In the Agents pane, an agent's age (or `Queued`) now sits at the middle of its row, level
  with a team's expand arrow, instead of on the title line; the line beside it makes room.

### Fixed

- On phones, the dim behind a dialog covers the whole screen, also behind the status bar and
  the navigation bar. It stopped at their edges and left them bright.

### Internal

- The code is grouped into smaller files and folders, each named for what's in it, and CI
  keeps it that way (`scripts/check-layout.sh`). Nothing nex does changed.

## [0.20.0] - 2026-12-20

The Agents pane is redesigned (sections, cards with status badges, pipeline progress bars,
Liquid Glass), terminal selections get a glass edit menu, and nex is faster: a quicker start,
a key's echo in the same frame, no redraws while idle, and folders listed in the background.

### Added

- `NEX_TRACE_STARTUP=1` prints how long each step of starting nex took (config, session,
  window, glass, fonts, restore, first frame painted) to stderr. Off, it costs nothing.
- A Liquid Glass edit menu over terminal selections, as iOS's edit menu draws it: icon and
  label buttons for **Copy** (puts it on the clipboard), **Paste** (on a phone, when the
  clipboard has text or an image), **Select All** (the screen and its scrollback; the menu
  stays up for Copy), **Open** (a web address in the browser, or a path in a Files pane) and
  **Search** (finds it in the scrollback), at most four at a time. On a phone it floats just
  above the selection (below it at the top of the pane) when the finger lifts, follows it as
  it scrolls and hides while a finger is down; it replaces the dark Copy | Paste callout. On
  desktop a smaller one shows after a mouse drag, double- or triple-click selection, or a
  right-click on the selection, without taking the keyboard from the terminal. A tap or click
  elsewhere, typing, Escape or Back puts it away; `Ctrl+Shift+C`/`Ctrl+Shift+V` and
  copy-on-select work as before. `selection-menu = false` turns it off.
- `accent` in the config sets the highlight color (`accent = #6ca8ff`, the default): the
  Agents pane's selection glass, Viewing and Tab N, and the accented chrome elsewhere (the
  explorer's selection and buttons, the Changes list, dialogs). It applies on reload; a value
  that isn't a color warns and keeps the default.
- Agents pane: pressing and holding a card with the mouse reveals its cut-off lines, as a
  finger's hold and a right click do.
- Agents pane: each notice at the top ("Not connected", "Update waiting") has a close (×),
  and on a phone also goes with a sideways swipe. A dismissed notice stays hidden until what
  it says changes (a host goes down again, the update text changes); the list glides up as
  it fades.

### Changed

- nex is faster and quieter. On a 5-tab, 8-pane session the window shows its first frame in
  42–102 ms (it was 210–372 ms): fonts are looked up while the window is being made, and only
  the shown tab's panes open before it; the other tabs open over the next frames, or at once
  when you show one. The session autosaves off the UI thread.
- An idle window doesn't redraw. The once-a-second redraw is gone; the process poll runs
  only while something can change (input, output, a Files or Changes pane on screen, an agent
  running). The tab strip's attention dot and the Agents tab's badge pulse three times while
  the window is focused, then rest as a still dot (a new request pulses again); running
  pipeline tiles draw 10 frames a second, and the Agents pane's breathing badges 12, none
  while the window is unfocused. Toasts and the overlay scrollbar no longer wake the window
  while they're just showing.
- Typing: a key's echo is drawn in the same frame as the key (on Wayland, a frame with input
  no longer waits for the pacer). Terminals in hidden tabs that retitle themselves (Claude
  Code's spinner) no longer wake the window several times a second.
- The terminal grid costs less to draw: a blinking cursor is drawn on top of the cached
  pane instead of rebuilding it, box-drawing and block characters go into the pane's mesh,
  and its buffers are reused from frame to frame. Scrollback search keeps its pattern and
  rescans at most every 150 ms while output streams.
- Liquid Glass reuses its blurred backdrop from frame to frame while nothing behind it has
  changed, and compiles its shaders on first use, so a window with `glass = false` never
  does.
- Files: folders are listed off the UI thread, so a big folder or a slow mount no longer
  freezes the window (a quiet "Loading…" shows after 150 ms). Watched folders aren't
  re-read every 2 s, and a change re-reads only the panes showing that folder.
- Changes: an unchanged repository costs one `git status` every 2 s (it ran five git
  commands, re-read every untracked file and reloaded the diff).
- nex-host hands an agent all its waiting messages in one round trip, and closing an ssh
  connection no longer holds the window up to 3 s while it says goodbye.
- Agents pane: a team's selection glass sits on its top row (the agent that started the
  subagents or the pipeline), not over the whole card, so it glides between a team's rows at
  one size.
- Agents pane: the notices at the top are Liquid Glass, the toasts' glass, and float over the
  list: the cards scroll underneath and show through them, and at rest the first card starts
  below the last notice. Where glass can't draw, they stay the flat translucent card. They
  share the cards' corners, padding and type sizes at every width.
- Agents pane: every status badge on a tile (working, needs you, in review, done, failed,
  idle) is one family: a disc of its color in a ring of the card's color, as big and on the
  same corner, with a check on done and an × on failed.
- The Agents pane is redesigned. Pipelines come first: each run started from a shell, and
  each agent that started runs with its runs nested under it (agent, run, stages, what they
  started), listed there only; a run never moves between sections as it goes. Then the other
  agents in Needs you, Working, Done and Idle, each section's header with its glyph in its
  color. Each agent and each pipeline is a card as
  before, its helpers first, each on a connector from its tile (`nex-host spawn` helpers, here or on an
  ssh host, and its sub-agents), then its runs at its level as before, their stages hanging off them. A card says its title once (a second line only for a task that says more), an
  asleep agent keeps its CLI's glyph dimmed, and a finished run says how it ended in words
  (`Finished · build not approved`) with a check or a red cross. A card shows the
  agent's tile with its status as a small badge on the corner, its whole title (with its
  role, as `nex-host ls` gives it) and age, its task (orange when it needs you), and its
  kind, folder or worktree and tab. Accent-tinted Liquid Glass (a translucent accent fill
  where glass can't draw) is the only highlight: the selected card, or else the one whose
  agent is in the focused pane, is under a piece that glides from card to card and opens and
  closes with its card, and an agent on screen in another pane has fainter glass of its own.
  An agent on screen also has a "Viewing" pill ("Pinned" in a pinned pane), on every tab, the
  Agents tab too. A pipeline's card shows its run as one segmented bar, a
  segment per stage grouped under its steps (`Plan ✓  Build 1 of 3 in  Merge`). Teams open
  with Space or the chevron. The header counts what needs you, what's working and what's in
  review. The status pills, capsule strip and `Build-01` tags are gone. However narrow the
  pane, every line (a title, a task, a meta line, a member's or a pipeline's) shows, cut
  short with an ellipsis, and a hold scrolls each of them into view. The selection's glass
  glides from card to card as main's highlight moved, and fades in and out; a card's fainter
  glass fades too, handing over to the gliding glass without a pop.

- The demos, promo, site preview image and App Store screenshots are re-recorded on the
  redesigned Agents pane: the pipeline's card with its segmented progress bar, the team's
  cards with the export agent waiting on you, and the selection glass gliding from card to
  card. The demo pipeline's export stage waits 5 s on its question so that shows, and
  `tools/demo/appstore.py` waits on `nex-host ls` instead of reading the old status pills.
  The website and README describe the new Agents pane, the glass edit menu, `nex://` links,
  the `accent` setting and the speed work of Refactor wave 4.

### Fixed

- Liquid Glass (the Agents pane's notices, and any glass on a tab) moves and fades with the
  tab-switch animation, glide or ink, instead of staying put at full strength while the rest
  of the tab slid.
- A tap on a list whose fling had slowed to a crawl, or whose fling was left running when
  its tab was hidden, opens what was tapped instead of only stopping the fling.
- Agents pane: the selection glass glides to an asleep agent's card when you click it (or
  press Enter on it), as it does to any other. It used to fade out on the old card while the
  tab opened for the agent attached, then appear on the new one without gliding.

## [0.19.1] - 2026-12-17

The iPhone and Mac apps catch up with Android.

### Added

- Android: `nex://agent/<host>/<agent-id>` links open nex on that agent. Tap one anywhere on
  the phone (a notification, a browser, a chat app, a home-screen widget), whether or not nex
  is running: nex connects to the host if it isn't connected yet, with the usual login prompts,
  shows the Agents pane, then the agent's pane, as tapping its card does. `<host>` is the
  machine by any of its names (`devbox`, `devbox.example.ts.net`, its hostname or an
  address; `jr@devbox` or `jr@devbox:2222` with a user or port) and `<agent-id>` the id
  `nex-host ls` prints; both may be percent-encoded. A host or agent that isn't there, or a
  link nex can't read, says so in a toast. Links need `ssh-agents` on, as it is by default.
- iPhone: `nex://agent/<host>/<agent-id>` links open nex on that agent, as on Android: tap one
  in Safari, Messages, Notes or a notification, whether or not nex is running, and it connects
  to the host if needed, shows the Agents pane, then the agent's pane. The app claims the `nex`
  scheme, and its scene delegate hands each link over (`src/platform/ios/links.rs`).
- macOS: the same links open nex.app on that agent, from a browser, a chat, a notification or
  `open nex://agent/devbox/81ed8fb6` in a shell; a link that starts nex is opened too. nex.app
  claims the `nex` scheme and takes the links as Apple Events (`src/platform/macos/links.rs`).
- iPhone: paste images into a terminal pane, as on Android and desktops. With a screenshot or
  a photo copied, paste it (Paste in the new edit callout, `Cmd+V` on a hardware keyboard, or
  the system's paste gesture): nex reads it off the clipboard as the copying app left it (PNG,
  JPEG, HEIC…), uploads it to a fresh folder under the host's `$TMPDIR` and types its path. An
  image wins over text; `ssh-upload = false` turns it off.
- iPhone: download files from the host. Long-press a file in the Files pane and pick
  **Download**: it's saved in the app's own folder, which the Files app shows under On My
  iPhone › nex, ready to open, share or move.
- Phones: a long press in a terminal shows the edit callout when the finger lifts: **Copy**
  copies what the press selected (there was no way to copy on a phone without a hardware
  keyboard), and **Paste** pastes the clipboard (an image is uploaded, as above). Text pastes
  as a paste, so shells and editors take it in one go. The connect screen's Paste callout is
  the same widget.

### Changed

- Android: build the APK with `nex-android/build-apk.sh` (`--release`, `--install`) instead of
  `cargo apk build`/`cargo apk run`. The app's activity is now a small Java class,
  `NexActivity`, which the script adds to the APK after cargo-apk builds it. A plain
  `cargo apk build` stops with an error rather than make an APK that crashes at launch.
- The explorer's toast after a download names where the file went on each device ("Saved …
  to Downloads", on iPhone "to Files › On My iPhone › nex").

## [0.19.0] - 2026-12-16

### Added

- Android: paste images into a terminal pane, as on desktops. With a screenshot or any image
  copied (from Photos, Chrome or another app), paste it from Gboard's clipboard suggestion,
  or press `Ctrl+V` / `Ctrl+Shift+V` on a hardware keyboard: nex reads it off the clipboard on
  a worker thread, keeping its bytes and format (PNG, JPEG, WebP…), sends it to a new folder
  under the host's `$TMPDIR` (or `/tmp`) over the app's own connection, and types its path so
  a program there such as Claude Code can open it. It is named after the source when the app
  gives a name, else `paste-<time>.<ext>`. An image on the clipboard wins over text, as it
  does on desktops, toasts show the upload and any failure, and `ssh-upload = false` turns it
  off. Nothing new runs on the host but `sh`, `mktemp` and `cat`, so any nex-host version
  works.

## [0.18.0] - 2026-12-16

### Added

- The wallpaper look: nex's window is see-through and your wallpaper shows behind it, blurred
  by the OS where it can, with the panes as frosted glass and the chrome as glass over them.
  `background-style = wallpaper` is the default; `background-style = solid` keeps the old
  window. `background-opacity` sets how strongly panes are tinted, and unfocused splits are
  tinted more instead of dimmed. `glass = false` keeps panes and chrome flat. The keyboard
  button, dialogs and popups have new glass of their own.

- Liquid Glass: the tab pill, toasts, the sidebar pill, the keyboard button and the dialogs of
  the Files pane and of alerts are now glass that bends and blurs what is behind it, with
  colour fringes and a bright rim. It is drawn by the new `egui-glass` crate, a port of
  [rust-glass](https://github.com/MasterKPG/rust-glass)'s shader, on Android too. The new
  `glass` setting (default `true`) turns it off; iOS keeps the flat look.

- The Files pane downloads files from an ssh host on desktops too, as it already did on
  Android: right-click a file there (or open its Properties) and pick **Download** to save it
  in your Downloads folder (on Linux the one `XDG_DOWNLOAD_DIR` names in `user-dirs.dirs`,
  else `~/Downloads`; created if missing). The menu item is now just "Download".

- Agents nex-host starts get [symdex](https://github.com/jramirez-codes/symdex), a
  code-intelligence MCP server that lives in its own repository, when `symdex` is on the `PATH`: Claude Code through `--mcp-config` with a file in `~/.nex/run`, kept
  alongside your own MCP servers, and Codex through `-c mcp_servers.symdex…` overrides.
  Nothing changes without it. The agents' manual tells them to prefer its tools to reading
  whole files, and `nex-host savings [--json]` shows its token-savings dashboard.

- nex-host puts idle Claude Code agents to sleep to save memory (each idle `claude` holds
  about 200 MB): one that has been idle, with no pane attached and nothing running in the
  background (a `run_in_background` command, a Monitor, a dev server), for
  `NEX_HOST_SLEEP_AFTER` (default 10 minutes, `0` turns it off) has its process ended, and
  is listed as `sleeping` under the same id, name and team. Attaching a pane or sending it a
  message wakes it in the same conversation (`claude --resume`, else `--continue`); `nex-host
  read` shows its last screen without waking it. Codex agents and shells never sleep. The
  Agents pane draws sleeping agents dimmed (`Asleep`), and older versions of nex see them as
  idle. A daemon with sleeping agents waits to hand over to a newer nex-host, as it does with
  running ones.
- Pipeline stages take an `env` table: environment variables for the stage's agent, on top
  of the runner's, and so for anything that agent spawns.

- [Pi](https://www.npmjs.com/package/@earendil-works/pi-coding-agent) (`pi`) is one of the agent
  CLIs nex and nex-host know: the Agents pane lists its panes, `nex-host spawn` starts it, it
  gets the nex manual as a skill, and a plain `pi` pane comes back with its conversation when
  nex restores it.

### Changed

- The demos, promo, site preview image and App Store screenshots are re-recorded on the new
  look: the window see-through over a wallpaper, with Liquid Glass (the App Store set keeps
  the iPhone's flat look). The demo pipeline runs Claude Code, Codex and Pi stages, and the
  ssh demo shows a file's Properties offering Download. The website and README describe Pi,
  the wallpaper look, desktop downloads from ssh hosts and sleeping agents.
- `tools/demo/record.py` no longer needs `ssh localhost`: its ssh scenes connect as
  `ssh devbox` to a private sshd with a throwaway home (`tools/demo/devhost.py`, shared with
  `appstore.py`), and nex runs with a throwaway home in a clean clone of `main`. Keys go in
  through `wtype`, and a wallpaper is put behind the window with `swaybg`.
  `tools/demo/appstore.py` also writes the 6.3" upload set (`6.3/`) and `source/`.
- The example `feature` pipeline builds each feature in parallel: its build agent leads,
  plans the feature, commits the code the parts share, and writes a spec per part (files,
  exact interfaces, steps, tests, commands); then it spawns one builder per part at once,
  each in a worktree of its own, merges their branches, tests the whole and opens one PR.
  The builders run `NEX_BUILDER` from the stage's `env` (Sonnet by default). Its stage
  timeout is now 2 hours.
- The example `feature` pipeline's reviewer audits each PR before merging it, instead of
  reading the diff and merging. It checks the PR against the request word for word (each
  builder now puts it in the PR), runs the build and tests on the PR merged with the base,
  checks the new tests fail without the change, waits for every CI check (it used to merge
  while checks were pending), gets a second review from `/code-review`, and posts its review
  on the PR. PRs that are large or touch dependencies, CI, release files, formats, auth or
  UI it couldn't see are approved with a `needs-human` label and left for you to merge.

- An open team card on the Agents pane draws its tree with connectors where they help and
  nowhere else, to keep a phone-narrow card's width for the rows. A pipeline an agent ran
  sits at that agent's level with no connector of its own, and everything under it hangs off
  its parent one step further in, at every depth: its stages, the agents a stage started
  (`nex-host spawn`, like a build stage's parts, or sub-agents), the ones those started, and
  a pipeline a stage ran. Sub-agents hang off the agent running them at every depth. Plain
  helpers with no pipeline above them have no connector. Connector lines run on past deeper
  rows (`│`) and go round a tile sitting on them, on whole device pixels. Rows indent up to
  five levels (three in a phone-narrow card); deeper ones line up with the deepest and keep
  their connector.

- Holding a long pane title or an Agents pane card to read it starts scrolling sooner: the
  hold takes after a third of a second (it waited out egui's 0.8 s long press before), and
  the line sets off at once instead of pausing and creeping first. It still pauses at the
  end so the end can be read.

### Fixed

- nex-host: agents no longer die when they wake from sleep after the daemon was started from
  inside a Claude Code session. The daemon passed that session's variables on to every agent,
  and `CLAUDE_CODE_CHILD_SESSION` turns off saving the conversation, so there was nothing to
  resume. Agents no longer inherit those variables, and an agent whose conversation isn't saved
  is never put to sleep.

- On the phone, a newly opened file explorer is touch-sized from its first frame. It used to
  draw at the desktop size and only grow to the phone's larger rows and bars after the first
  tap.

## [0.17.0] - 2026-11-26

### Added

- Pin several panes at once. Pinning a pane (`Ctrl+Shift+P`, or Shift + the header's ×) no
  longer unpins the one pinned before: every pinned pane follows you to every tab, each
  with its own place and size there, and glides to it on a tab switch. Unpinning or closing
  one leaves the others pinned, and all of them come back after a restart. Sessions saved
  with one pinned pane open as before.
- Agents pane: press and hold a card or an open team's helper row to read a task or folder
  that's cut off. While the finger stays down, each line too long for its card scrolls along
  to its end and back; lifting it snaps the line back, without opening the agent or
  scrolling the list. Lines that fit don't move, and a tap still opens the agent. On a
  desktop a right click does the same until the next click.
- Press and hold a pane's header to read a title too long for it: while the finger stays
  down (or the right mouse button, on desktop), the title scrolls sideways to its end and
  back, pausing at each end, and lifting snaps it back to the usual faded-out start. A title
  that fits doesn't move, and the hold doesn't pick the pane up to drag it.
- Android and iOS: open a link from a pane in the phone's browser. Double-tap the keyboard
  button to arm Ctrl, then tap the link, as Ctrl+click does on a desktop. A plain tap still
  only focuses the pane (or clicks in programs that take the mouse).
- Android: download a file from the Files pane of an ssh session to the phone. Long-press a
  file and pick "Download to phone", or tap Download in its Properties. It's saved to the
  phone's Downloads (Android 11 or newer) under its own name, or "name (2).ext" when that's
  taken, so nothing there is replaced. The action bar shows its progress, with Cancel, then
  where it went or why it failed. Desktops don't change.
- An agent pane's header title rolls over when it changes: the old words rise a few pixels
  and fade out as the new ones rise in from below, over a quarter of a second. Words both
  titles start with stay put, and the agent's spinner mark doesn't move. With `animations`
  off the new title is simply there.
- Android and iPhone: spinning the keyboard button's joystick round in a full circle, either
  way, sends Esc, once a turn, and no arrows: the joystick's arrow now waits until the finger
  has settled on it (about 0.12 s pointing one way, hardly turning), which a finger going
  round never does. A quick flick out and up again still sends one arrow, as it lifts.
- `packaging/macos/publish-dmg.sh TAG` adds the notarized DMG to a release whose macOS build
  ran without signing secrets: it rebuilds `nex.app` from the release's universal tarball,
  signs and notarizes it, and uploads the DMG, a signed app zip and an updated
  `SHA256SUMS.txt`. v0.16.0's DMG was made this way.

### Changed

- The Agents pane's notices about ssh hosts are quieter cards: a light translucent rounded
  card each, with a soft tinted dot, a short title ("Not connected", "Password needed",
  "Update waiting") and the host and detail under it, wrapping to two lines on a phone. They
  fade in and out, and the cards below glide rather than jump. A remote pane's own lines
  ("Connection to devbox lost · reconnecting…") are dim italic sentences instead of
  bracketed ones, and alerts dim the window less, with a softer shadow and icon.
- The Agents pane keeps up sooner. A host whose connection went without a word (Wi-Fi gone,
  the laptop suspended) shows "Not connected" after at most 7 s, where it took
  20–30 s on the phone and 45–60 s on desktops, waiting for ssh's keepalives: `nex-host watch`
  now says something every 2 s (a blank line when nothing changed), and nex treats three
  missed in a row as a lost connection. An agent on an ssh host changing status, title or
  folder shows in the frame its update arrives, not at the next poll up to a second later.
  This changes nex-host's protocol to 4, so hosts get the new nex-host on the next connect.
- Mobile (Android, iPhone, or `tab-bar = sidebar`): a pinned pane that has no clear side
  (it filled its tab, or sat in a corner) now joins the other tabs as a band along the
  bottom, under their panes, instead of a column on the right beside them. A pane pinned
  from a side-by-side split stays beside them. Desktops don't change.
- The file explorer's action bar is icons now (Select all, Copy, Cut, Rename, Delete, Paste /
  Move here, Cancel, Done, each named in its tooltip), and a little shorter. In a narrow pane
  the buttons shrink to fit instead of dropping off the left, and the status line makes way.

### Fixed

- Android and iPhone: double-tapping the keyboard button to arm Ctrl no longer brings the
  on-screen keyboard up (or puts it away): it only arms or disarms Ctrl. A single tap still
  opens and closes the keyboard.
- Android and iPhone: tapping the keyboard button on the Agents tab no longer also opens the
  agent whose card is under it. Its taps, drags and holds are the button's alone; the card
  still opens when tapped anywhere else.
- Android and `nex --remote`: when the only tab showed an agent that was stopped from another
  connection meanwhile, coming back to the app closed its window, and the Android app then
  wouldn't open again until it was restarted. Now a new shell on the host takes the tab's
  place; should that one end at once too, the connect screen comes back instead.
- The Agents pane's tree connectors (├, └ and the line between them) line up exactly: each
  line is one crisp column of whole pixels at every depth, its pieces meet row to row with no
  gap, step or brighter seam, and the arm meets the row's tile at its middle. At fractional
  scales (most phones, 125%/150% desktops) the top and bottom halves of a ├ used to sit up to
  half a pixel apart and blur differently.

## [0.16.0] - 2026-11-25

### Added

- Clicking a sub-agent in the Agents pane (Claude Code's or Codex's, including one under a
  pipeline stage) opens it in a terminal tab of its own, as a pipeline stage does, and
  clicking it again focuses that tab. This works from its capsule on a closed card, its row
  in an open one, and `Enter` / `Space` on its row. The tab follows the sub-agent's
  transcript live and read-only, and says "Finished" when it ends. It works for agents in
  local panes, on ssh hosts (with the new `nex-host subagent ID SUB`), and in the Android and
  iPhone apps. A host whose nex-host predates this says so in the tab.
- A team card's sub-agents now look like a pipeline's stages: each hangs off its agent by the
  same connector, over its folder, and its row gets the Viewing ring while its tab is on
  screen.
- `tools/nex-host-handover` moves agents onto a newly installed nex-host. It waits until
  every agent has been idle for a while, stops them, lets the old daemon retire, and
  relaunches each one on the new daemon resumed (`claude --resume`, `codex resume --last`),
  keeping its flags, environment and parent.
- `tools/demo/appstore.py` takes the App Store iPhone screenshots: it drives `nex --remote` at
  an iPhone's shape against a throwaway sshd and writes six captioned screenshots under
  `nex-ios/appstore/screenshots/`.

### Changed

- A running pipeline's icon in the Agents pane now ping-pongs: its highlight travels out to
  the last step and back again (about 2.2 seconds there and back), the lit line following it
  both ways, instead of jumping back to the first step each time round.
- A pipeline tile's badge in the Agents pane (the amber `!` or green tick) now sits on the
  tile's top-left corner, where a tab's attention dot sits, instead of its top-right.
- In the Agents pane, viewing one of a pipeline's or team's agents now puts the Viewing ring
  and glow on that agent's row, the same ring and glow a card gets, instead of on the
  pipeline's card. The card keeps them only while the pipeline or lead itself is on screen.
  A closed card opens when one of its agents comes into view, so the row is there to see.
- The README now installs the macOS app from the signed and notarized `nex-v*-macos.dmg`; the
  one-time quarantine step is only needed for the tarball.
- The demos, promo and site preview image are re-recorded on v0.15.0.

### Fixed

- In the Agents pane, a running pipeline's tile no longer freezes when one of its stages
  finishes: its dots keep moving while any stage works, and the pane keeps redrawing
  while any stage works or needs you.

## [0.15.0] - 2026-11-24

### Added

- A running pipeline's icon moves: a highlight travels along its three steps about every
  1.2 seconds, each dot swelling and brightening in turn as the line fills in behind it. It
  moves on its card and helper row in the Agents pane and on the tab of a pane attached to
  it, which now shows the pipeline's icon instead of ssh's. It rests as before once the
  pipeline stops working, and stays still with `animations` off.
- The Agents tab has a badge while you're on another tab: an amber dot while an agent needs
  you (a bubble counting them on the icon-only tab), or a smaller, quieter blue dot while one
  is done and you haven't looked at it. It scales and fades in and out, and hides while the
  Agents tab is shown. On the icon-only tab the bubble now counts only the agents that need
  you; done ones get the quieter dot.
- `system-notifications = true` (off by default) sends a system notification when an agent
  starts needing you and when a pipeline run finishes, once each time, and not while you're
  looking at it. Linux uses `notify-send`, macOS Notification Center through `osascript`;
  Windows, Android and iOS don't send them yet.
- On Android, the Back button and back gesture go back to the tab shown before, like a
  browser's Back: pressing it again walks further back, skipping tabs closed since, and the
  Agents (or Files) tab with the dog counts as a tab. While the search field, a menu, a
  dialog, a pane being dragged, or a Files rename or selection is open, Back closes that
  first, as Escape does. With no tab to go back to, Back does nothing, as before.

### Changed

- In an open team card on the Agents pane, a pipeline's stages hang off it by rounded
  `├` / `└` hairline connectors, and nested rows sit on a wider indent.
- In an open team card on the Agents pane, the helper or stage you're viewing is shown by a
  soft rounded accent tint behind its row, in place of the thin accent bar down its left edge.
- An open team card on the Agents pane no longer gets the "Viewing" ring and pill while only
  one of its helpers or stages is on screen: that row's tint shows it. A closed card, or one
  whose lead is on screen, is marked as before.
- On the Agents tab, an agent card's "Viewing" highlight (its ring, glow and pill, and the
  tint and eye on a pipeline helper's row) now fades in over a fifth of a second when its
  agent comes on screen and fades back out when it leaves, instead of switching on and off
  at once. Every card uses the same smooth curve, and an interrupted fade turns back from
  where it is.
- On the Agents pane, a pipeline's app tile shows how its run stands. A thin ring around the
  tile fills as its stages finish (2 of 3 done is two thirds of the way round), easing to each
  new value, and its leading end glows softly while a stage is working. A corner badge, like
  an iOS app badge, says what wants you: an amber `!` that breathes gently until you look at
  it, or a green tick that pops in on a small spring when the run is done and stays until you
  view it. A nested pipeline's row in an open team gets the same ring and badge.
- In a team's capsules and helper rows, a stage that finishes no longer swaps its dot for a
  tick at once: the dot shrinks away as the check mark draws itself in over 0.3 seconds. Helper
  rows show that tick for Done too, like the capsules.
- A Needs-you capsule's amber tint breathes slowly instead of being a flat fill.
- All of it holds still (drawn in its final state) with `animations` off, and the pane only
  redraws while something is changing, working or needing you.

### Fixed

- Jumping to an agent from its card (a click, or Enter) no longer leaves that card ringed by
  the keyboard highlight: coming back to the Agents tab, no card has a highlighted border
  until an arrow key moves the highlight again (Enter still goes to the card you last chose).
- On the Agents tab, a terminal opened beside the Agents pane (say, with Claude running over
  ssh in it) now marks its agent's card "Viewing", and only that card: the pinned pane and
  the terminal tab you go back to still don't count.
- On the Agents tab, the agents of the terminal tab you go back to no longer show the
  "Viewing" ring: that tab isn't on screen. An Agents pane split beside terminals still
  marks them as before.
- On the Agents tab, the card of the pinned (sticky) pane's agent no longer shows the
  "Viewing" ring just because that pane is pinned beside the Agents pane.
- Opening the Agents tab while an Agents pane is pinned shows that pane instead of adding a
  second Agents pane beside it.

## [0.14.1] - 2026-11-24

### Changed

- The website is redesigned: one near-black palette with a single blue, large type, and a
  real recording in a plain frame for each section in place of the drawn mock-ups (Agents
  and SSH show the new `agents` and `ssh` recorder scenes once they're recorded, the promo
  and hero until then). The header keeps four links, a GitHub icon and a Download pill.
- The website reads like a product page: a near full-screen "nex" opener whose recording grows
  in as you scroll, a sticky bar with Overview, Agents, SSH and Specs, one chapter per big
  feature (Agents, SSH, Tabs & splits, Files & Changes, Search) with its recording, a specs row,
  one Compare table with the benchmark numbers, an "Available on" chapter, and a closing
  "Get nex." with the install command. Section bands fade in and out instead of ending in an
  edge, and every recording sits on the same soft glow. The build now fails if the page shows
  anything but real recordings from `demo/`.

### Fixed

- Closing a pane on a `nex-host` host (a tab on the phone, or in a window connected to the
  host) no longer ends an agent someone started by typing `claude` or `codex` at its
  shell's prompt: the agent keeps running and stays in the Agents pane, as one opened from
  the Agents pane already did. A plain shell still ends with its pane.

## [0.14.0] - 2026-11-24

### Added

- Agents pane: the agents on screen say so. Each card whose agent is in the terminal tab
  you're on (or the one you go back to from the Agents tab, where clicking a card took you)
  has a "Viewing" pill with an eye and a soft accent ring: the one in the focused pane fully,
  with a glow, and one sharing its tab (the other half of a split) more faintly. A zoomed tab
  counts only its focused pane. In an open team a viewed helper's row has an accent rule and
  an eye; on a narrow card the pill keeps only its eye.

### Fixed

- A pane showing an agent on a `nex-host` host (reattached with `ssh … nex-host attach`, or
  in a window connected to the host) opens new tabs, the file explorer and Changes in the
  agent's directory there, not the home folder. The Files tab opens on the host
  too, for any pane on one.

## [0.13.0] - 2026-11-24

### Added

- nex-host: a `mockups` example pipeline for design ideas. Three designers take a brief in
  different directions (calm, bold, dense) at the same time, each writing a self-contained
  HTML mockup under `mockups/` (with desktop and phone screenshots when a headless browser
  is installed), and a critic ranks them and may send them back. Copy
  `nex-host/examples/mockups/pipeline.toml` to `~/.config/nex/pipelines/`.
- The Agents pane shows the sub-agents a Claude Code or Codex agent is running (Claude
  Code's Task tool, Codex's spawned threads) as a team in its card, like a pipeline's stages:
  a capsule each, with what it was asked to do, a tick for two minutes once it finishes, and a
  click jumps to its agent's pane. A pipeline stage's sub-agents sit under that stage, with a
  count on its capsule. It works over ssh too: `nex-host list --json` reports each session's
  `subagents`. Codex support reads its rollout files and is untested.
- Agents pane: a helper's row in an open team says which helper it is and what it's doing:
  a tag in a small capsule (`Build-01`: its role or pipeline stage, else its name, and its
  number; a sub-agent's is its type, `Explore-01`) and then the task from its terminal's
  title, which follows along as the agent retitles it. The folder it works in is the quiet
  line under it. The closed card's capsules say the same word (`Build`).
- Agents pane: a pipeline's card says how its run stands and what happened last, e.g.
  `Feature · 2 building · 1 in review · 3 merged` over `✓ build (PR 7) approved: …`. A
  pipeline without an `each` stage says `stage 2 of 3: review`. `nex-host pipe` puts both in
  its terminal's title, so the server needs this version's `nex-host`; with an older one the
  card is as before.
- The phone apps' connect screen (and `nex --remote`'s) shows the nex dog in its card's
  header, waking up as the screen appears. Once connected, the card becomes the first pane
  in one motion: its fields fade, it glides into the pane's place as its title turns into the
  pane's, the sidebar and tabs rise in around it, and the terminal shows through, while the dog
  slides over to the Files tile with a blep (skipped with `animations = false`).

### Changed

- Agents pane: the helpers inside a team or pipeline card are sorted by status, like the
  cards are (needs you, done, working, idle; each in the order they started), and glide to
  their new place when one changes: its row in the open list slides over the others, its
  capsule along the closed card's strip. A pipeline's steps keep their order (build before
  merge); only the agents of one step change places. They jump with `animations = false`.

### Fixed

- Updating nex now updates the nex-host daemon on ssh hosts too, not just the program on
  disk: a daemon started before the update used to keep serving the old code (new commands
  failed with `bad request`) until it happened to exit. Without agents running, the next
  `nex-host` command replaces it at once. While agents run on it, it stays up (they'd end
  with it), the Agents pane shows "nex-host update pending" for that host, and it hands over
  by itself when the last one finishes.
- Ctrl+G in a pane ssh'd into a host opens the Changes pane in the folder the remote shell is
  in, not the remote home, while a program there (Claude Code, vim, tmux) has set its own
  window title. Titles like oh-my-zsh's `user@host:~/src` count too.
- Swiping right on the first tab opens the Agents tab on touch screens, even before it has
  been opened.
- The phone apps and `nex --remote` connect to hosts whose login shell is fish or csh: the
  nex-host check and install scripts run under `sh`. A timed-out or cancelled command now
  ends on the host too.
- Linux (Wayland): pasting no longer freezes the window while the app holding the clipboard
  is slow to answer.
- The pane header's icons share one height and sit centered, and keep their colors while
  tabs glide.

## [0.12.2] - 2026-11-23

### Added

- An iPhone app, like the Android one: the phone runs only nex's window, and every pane is a
  `nex-host` session on an ssh host. `nex-ios/build-ipa.sh` builds a signed ad hoc `.ipa`, or
  an App Store one for TestFlight (see [`nex-ios/README.md`](nex-ios/README.md)).

### Fixed

- The Agents pane lists Claude Code and Codex started by typing `claude` or `codex` in a pane
  on an ssh host (every pane, when nex is connected to the host). `nex-host` now reports what
  a shell session's foreground job is (`running` in `nex-host list --json`), with Claude's
  name and status, so the pane no longer says "No agents running" while they're open.

## [0.12.1] - 2026-11-23

### Added

- `Ctrl+Shift+P` (`Cmd+Shift+P` on macOS) pins the focused pane to every tab, or unpins it,
  the same as Shift + the pane header's ×.

### Changed

- The connect screen (Android, iOS, `nex --remote`) is one card drawn like a focused
  terminal pane: the pane's header with the ssh glyph and the step's title, the fields on the
  card's own fill, and the desktop alert's buttons and recessed panels (Cancel beside "Trust
  and Connect"). It sits in the screen's safe area.

### Fixed

- macOS: closing a pane frees its terminal. Closing a terminal hangs its program up and
  waited for it to exit, but a program that left output unread can't finish exiting on
  macOS until it's read, so the wait never ended: each closed pane kept a pseudo-terminal,
  a thread and a half-exited `login`, and a long session could run out of terminals
  (`failed to spawn shell: Device not configured`). nex now reads what's left while it
  waits.

## [0.12.0] - 2026-11-23

### Added

- Touch screens: the Changes pane (its file list and its diff) and the Agents pane scroll
  with a finger too, flinging on after a quick swipe.
- Touch screens: a finger on a terminal no longer only selects text. Swipe up or down to
  scroll (through the scrollback, or as the wheel in `less`, tmux and other programs), and
  a quick swipe flings on. Swipe sideways on any pane (a terminal, Files, Changes, Agents)
  to go to the next or previous tab; the home tab comes first, and the ends don't wrap.
  Long-press to
  select a word, then drag to extend the selection. A tap focuses the pane (and clicks, in
  programs that take the mouse).
- Android: the Agents pane lists the agents on the server the app is connected to, watched
  over the app's own connection. Opening one attaches a pane to it, and closing that pane
  only detaches (the agent keeps running); stopping one goes over the same connection. A
  server with a `nex-host` from before `connect` gets this one installed.
- Android: the title-bar tabs keep one width, two and a half to the screen, and the strip
  swipes sideways (with a fling) instead of squeezing every tab in. Long-press a tab, then
  drag, to reorder it; a new or newly shown tab scrolls into view.
- Android: hold the keyboard button in a terminal to talk to Claude Code's voice mode. After
  about half a second it turns red with a mic, the phone's microphone is shared with the
  host (over the app's own connection: the shared mic works on Android now), and Space goes
  to the terminal as if held until you let go, and a moment after so the last words get
  through. Android asks for the microphone the first time. Taps, double-taps and drags keep
  their meaning.
- Android: a round glass keyboard button in the bottom-right corner of terminals and the
  Agents tab, above the on-screen keyboard while it's up. Tap it to put the keyboard away or
  bring it back. Putting the keyboard away (the button, the back gesture or its hide key)
  keeps it down, so you can read and scroll a full screen.
  - Drag the button as a joystick for the arrow keys. They repeat while you hold, faster
    the further you push. On the Agents tab it moves the selection.
  - Double-tap it to arm Ctrl for the next key (double-tap, then `c`, is `^C`). It turns
    blue with a ⌃ until the key is pressed; double-tap again to cancel.
    While Ctrl is armed, the focused pane's × is a pin, as with Shift held on a desktop:
    tap it to pin the pane to every tab.
  - Taps, arrows and Ctrl give a light haptic tick.
- Android: swipe (glide) typing on the on-screen keyboard types into the terminal. Words go
  in as you swipe, and the keyboard's corrections replace them.
  - A swiped word gets a space after it, as in other apps, so the next word you swipe
    doesn't run into it. Tapped characters don't. Tapping space after a swiped word
    doesn't add a second one.
- Files and Changes panes on ssh hosts. Ctrl+E or Ctrl+G in a terminal that's ssh'd into a
  host opens the explorer or the Changes pane in the session's folder **on that host**. This
  works for panes running `ssh` and for panes on a host the window is connected to itself
  (`--remote`, the Android app). The explorer browses, renames, creates, copies, moves and
  deletes there, and shows Properties. "Open Terminal Here" opens another session on the host.
  git runs on the host, and the Changes pane follows the focused ssh pane like a local one.
  Files can't yet be copied between the host and this machine or opened with a local app,
  and these panes aren't restored at startup.
- A **Done** section in the Agents pane: an agent that finishes while you're not looking at
  its pane moves there, in blue, instead of going straight to Idle. It becomes Idle once you
  look at its pane. The title bar shows "1 done" too.
- Agents light their tab's attention dot when they finish or start needing input, without
  ringing the bell. This works for agents over ssh with no Claude Code setup on the server.
  While nex is in the background, the dock or taskbar is flagged too.
- Syntax colors in the Changes pane: diffs are highlighted for their language (Rust, TOML,
  Python, TypeScript, shell, Markdown and the rest of bat's grammars), in colors taken from
  your terminal palette. Changed words keep their tint on top. Coloring runs in the
  background, starting with the hunks on screen: most diffs arrive fully colored, and a very
  large one shows with its first screen colored while the rest fills in from wherever you've
  scrolled to. Hunks that haven't changed keep their colors across refreshes.

- Agents on ssh hosts that keep running after their pane closes. nex installs its helper,
  `nex-host`, in `~/.nex` on hosts its panes connect to (no root; one static binary). An agent
  started there survives closing the pane, a dropped connection, or quitting nex: nex offers
  (once per host) to make `claude` and `codex` typed in its ssh panes start that way, with a
  few marked lines in the host's shell config (`ssh-agent-shim`), or start one by hand with
  `~/.nex/bin/nex-host run -- claude`. The Agents pane lists it with its host, folder and live status
  (Detached when no pane shows it). Click it to open a tab attached to it, with its screen
  redrawn where it left off; closing that tab only detaches it again ("Claude Code keeps
  running on devbox"). `Delete` stops one (after asking), and one whose program ends drops
  off the list. Hosts nex can't reach get a quiet line at the top of the pane. Hosts with
  agents are remembered across restarts. `ssh-agents = false` turns it off. See
  `nex-host/README.md`.

- An Agents pane: every Claude Code and Codex agent running in nex at a glance.
  `Ctrl+Shift+A` (`Cmd+Shift+A` on macOS) splits it off the focused pane, and the title bar's
  label (the one with the nex dog) now opens it as a tab of its own, with a live headline
  ("1 needs you") underneath. Each agent is a card with its task, folder and tab, and a status
  pill: Needs you (it rang the bell or is waiting on a prompt), Working (with a breathing dot),
  or Idle, plus how long it has been that way. Cards are grouped by status, two or three to a
  row when there's room. Click a card, or pick one with
  the arrow keys and press `Enter`, to jump to that agent's pane. Claude Code's status comes
  from its own session file; Codex's from its title, bell and output.

- A Changes pane: `Ctrl+G` (`Cmd+G` on macOS) splits a read-only `git diff` viewer off the
  focused pane, and `Ctrl+G` again closes it. Changed files sit in a sidebar (Staged and
  Changes sections, with status badges and line counts, filtered by a segmented control) and
  the selected file's diff shows as rounded hunk cards with line numbers, the enclosing
  function and word-level highlights. It follows the focused pane's repository, refreshes
  while on screen, keeps its zoom, and comes back with the session.
- A sticky pane that follows you to every tab, the Files tab included. Hold Shift over a pane
  header and its × turns into a pin; click it to pin the pane. Each tab keeps its own place and
  size for it (it starts on the side it was pinned from), and on a tab switch it glides to its
  new spot instead of leaving with the old tab. On the pinned pane the × slot is the pin: click
  it to unpin, or hold Shift to get the × back and close it. It stays pinned across restarts.
- nex brings back the last window when it starts: every tab, its splits and their sizes, each
  pane's folder and zoom, which pane and tab were focused, and the Files tab. Terminals start a
  fresh shell in their folder (ssh panes come back as local shells; a folder that is gone opens
  home). Closing every tab starts the next launch fresh. Only a plain `nex` restores, not `-e`,
  a folder, `--working-directory`, `--explorer`, a new window, or a second nex while one is
  running. Turn it off with
  `restore-session = false`.
- A restored pane runs again what it was running when nex quit (`npm run dev`, `ssh host`,
  anything in the foreground), typed into its fresh shell so quitting it leaves you at the
  prompt. Claude Code comes back on the same conversation with `claude --resume`; its prompt
  and `-p` are dropped so the first message isn't sent again. Not on Windows yet.
- nex can answer other apps' "Show in Folder" (Firefox, Chromium, VS Code and anything else that
  calls D-Bus `org.freedesktop.FileManager1`). It opens the file's folder on the Files tab with
  the file selected, showing hidden files if the file is one. Opt in with
  `NEX_FILE_MANAGER=1 ./install.sh` (see the README's "Can nex be my file manager?").
- `--select=PATH` opens the Files tab in PATH's folder with PATH selected.
- A pulsing dot on the top-left corner of a tab's icon when a program in it rings the bell or sends a
  desktop notification (OSC 9, OSC 99 or OSC 777) and you aren't looking at it, such as Claude
  Code waiting for permission. It clears when you switch to that pane. When nex is in the
  background, the dock or taskbar is flagged as well. Claude Code needs
  `preferredNotifChannel` set to `terminal_bell` (or `iterm2`) to send one.
  `tab-attention-color = #rrggbb` sets the dot's color (yellow, palette 3, by default).
- More ways to move a pane by dragging its header. Drop it on the edge of another pane to
  put it on that side, which turns side-by-side panes into stacked ones and back. Dropping
  it on the middle of another pane still swaps them. While you drag, the other panes slide
  to show where everything will land. Drop it on the empty part of the title bar (or the
  mobile sidebar) to give it a tab of its own. Hold it over another tab for half a second
  and that tab opens so you can place it there, or let go on the tab to put it beside that
  tab's focused pane. A tab whose last pane moves away closes, but the pane keeps running.
  Esc cancels and goes back to the tab you started in.

### Changed

- `nex-host pipe` from an agent: the pipeline shows under the agent that asked for it, so
  asking for several features is one card in the Agents pane, the agent with its
  pipeline's stages as steps (`feature: build, build-2 → merge`). Builders of the same
  stage sit side by side, the next stage after a step line. The run outlives the agent
  that asked, as before.
- Agents pane: a closed team card is a cell of the grid, as wide as the other cards, with
  teams on rows of their own ahead of the single cards; opened, it spans the row for its
  list. On a desktop-width pane teams no longer stretch into full-width bars.
- Android: title-bar tabs no longer show a close (×) button, which a tap set off as a hover;
  the title fills the tab. Close a tab from its pane header's × (closing its last pane closes
  the tab).
- Android: switching tabs slides the way the swipe goes: the next tab comes in from the
  right and the old one leaves to the left (the previous tab, the reverse). Desktops and the
  sidebar keep their direction.
- Agents pane: each card and helper row shows the folder its agent works in (`nex`, or a
  worktree's own folder) instead of the host it runs on, so you can see which checkout each
  is in. The cards are calmer too: the title and folder sit together beside the tile, with a
  quieter status pill and a softer shadow.
- The `mobile` setting is now `tab-bar = top | sidebar`: `mobile = true` is `tab-bar = sidebar`.
  `mobile` is still read, so existing configs keep working.

- When the Agents pane can't see a host's agents because it wants a password, nex offers to
  share the ssh connection (once a run), so it reuses the login typed into the pane. If sharing
  is on but that pane logged in before it was, the note says to log out and ssh back in.

- nex's own connections to an ssh host (the Agents watch, installing `nex-host`, uploads,
  the shared mic, stopping an agent) share one ssh connection per host, so only the first one
  logs in; each one after it starts in about one round trip. It is the pane's own shared
  connection where there is one, otherwise one nex keeps up until two minutes after its last
  use. A host whose `nex-host` is up to date is watched in one connection, not two.
  `nex-host` travels gzipped (1.2 MB down to about 540 KB), and uploads of text and source
  folders are gzipped on the way. Screenshots and other already-compressed files go as they are.

- The title bar's directory label opens the Agents tab instead of the Files tab. `nex
  --explorer`, a folder argument and the file-manager service still open Files, and `Ctrl+E`
  still splits an explorer off any pane.
- The file explorer's list / grid toggle moves to `Ctrl+Shift+G` (`Cmd+Shift+G`), since
  `Ctrl+G` now opens Changes. `Ctrl+G` no longer reaches the shell as `^G`.
- Dropping a dragged pane header on the title bar now opens it in a new tab instead of
  cancelling the drag.
- The Files tab's icon is now the nex dog instead of a monitor. It wakes up when nex starts,
  sticks its tongue out with a head wiggle each time you switch to Files, and is dimmed
  while another tab is showing. With `animations = false` it stays still.

### Fixed

- nex-host: a message an agent sends the moment it starts is from that agent. It could
  be taken for one from someone at a shell (`user`), so a merger never heard which builder
  opened which PR, when the agent ran before nex-host had it on its list.
- Android: the pane header's pin (Ctrl armed with the keyboard button) is the same pin as
  desktop's Shift pin: the same glyph, always from the built-in font, at the same size. The
  button stays finger-sized.
- `nex-host pipe`: two features joining a run in the same second no longer end it. Their
  worktrees got the same branch name, the second failed to start, and the run stopped, so
  nothing reviewed or merged the PRs its builders went on to open. Worktrees made in the
  same second now get `-2`, `-3`…, and a joined feature that can't start is reported to
  whoever sent it while the run goes on.
- The feature pipeline example deletes a merged PR's branch on GitHub with `git push
  --delete`; `gh pr merge --delete-branch` stopped at the local branch, which the builder's
  worktree still has checked out.
- Toasts fit narrow screens: a message wider than the window (a phone held upright) wraps
  onto more lines instead of running off the sides, and a very long one stops at a few
  lines, ending in "…".
- Agents pane: clicking a team's or pipeline's dropdown arrow opens and closes its list of
  agents (it used to jump to the lead instead, and an open list couldn't be closed with the
  mouse). A card lifted off the grid also takes clicks where it's drawn.
- Agent teams: a pipeline's `each` stage reviews every report from the stages before it,
  not just each one's first. A re-report after `--verdict changes` and any later PR from a
  build agent get in line too, and one reviewer agent takes them one at a time. A
  reviewer can now have `worktree = true` to check each PR out in a worktree of its own.
- Agent teams: running `nex-host pipe NAME TASK` again from the same repository joins the
  run that's going when it ends in an `each` stage. Before, each call made a run of its
  own, so the Agents pane and `nex-host ls` showed one pipeline group per feature. Now one
  run is one group, with every builder and the one reviewer under it. The run stays up for
  more until you press Enter in it.
- Agent teams: a pipeline stage with `worktree = true` no longer quits on start. Claude Code
  asks whether to trust each new worktree, and nex-host typed the stage's task (or its
  reminder to report) into that question, answering "No, exit". An agent showing one of
  Claude Code's prompts (trusting the folder, a new MCP server, a tool's permission) now
  counts as needing you: messages wait for it, it isn't reminded, and the Agents pane says
  "Needs you" instead of Idle.
- Android: panes come back within seconds after the phone sleeps. Waking checks the app's
  connections and reconnects the ones the sleep killed, instead of waiting up to a minute
  for keepalives to give up. Retries right after a wake come every second instead of backing
  off to ten. A server whose name doesn't resolve yet (a VPN's DNS, such as Tailscale's,
  comes back last) is reached at the address it last had. A pane no longer closes when its
  connection drops at the wrong moment.
- Restoring the session reattaches panes that showed an agent on an ssh host. A tab opened
  from the Agents pane came back as an empty local shell, and an ssh pane running `claude`
  through the shim came back logged in but with the agent left detached.

- A crash in one agent on an ssh host no longer takes down the others. `nex-host` kept going
  only until another agent or pane touched the shared agent list, then stopped too, ending
  every agent on the host.
- Android: Ctrl armed with the keyboard button now works like a held Ctrl for nex's own
  shortcuts. Ctrl then `e` opens the file explorer and Ctrl then `g` the Changes pane, as
  Ctrl+E and Ctrl+G do on a desktop; keys with no shortcut still reach the program as
  control characters.

## [0.11.0] - 2026-11-17

### Added

- Share your microphone with an SSH session (experimental). The mic button in an `ssh`
  pane's header, or `Ctrl+Shift+M` (`Cmd+Shift+M` on macOS), makes this machine's mic the
  host's default microphone, so programs there that record can hear you. That includes
  Claude Code's voice mode. The local mic only records while a program on the host is
  recording, and the button turns red while it does. Nothing is installed on the host. On
  hosts running PipeWire the mic is a source there ("Microphone (shared by nex)"), made the
  default while shared. Other Linux hosts with `libasound2` get a block in `~/.asoundrc`,
  removed when sharing stops. `ssh-mic = auto` shares with every `ssh` pane, and
  `ssh-mic = off` hides the button.

## [0.10.1] - 2026-11-17

### Fixed

- On macOS the menu bar now names the app "Nex". It could show "NSMenuItem" instead, and the
  app menu's About, Hide and Quit entries said "nex".

### Changed

- The README and website now cover the SSH features from 0.10.0 in their own section: splits
  and tabs that follow `ssh` sessions, file and image uploads, and connection sharing.

## [0.10.0] - 2026-11-17

### Added

- Files and images reach SSH sessions. Dropping files onto a pane running `ssh`, or pasting
  a copied image or copied files there (Ctrl+V or Ctrl+Shift+V; Cmd+V on macOS), copies
  them to a new folder under the remote host's `$TMPDIR` (or `/tmp`) and types the remote
  paths, so a program on the other end, such as Claude Code, can open them. The upload runs
  over a second `ssh` with the pane's own options and `BatchMode`, so it can't type a
  password. When a host asks for one, nex offers to turn on connection sharing: a short block
  at the end of `~/.ssh/config`, matching only ssh run inside nex, that makes each session a
  `ControlMaster` the upload can ride on. Reconnect once and later uploads reuse the login
  typed into the pane. Hosts reached with keys or an agent need nothing. If an upload can't
  log in, the local paths are typed instead. Turn it off with `ssh-upload = false`.
- Splits and new tabs follow SSH sessions. Splitting a pane running `ssh`, or opening a new
  tab from it, opens another session on the same host, in the same remote folder. Typing
  `exit` there drops to a local shell, as in the original pane. With connection sharing on,
  the new session reuses the pane's login. When it's off and the host would ask for a password
  again, nex offers to turn it on first. The remote folder comes from the remote shell's
  OSC 7 report (fish sends one; see the README for bash and zsh), or from a `user@host: dir`
  window title such as Debian and Ubuntu's bash sets. Otherwise the session opens in the
  remote home. Turn it off with `ssh-follow = false`.
- nex can be your file manager. `nex --explorer` opens on the Files tab, and a folder argument
  (`nex ~/Downloads`, or a `file://` URI) opens the Files tab in that folder. A new hidden
  `nex-files.desktop` entry handles `inode/directory`, so
  `xdg-mime default nex-files.desktop inode/directory` makes folders open in nex.
- `explorer-view = list | grid` picks the layout file explorers open in.

### Fixed

- Ctrl+V with an image (and no text) on the clipboard now reaches the program as `^V`, so
  Claude Code can paste the image itself. Before, nex swallowed the key.
- An image dragged in from a browser (Firefox, Chromium) onto a pane now drops. nex saves it
  to a temp file and types that path, so Claude Code picks it up as an image. Dropped on an
  explorer, it lands in that folder. Before, the drop did nothing on Wayland: the drag's only
  URI was the image's web address, not a file.
- nex could crash as it quit on Wayland: the drag and drop thread kept reading the
  display's connection while it was being closed. The thread now stops first.

## [0.9.1] - 2026-11-16

### Changed

- The glide tab switch now moves the panes the same way the glass pill moves, so the old tab
  glides out ahead of the pill and the new one follows it in, instead of going against it.

## [0.9.0] - 2026-11-16

### Added

- Switching tabs animates. By default the old tab glides out toward the side it is leaving
  as the new one glides in. `tab-animation = ink` makes the new tab soak through the old one
  like ink instead, from a drop under the tab you picked, and `tab-animation = none` switches
  instantly. `animations = false` still turns every animation off.
- Closing a tab animates. The active tab's glass pill folds into its × and grows back out
  onto the tab now showing; a background tab shrinks into its × and fades. The tabs beside
  it slide over to fill the space.
- Zooming a pane scales its card and text between its slot and the whole tab, with the other
  panes fading out and back in under it. Equalizing splits eases the panes into place.

## [0.8.2] - 2026-11-16

### Changed

- nex uses much less memory at idle. On macOS its resident memory drops from about 480 MB to
  about 60 MB: font lookup now maps font files instead of reading every system font into
  memory.
- egui's glyph atlas is capped at 4096 px wide instead of the GPU's maximum (16384 px), which
  saves a few MB in memory and on the GPU.
- Memory freed during startup and after a font change is given back to the system (on Linux,
  glibc also keeps fewer per-thread heaps).

### Added

- `bench/mem.sh` shows where nex's idle memory goes on Linux: heap, GL driver, the binary
  and fonts.

## [0.8.1] - 2026-11-16

### Fixed

- On macOS, the window buttons (traffic lights) no longer flicker up for a frame when the
  terminal's title changes.
- On macOS, tab tiles and pane header icons follow the program running in the pane again
  (Claude Code, yazi, and the rest). Shells start through `login`, which runs as root, and
  nex couldn't look past it, so every pane kept its shell icon.
- On macOS, Claude Code's native install shows as `claude` rather than its version number.

### Changed

- Refreshed the benchmark results in the README and on the site.

## [0.8.0] - 2026-11-15

### Added

- Swap panes. Drag a pane by its header onto another pane: the card follows the mouse or
  finger, the pane under it slides into the free slot as a preview, and letting go swaps
  them (`Esc`, or letting go elsewhere, puts it back). `Alt+Shift+Arrows`
  (`Cmd+Shift+Option+Arrows` on macOS) swaps the focused pane with its neighbor.
- File explorer, Thunar-style:
  - Back / Forward (`Alt+Left` / `Alt+Right`, the mouse's side buttons), and clickable
    breadcrumbs that are also drop targets. `Ctrl+L`, or a click beside the breadcrumbs, types
    a location, with `Tab` completion.
  - Rename in place (`F2`), new folders (`Ctrl+N`, `Cmd+Shift+N` on macOS) and new empty files.
  - Copies, moves and deletes show a live progress bar in the action bar: bytes done, percent,
    time left and the current file, with a Cancel button.
  - Open With (from the desktop's app list on Linux, installed apps on macOS), Open Terminal
    Here, and a Properties dialog (`Alt+Enter`, `Cmd+I` on macOS) with kind, size or folder
    contents, dates, permissions and owner, where the name can be edited too.
  - Type to jump to a name, and icons by file type (code, images, video, audio, archives,
    documents, executables and more), with marks on symlinks and well-known folders.
  - Dragging files carries the grabbed item's own icon, at the size it has in the listing and
    held where it was grabbed (with a count when several go). On Wayland the icon keeps
    following the pointer after the drag leaves the window, instead of disappearing.

### Changed

- Faster launch. The first shell starts before the window opens, so its startup overlaps
  window and GPU setup, and the system font lookups run in parallel instead of one after
  another. On one Linux machine, the first frame arrives in about 123 ms (was 216 ms).
- On Wayland, dragging files from the explorer into another window (another nex, or a file
  manager such as Thunar or Nautilus) now moves them, as a drag within the window does. Before,
  it always copied and left the original in place. Files dropped into a nex explorer from
  another window move too; hold `Ctrl` to copy instead.
- File explorers watch their folder (inotify on Linux), so a file moved away by another
  window, `mv` in a terminal or a file manager disappears at once, even in a window in the
  background. Elsewhere listings are still re-read every couple of seconds.

### Fixed

- Drag and drop between windows on Hyprland. Hyprland only sends drags and the clipboard to
  the first data device a client makes, which was egui's clipboard, so no drag ever reached
  nex and drags between two nex windows were cancelled. nex now runs eframe on its own event
  loop, makes its data device before the window opens, and reads pasted text from it.
- "Application not responding" on Wayland for nex windows on another workspace. With vsync
  on, drawing a frame waits for the compositor's frame callback, which a hidden window never
  gets, so nex's main thread blocked and missed the compositor's pings. On Wayland vsync is
  now off and nex paces frames to the display's refresh rate itself.

## [0.7.4] - 2026-11-14

### Fixed

- macOS: in full screen, the title bar kept an empty gap where the hidden window buttons
  would be. The workspace label and tabs now start at the left edge.

## [0.7.3] - 2026-11-14

### Fixed

- macOS: the Dock icon switched from the nex collie to the egui logo once nex had started.
  nex now keeps the app's own icon.
- macOS: the nex icon had a white square behind its rounded corners. `nex.icns` is
  re-rendered with a transparent background by the new `packaging/macos/make-icns.sh`.

## [0.7.2] - 2026-11-14

### Fixed

- macOS: the close / minimize / zoom buttons sat above the middle of nex's title bar. They
  are now centered in it, in line with the tabs.

## [0.7.1] - 2026-11-14

### Added

- `nex.app` for macOS, with the nex icon and the name "nex" in the menu bar. Releases include
  it as `nex-<version>-macos-app.zip`, and `install.sh` installs it to `/Applications` (or
  `~/Applications`). Built by `packaging/macos/make-app.sh`; ad-hoc signed, not notarized.

### Fixed

- macOS: opened from Finder or the Dock, the first shell started in `/` instead of your home
  folder, and without `LANG`, so programs fell back to ASCII. nex now starts it at home and
  sets `LANG` from your region (e.g. `en_US.UTF-8`) when it's missing.

## [0.7.0] - 2026-11-14

### Added

- macOS support. Releases include a universal binary (Apple Silicon and Intel) as a tarball
  with `install.sh`; it isn't notarized yet. Shortcuts follow Ghostty's macOS defaults (Cmd+T, Cmd+D,
  Cmd+C / Cmd+V, Cmd+1…9; Ctrl+C always reaches the shell), the window uses the native traffic
  lights, pane headers show the foreground process and folder, and fonts are found without
  fontconfig. Dragging files out to Finder isn't supported yet.

### Changed

- Everything OS-specific now lives in `src/platform/`, one folder per OS behind the same API
  (Wayland drag and drop moved there from `src/wl_dnd/`). The keyboard shortcuts are in
  `src/app/keymap.rs`, with one table per OS. Pane-header tooltips show the shortcuts for the
  current OS.
- `config.example` no longer sets `window-decorations` / `window-controls`, since their
  defaults now depend on the OS.
- `install.sh` works on macOS (binary and config only; the desktop entry and icon are
  Linux-only).

## [0.6.3] - 2026-11-14

### Fixed

- Launching nex from an app launcher (rofi, Hyprland, etc.) did nothing when the session's PATH
  didn't include `~/.local/bin`. `install.sh` now writes the absolute binary path into the
  installed desktop entry's `Exec=` line.

## [0.6.2] - 2026-11-14

### Fixed

- Symbols such as ✢ ✻ ✘ ☒ ⎯ ⧉ (used by Claude Code's spinner, todos and rules) drew as empty
  boxes. The symbol fallback font was looked up as "Noto Sans Symbols 2" instead of
  fontconfig's "Noto Sans Symbols2", so it never loaded. nex now also falls back to DejaVu
  Sans Mono, Noto Sans Symbols and Noto Sans Math when they're installed.

## [0.6.1] - 2026-11-14

### Changed

- New logo and app icon: a border collie head in the accent gradient, replacing the prompt
  icon. It's used for the desktop icon, the README and the website.

## [0.6.0] - 2026-11-14

### Added

- Clipboard toasts: copying (Ctrl+Shift+C or copy-on-select) or pasting (Ctrl+Shift+V) in a
  terminal shows a short "Copied 42 characters" / "Pasted 3 lines" toast at the bottom of the
  window. `clipboard-toasts = false` turns them off.

### Changed

- nex is now "the nex terminal" (was "the nex-gen terminal") in the README, the site and the
  package description. The site's version tag shows 0.6.

## [0.5.0] - 2026-11-14

### Added

- `mobile = true` for phone-sized touch screens: the title bar becomes a sidebar on the
  left, with the window buttons, the Files tab, one large app icon per tab (title
  underneath) and the new-tab button stacked top to bottom. Split tabs fan their icon deck
  out wider, so the shuffle when focus moves is easy to see. Pane headers get taller, with
  finger-sized buttons.
- Drag and drop between windows on Wayland: drag files out of the explorer into another nex
  window (onto a terminal types their paths, onto an explorer copies them) or into another
  app, and drop files from other apps into nex. winit has no Wayland drag and drop, so nex
  speaks the protocol itself (`src/wl_dnd.rs`). On sway a finger's drag stays with the window
  it started in, so nex passes it to the nex window under the finger over a local socket.
  A window that receives files from another window takes keyboard focus, and the window a
  drag left no longer thinks the finger (or button) is still down. `NEX_DEBUG_DND=1` logs each
  step.

### Fixed

- Files dropped where there's no pane (between panes, or outside the window) are ignored.
  They used to go to the focused pane, so a drop on nothing could copy files into the
  explorer's folder.
- Touchscreen drag and drop onto a terminal now drops where the finger lifts. Before, it
  could use the hidden mouse cursor's position (sway moves the pointer there when a finger
  lifts), so the paths went to the wrong terminal or nowhere.

## [0.4.0] - 2026-11-14

### Added

- Command-line flags: `--config=PATH` reads another config file, `--app-id=ID` sets the
  window's Wayland app_id (X11 class), `--working-directory=DIR` starts the first shell there,
  and `-e COMMAND [ARGS...]` runs a program in the first pane instead of the shell. Also
  `--help` and `--version`. A new window (Ctrl+Shift+N) keeps `--config` and `--app-id`.
- Delete files and folders in the explorer: the `Delete` key, "Delete…" in the right-click
  menu, or the Delete button in the action bar (for touchscreens). A confirmation dialog warns
  that items are permanently deleted (not moved to the trash) before anything is removed.
- Touchscreen drag and drop: while selecting, drag a selected item to move the selection
  without another long press. The drag label floats above your finger, and a terminal under
  the drag lights up with a "Drop to insert path" hint. Dropping anywhere on a terminal's card,
  header included, types the paths.

## [0.3.0] - 2026-11-13

### Added

- Pane animations: a split slides the new pane out of the original's edge, a closed pane
  collapses and fades while its neighbor grows into the space, and focus dimming fades instead
  of switching. Terminals are sized for the final layout up front, so the shell never sees a
  resize mid-animation.
- `animations = false` turns off every UI animation (panes, the title-bar tab pill and the
  pane-icon deck). It applies on live reload.

### Changed

- Faster terminal drawing: each pane is now one mesh of glyph quads taken from a per-character
  glyph cache, instead of text laid out every frame. A full screen of changing colored text
  (htop-style redraws) uses about 2.4x less CPU, with identical output.
- Output in background tabs no longer redraws the window, so many busy tabs cost much less.
- Panes whose contents haven't changed reuse their last frame instead of being rebuilt, so
  one busy pane among many idle splits only costs about what that one pane does.
- Lower memory use: font files are memory-mapped instead of read into memory (egui copied
  every font it was handed, so each one was held twice). Idle memory drops by about 55 MB with
  a system Nerd Font and the CJK fallback installed.

### Fixed

- A key press that runs a shortcut (such as `Alt+1`) no longer also sends a stray character
  to the shell.

## [0.2.0] - 2026-11-13

### Added

- A Files tab: the directory label in the title bar is now a tab that browses the current
  folder (click again to go back, middle-click to close). Folders open in place, files open
  in their default app, and the pane splits like any other, starting new terminals in the
  folder you're browsing.
- `Ctrl+E` splits a file explorer off the focused pane, open at that pane's folder.
- File management in the explorer: list and grid views, multi-select (keyboard, Ctrl/Shift+click,
  long-press), copy, cut and paste, a right-click menu and an action bar, and drag and drop
  (into folders, onto terminals as paths, and from other apps).
- Pinch zoom (touchscreen or touchpad) and Ctrl+wheel, for terminal fonts and explorer
  listings.
- `window-controls = false` hides the close, minimize and maximize buttons in the title bar.

### Changed

- The config reloads automatically when you save the file, not only on `Ctrl+Shift+,`.

### Fixed

- Reloading the config now updates `scrollback-limit`, `cursor-style`, `cursor-style-blink` and
  `window-decorations` in the running window, and keeps per-pane zoom unless `font-size`
  changed.

## [0.1.1] - 2026-11-13

### Changed

- The active tab's glass pill now glides to the newly selected tab (200ms, ease-out) instead
  of jumping, whether you click, switch with the keyboard, close or reorder tabs.

## [0.1.0] - 2026-11-13

The first public release of nex, the nex-gen terminal.

### Added

- GPU-rendered terminal built on `alacritty_terminal` and egui.
- Tabs in the title bar, in a segmented-control track with a glass active pill, per-app icons
  and fading titles. Drag tabs to reorder them.
- Split panes as rounded cards with headers, plus split, zoom and close buttons, draggable
  dividers, directional focus and keyboard resizing.
- Smart titles showing the foreground process and its directory, e.g. `Node ~/code/nex`.
- Truecolor and 256-color support, and bold, italic, underline, strikethrough, dim and inverse.
- Procedurally drawn box-drawing, block, braille and Powerline glyphs, so TUI borders line up
  exactly.
- Embedded JetBrains Mono Nerd Font Mono. An installed Nerd Font Mono is used if present.
- Scrollback search (`Ctrl+Shift+F`) with match highlighting.
- Ctrl+click for URLs and OSC 8 hyperlinks.
- Mouse selection (word, line and block), SGR mouse reporting, alternate scroll and bracketed
  paste.
- Ghostty-style config file at `~/.config/nex/config`, with live reload.
- Release builds for x86_64 and aarch64 Linux, as a tarball and a `.deb`.

[Unreleased]: https://github.com/jramirez-codes/nex/compare/v0.21.0...HEAD
[0.21.0]: https://github.com/jramirez-codes/nex/compare/v0.20.0...v0.21.0
[0.20.0]: https://github.com/jramirez-codes/nex/compare/v0.19.1...v0.20.0
[0.19.1]: https://github.com/jramirez-codes/nex/compare/v0.19.0...v0.19.1
[0.19.0]: https://github.com/jramirez-codes/nex/compare/v0.18.0...v0.19.0
[0.18.0]: https://github.com/jramirez-codes/nex/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/jramirez-codes/nex/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/jramirez-codes/nex/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/jramirez-codes/nex/compare/v0.14.1...v0.15.0
[0.14.1]: https://github.com/jramirez-codes/nex/compare/v0.14.0...v0.14.1
[0.14.0]: https://github.com/jramirez-codes/nex/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/jramirez-codes/nex/compare/v0.12.2...v0.13.0
[0.12.2]: https://github.com/jramirez-codes/nex/compare/v0.12.1...v0.12.2
[0.12.1]: https://github.com/jramirez-codes/nex/compare/v0.12.0...v0.12.1
[0.12.0]: https://github.com/jramirez-codes/nex/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/jramirez-codes/nex/compare/v0.10.1...v0.11.0
[0.10.1]: https://github.com/jramirez-codes/nex/compare/v0.10.0...v0.10.1
[0.10.0]: https://github.com/jramirez-codes/nex/compare/v0.9.1...v0.10.0
[0.9.1]: https://github.com/jramirez-codes/nex/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/jramirez-codes/nex/compare/v0.8.2...v0.9.0
[0.8.2]: https://github.com/jramirez-codes/nex/compare/v0.8.1...v0.8.2
[0.8.1]: https://github.com/jramirez-codes/nex/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/jramirez-codes/nex/compare/v0.7.4...v0.8.0
[0.7.4]: https://github.com/jramirez-codes/nex/compare/v0.7.3...v0.7.4
[0.7.3]: https://github.com/jramirez-codes/nex/compare/v0.7.2...v0.7.3
[0.7.2]: https://github.com/jramirez-codes/nex/compare/v0.7.1...v0.7.2
[0.7.1]: https://github.com/jramirez-codes/nex/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/jramirez-codes/nex/compare/v0.6.3...v0.7.0
[0.6.3]: https://github.com/jramirez-codes/nex/compare/v0.6.2...v0.6.3
[0.6.2]: https://github.com/jramirez-codes/nex/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/jramirez-codes/nex/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/jramirez-codes/nex/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/jramirez-codes/nex/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/jramirez-codes/nex/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/jramirez-codes/nex/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/jramirez-codes/nex/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/jramirez-codes/nex/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/jramirez-codes/nex/releases/tag/v0.1.0
