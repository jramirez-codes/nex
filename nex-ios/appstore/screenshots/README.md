# App Store screenshots

- `6.3/`: the set to upload. App Store Connect's iPhone slot ("iPhone with Dynamic Island,
  medium display") takes 1206 × 2622 and uses it for every iPhone size. JPEG, no alpha. In
  upload order, all written by `tools/demo/appstore.py` on Linux (no Mac or Simulator), plain
  screens without captions:
  1. Agents pane: the demo pipeline, three builders working in parallel
  2. Agents pane: review and merge, one agent waiting on you
  3. Inside one of the pipeline's agents (a stub), in a tab of its own
  4. Shell with git history
  5. Connect screen (a `nex --remote=` with no saved server)
- `promo/`: six captioned screenshots at the same 1206 × 2622, made by
  `tools/demo/appstore.py` on Linux (no Mac or Simulator): the Agents pane with the demo
  pipeline (builders working, then review), one of its agents, the Changes pane's diff, the
  file explorer and a shell. `promo/screen/` has the bare screens. The script runs
  `nex --remote` at an iPhone's shape against a private sshd with a throwaway home, and draws
  the status bar and home indicator itself; the on-screen keyboard button isn't in them, and
  the window is 4% wider than the phone (a desktop nex's minimum), so everything is that much
  smaller than on a real iPhone. Run it again after a UI change: `tools/demo/appstore.py`
  (`--plain` for no captions).
- `0*.jpg`: Simulator captures at 1320 × 2868 (the 6.9" size), used for 0.14.0.
- `source/`: the two Agents screens (1 and 2 above) as PNG, from the same run.

All of them keep the iPhone app's flat look (`background-style = solid`, `glass = false`). The
status bar and home indicator are drawn by the script and the on-screen keyboard isn't shown.
The Agents shots run `tools/demo/agents/` (stub agents, nothing real). `raw/` (frames and video
takes) is ignored.
