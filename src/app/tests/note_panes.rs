//! A note pane takes every pane operation a terminal takes, through the same code: moved
//! between tabs and splits (header drags, the tab strip, `PaneToTab`, `PaneToNewTab`,
//! `MovePane`, `SwapPanes`), split, zoomed, closed, and restored with its tab, keeping its
//! editor's text, caret and unsaved edits.
