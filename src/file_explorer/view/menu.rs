//! The right-click menu (a long press opens it on a touch screen): what can be done with the
//! clicked items, or in this folder.

use std::path::PathBuf;

use egui::{Response, RichText, Ui};

use crate::config::View;
use crate::file_explorer::FileExplorer;
use crate::file_explorer::input::Command;
use crate::ui::theme::{ERROR, Theme};

impl FileExplorer {
    /// The right-click menu: what can be done with the clicked items, or (on empty space)
    /// in this folder.
    pub(super) fn context_menu(&mut self, resp: &Response, has_clip: bool, _c: &Theme, commands: &mut Vec<Command>) {
        let on_item = self.menu_on_item || !self.marked.is_empty();
        let targets = if on_item { self.targets() } else { Vec::new() };
        let index = |p: &PathBuf| self.entries.iter().position(|e| &e.path == p);
        let single = match targets.as_slice() {
            [one] => index(one).map(|i| (i, self.entries[i].is_dir, one.clone())),
            _ => None,
        };
        let folder = single.as_ref().filter(|(_, dir, _)| *dir).map(|(i, _, _)| *i);
        let download = single.as_ref().map(|(i, _, _)| *i).filter(|&i| self.can_download(i));
        self.poll_open_with();
        let file_apps = single
            .as_ref()
            .filter(|(_, dir, _)| !dir)
            .and_then(|(_, _, path)| self.open_with.as_ref().filter(|o| &o.path == path))
            .map(|o| o.apps.clone());
        let (view, hidden, n) = (self.view, self.show_hidden, targets.len());
        let mut picked = None;
        resp.context_menu(|ui| {
            ui.set_min_width(200.0);
            let item = |ui: &mut Ui, label: RichText, cmd: Command, picked: &mut Option<Command>| {
                if ui.button(label).clicked() {
                    *picked = Some(cmd);
                    ui.close();
                }
            };
            if n > 0 {
                if let Some((i, _, _)) = single {
                    item(ui, "Open".into(), Command::Open(i), &mut picked);
                }
                if let Some(apps) = &file_apps {
                    ui.menu_button("Open With", |ui| {
                        ui.set_min_width(180.0);
                        match apps.as_ref() {
                            None => {
                                ui.weak("Looking for apps…");
                            }
                            Some(list) if list.is_empty() => {
                                ui.weak("No apps found");
                            }
                            Some(list) => {
                                for (k, app) in list.iter().enumerate() {
                                    let label = if app.default {
                                        RichText::new(format!("{}  (default)", app.name)).strong()
                                    } else {
                                        app.name.as_str().into()
                                    };
                                    item(ui, label, Command::OpenWith(k), &mut picked);
                                }
                            }
                        }
                    });
                }
                if folder.is_some() {
                    item(ui, "Open Terminal Here".into(), Command::OpenTerminal(folder), &mut picked);
                }
                if let Some(i) = download {
                    item(ui, "Download".into(), Command::Download(i), &mut picked);
                }
                ui.separator();
                item(ui, "Copy".into(), Command::Copy, &mut picked);
                item(ui, "Cut".into(), Command::Cut, &mut picked);
                if let (true, Some(f)) = (has_clip, folder) {
                    item(ui, "Paste into folder".into(), Command::PasteInto(f), &mut picked);
                }
                ui.separator();
                if single.is_some() {
                    item(ui, "Rename…".into(), Command::Rename, &mut picked);
                }
                item(ui, (if n > 1 { "Copy paths" } else { "Copy path" }).into(), Command::CopyPath, &mut picked);
                if single.is_some() {
                    item(ui, "Properties…".into(), Command::Properties(false), &mut picked);
                }
                ui.separator();
                item(ui, RichText::new("Delete…").color(ERROR), Command::Delete, &mut picked);
                return;
            }
            if has_clip {
                item(ui, "Paste here".into(), Command::Paste, &mut picked);
                ui.separator();
            }
            item(ui, "Create Folder…".into(), Command::NewFolder, &mut picked);
            item(ui, "Create Empty File…".into(), Command::NewFile, &mut picked);
            item(ui, "Open Terminal Here".into(), Command::OpenTerminal(None), &mut picked);
            ui.separator();
            item(ui, "Select…".into(), Command::SelectMode, &mut picked);
            item(ui, "Select all".into(), Command::SelectAll, &mut picked);
            ui.separator();
            item(ui, (if view == View::List { "Grid view" } else { "List view" }).into(), Command::ToggleView, &mut picked);
            item(ui, (if hidden { "Hide hidden files" } else { "Show hidden files" }).into(), Command::ToggleHidden, &mut picked);
            ui.separator();
            item(ui, "Folder Properties…".into(), Command::Properties(true), &mut picked);
        });
        commands.extend(picked);
    }
}
