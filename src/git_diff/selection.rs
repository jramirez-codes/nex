//! Which file of the Changes list is selected, and the pane's keys: moving the selection,
//! filtering the list, scrolling the diff and jumping between its hunks.

use std::path::{Path, PathBuf};

use egui::{Key, Modifiers};

use crate::git_diff::git::status::FileChange;
use crate::git_diff::{Column, Filter, GitDiff, Request, Sel, view};
use crate::ui::nav::NavKey;

/// Lines an arrow key scrolls the diff.
const ARROW_LINES: f32 = 3.0;
/// How far an arrow key scrolls the code sideways.
const SIDE_STEP: f32 = 40.0;

impl GitDiff {
    /// Sections the filter shows, in order: `(staged, files)`.
    pub(super) fn sections(&self) -> Vec<(bool, &[FileChange])> {
        self.snapshot().map(|s| view::list::sections(s, self.filter)).unwrap_or_default()
    }

    /// The files the keyboard can step through: those in open sections, in list order.
    pub(super) fn visible_files(&self) -> Vec<Sel> {
        self.sections()
            .into_iter()
            .filter(|(staged, _)| !self.collapsed[if *staged { 0 } else { 1 }])
            .flat_map(|(_, files)| files.iter().map(Sel::of))
            .collect()
    }

    pub(super) fn select(&mut self, sel: Sel) {
        if self.selected.as_ref() != Some(&sel) {
            self.selected = Some(sel);
            self.reveal = true;
            self.load_diff();
        }
    }

    fn step_selection(&mut self, delta: isize) {
        let files = self.visible_files();
        if files.is_empty() {
            return;
        }
        let at = self.selected.as_ref().and_then(|s| files.iter().position(|f| f == s));
        let next = match at {
            Some(i) => (i as isize + delta).clamp(0, files.len() as isize - 1) as usize,
            None => 0,
        };
        self.select(files[next].clone());
    }

    pub(super) fn set_filter(&mut self, filter: Filter) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.list_scroll.set(0.0);
        let files = self.visible_files();
        if !self.selected.as_ref().is_some_and(|s| files.contains(s)) {
            self.selected = None;
            self.diff = None;
            if let Some(first) = files.first().cloned() {
                self.select(first);
            }
        }
    }

    pub(super) fn toggle_section(&mut self, staged: bool) {
        let i = if staged { 0 } else { 1 };
        self.collapsed[i] = !self.collapsed[i];
    }

    /// The selected file's full path.
    pub(super) fn selected_path(&self) -> Option<PathBuf> {
        let (snap, sel) = (self.snapshot()?, self.selected.as_ref()?);
        Some(snap.root.join(Path::new(&sel.path)))
    }

    pub(super) fn reveal_selected(&mut self) {
        // A file on a host can't be checked from here; the explorer says if it's gone.
        if let Some(path) = self.selected_path().filter(|p| self.backend.machine().is_remote() || p.exists()) {
            self.requests.push(Request::Reveal(path));
        }
    }

    /// Scroll the diff to the next (or previous) hunk.
    fn jump_hunk(&mut self, forward: bool) {
        let at = self.diff_scroll.target;
        let tops = &self.view.hunk_tops;
        let next = if forward { tops.iter().copied().find(|&t| t > at + 1.0) } else { tops.iter().rev().copied().find(|&t| t < at - 1.0) };
        if let Some(t) = next.or(if forward { None } else { Some(0.0) }) {
            self.diff_scroll.ease_to(t);
            self.focus = Column::Diff;
        }
    }

    /// A key for this pane; returns whether it was used.
    pub fn key(&mut self, key: Key, mods: Modifiers) -> bool {
        if mods.ctrl || mods.alt || mods.mac_cmd || mods.command {
            return false;
        }
        let line = self.view.line_height.max(1.0);
        let page = (self.view.diff_view_height - line * 2.0).max(line);
        let narrow = self.view.narrow;
        if let Some(nav) = NavKey::from(key, mods) {
            match nav {
                NavKey::Down if self.focus == Column::List => self.step_selection(1),
                NavKey::Up if self.focus == Column::List => self.step_selection(-1),
                NavKey::Down => self.diff_scroll.ease_to(self.diff_scroll.target + line * ARROW_LINES),
                NavKey::Up => self.diff_scroll.ease_to(self.diff_scroll.target - line * ARROW_LINES),
                NavKey::PageDown => self.diff_scroll.ease_to(self.diff_scroll.target + page),
                NavKey::PageUp => self.diff_scroll.ease_to(self.diff_scroll.target - page),
                NavKey::Home => self.diff_scroll.ease_to(0.0),
                NavKey::End => self.diff_scroll.ease_to(f32::MAX),
                NavKey::Right => {
                    if self.focus == Column::Diff {
                        self.diff_scroll_x += SIDE_STEP;
                    }
                    self.focus = Column::Diff;
                    self.show_detail = true;
                }
                NavKey::Left => {
                    if self.focus == Column::Diff && self.diff_scroll_x > 0.0 {
                        self.diff_scroll_x = (self.diff_scroll_x - SIDE_STEP).max(0.0);
                    } else {
                        self.focus = Column::List;
                        self.show_detail = false;
                    }
                }
                NavKey::Activate if narrow && !self.show_detail => {
                    self.show_detail = true;
                    self.focus = Column::Diff;
                }
                NavKey::Activate => self.reveal_selected(),
                NavKey::Back if narrow && self.show_detail => {
                    self.show_detail = false;
                    self.focus = Column::List;
                }
                NavKey::Back => return false,
            }
            return true;
        }
        match key {
            Key::Space => self.diff_scroll.ease_to(self.diff_scroll.target + page),
            Key::G if mods.shift => self.diff_scroll.ease_to(f32::MAX),
            Key::G => self.diff_scroll.ease_to(0.0),
            Key::N if mods.shift => self.jump_hunk(false),
            Key::N => self.jump_hunk(true),
            Key::P => self.jump_hunk(false),
            Key::R => self.refresh(),
            Key::Num1 => self.set_filter(Filter::All),
            Key::Num2 => self.set_filter(Filter::Unstaged),
            Key::Num3 => self.set_filter(Filter::Staged),
            Key::Tab => {
                self.focus = if self.focus == Column::List { Column::Diff } else { Column::List };
                if narrow {
                    self.show_detail = self.focus == Column::Diff;
                }
            }
            Key::O => self.reveal_selected(),
            _ => return false,
        }
        true
    }
}
