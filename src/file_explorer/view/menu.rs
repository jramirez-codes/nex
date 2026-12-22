//! The right-click menu (a long press opens it on a touch screen): what can be done with the
//! clicked items, or in this folder. `glass_menu.rs` draws it.

use std::path::PathBuf;

use egui::{Frame, Popup, Response};

use crate::config::View;
use crate::file_explorer::FileExplorer;
use crate::file_explorer::input::Command;
use crate::file_explorer::view::glass_menu;
use crate::platform::AppChoice;
use crate::ui::theme::Theme;

/// One row of the menu.
pub(super) struct Row {
    pub(super) label: String,
    /// A Nerd Font glyph; apps have none.
    pub(super) icon: Option<char>,
    pub(super) action: Action,
    pub(super) danger: bool,
    /// Whether a hairline sets it off from the row above.
    pub(super) new_group: bool,
}

/// What a row does.
pub(super) enum Action {
    Run(Command),
    /// Opens a menu of its own beside the row.
    Submenu(Vec<Row>),
    /// Nothing: a dimmed line that only says something.
    Dimmed,
}

/// The "Open With" apps of the clicked item.
#[derive(Clone, Copy)]
enum Apps<'a> {
    NotOffered,
    Loading,
    Found(&'a [AppChoice]),
}

/// What the menu's contents depend on.
#[derive(Clone, Copy)]
struct Offer<'a> {
    /// The single clicked item's index, and whether it's a folder.
    single: Option<(usize, bool)>,
    /// How many items were clicked; 0 on empty space.
    targets: usize,
    download: bool,
    has_clip: bool,
    view: View,
    hidden: bool,
    apps: Apps<'a>,
}

fn row(label: impl Into<String>, icon: char, command: Command) -> Row {
    Row { label: label.into(), icon: Some(icon), action: Action::Run(command), danger: false, new_group: false }
}

fn app_rows(apps: Option<&[AppChoice]>) -> Vec<Row> {
    let line = |label: String, action| Row { label, icon: None, action, danger: false, new_group: false };
    match apps {
        None => vec![line("Looking for apps…".into(), Action::Dimmed)],
        Some([]) => vec![line("No apps found".into(), Action::Dimmed)],
        Some(list) => list
            .iter()
            .enumerate()
            .map(|(k, app)| {
                let label = if app.default { format!("{}  (default)", app.name) } else { app.name.clone() };
                line(label, Action::Run(Command::OpenWith(k)))
            })
            .collect(),
    }
}

/// The groups of rows for clicked items.
fn item_groups(o: &Offer) -> Vec<Vec<Row>> {
    let single = o.single.map(|(i, _)| i);
    let folder = o.single.filter(|&(_, dir)| dir).map(|(i, _)| i);

    let mut open = Vec::new();
    open.extend(single.map(|i| row("Open", '\u{f03cc}', Command::Open(i))));
    let apps = match o.apps {
        Apps::NotOffered => None,
        Apps::Loading => Some(app_rows(None)),
        Apps::Found(list) => Some(app_rows(Some(list))),
    };
    open.extend(apps.map(|sub| Row {
        label: "Open With".into(),
        icon: Some('\u{f003b}'),
        action: Action::Submenu(sub),
        danger: false,
        new_group: false,
    }));
    if folder.is_some() {
        open.push(row("Open Terminal Here", '\u{f018d}', Command::OpenTerminal(folder)));
    }
    open.extend(single.filter(|_| o.download).map(|i| row("Download", '\u{f01da}', Command::Download(i))));

    let mut clip = vec![row("Copy", '\u{f018f}', Command::Copy), row("Cut", '\u{f0190}', Command::Cut)];
    clip.extend(folder.filter(|_| o.has_clip).map(|f| row("Paste into folder", '\u{f0192}', Command::PasteInto(f))));

    let mut about = Vec::new();
    if single.is_some() {
        about.push(row("Rename…", '\u{f0cb6}', Command::Rename));
    }
    about.push(row(if o.targets > 1 { "Copy paths" } else { "Copy path" }, '\u{f0339}', Command::CopyPath));
    if single.is_some() {
        about.push(row("Properties…", '\u{f02fd}', Command::Properties(false)));
    }

    let delete = Row { danger: true, ..row("Delete…", '\u{f0a7a}', Command::Delete) };
    vec![open, clip, about, vec![delete]]
}

/// The groups of rows for empty space.
fn folder_groups(o: &Offer) -> Vec<Vec<Row>> {
    let paste = o.has_clip.then(|| row("Paste here", '\u{f0192}', Command::Paste));
    let view = if o.view == View::List { "Grid view" } else { "List view" };
    let view_glyph = if o.view == View::List { '\u{f0570}' } else { '\u{f0572}' };
    let (hidden, hidden_glyph) = if o.hidden { ("Hide hidden files", '\u{f0209}') } else { ("Show hidden files", '\u{f0208}') };
    vec![
        paste.into_iter().collect(),
        vec![
            row("Create Folder…", '\u{f0257}', Command::NewFolder),
            row("Create Empty File…", '\u{f0752}', Command::NewFile),
            row("Open Terminal Here", '\u{f018d}', Command::OpenTerminal(None)),
        ],
        vec![row("Select…", '\u{f0135}', Command::SelectMode), row("Select all", '\u{f0486}', Command::SelectAll)],
        vec![row(view, view_glyph, Command::ToggleView), row(hidden, hidden_glyph, Command::ToggleHidden)],
        vec![row("Folder Properties…", '\u{f02fd}', Command::Properties(true))],
    ]
}

/// The menu's rows, in order.
fn offered(o: &Offer) -> Vec<Row> {
    let groups = if o.targets > 0 { item_groups(o) } else { folder_groups(o) };
    let mut rows: Vec<Row> = Vec::new();
    for mut group in groups {
        if let Some(first) = group.first_mut() {
            first.new_group = !rows.is_empty();
        }
        rows.append(&mut group);
    }
    rows
}

impl FileExplorer {
    /// The right-click menu: what can be done with the clicked items, or (on empty space)
    /// in this folder.
    pub(super) fn context_menu(&mut self, resp: &Response, has_clip: bool, c: &Theme, commands: &mut Vec<Command>) {
        let on_item = self.menu_on_item || !self.marked.is_empty();
        let targets = if on_item { self.targets() } else { Vec::new() };
        let index = |p: &PathBuf| self.entries.iter().position(|e| &e.path == p);
        let single = match targets.as_slice() {
            [one] => index(one).map(|i| (i, self.entries[i].is_dir, one.clone())),
            _ => None,
        };
        let download = single.as_ref().is_some_and(|&(i, _, _)| self.can_download(i));
        self.poll_open_with();
        let file_apps = single.as_ref().filter(|(_, dir, _)| !dir).and_then(|(_, _, path)| self.open_with.as_ref().filter(|o| &o.path == path));
        let apps = match file_apps.map(|o| &o.apps) {
            None => Apps::NotOffered,
            Some(None) => Apps::Loading,
            Some(Some(list)) => Apps::Found(list),
        };
        let offer = Offer {
            single: single.as_ref().map(|&(i, dir, _)| (i, dir)),
            targets: targets.len(),
            download,
            has_clip,
            view: self.view,
            hidden: self.show_hidden,
            apps,
        };
        let touch = self.touch;
        let mut picked = None;
        Popup::context_menu(resp).frame(Frame::NONE).style(glass_menu::style).show(|ui| {
            picked = glass_menu::column(ui, &offered(&offer), touch, c);
        });
        commands.extend(picked);
    }
}

#[cfg(test)]
mod tests {
    use egui::{FontFamily, FontId};

    use super::*;

    const PLAIN: Offer<'static> =
        Offer { single: None, targets: 0, download: false, has_clip: false, view: View::List, hidden: false, apps: Apps::NotOffered };
    const FILE: Offer<'static> = Offer { single: Some((2, false)), targets: 1, ..PLAIN };
    const FOLDER: Offer<'static> = Offer { single: Some((0, true)), targets: 1, ..PLAIN };

    /// Each row's label and command (none for the submenu and dimmed lines).
    fn listed(rows: &[Row]) -> Vec<(&str, Option<Command>)> {
        let command = |r: &Row| match r.action {
            Action::Run(c) => Some(c),
            _ => None,
        };
        rows.iter().map(|r| (r.label.as_str(), command(r))).collect()
    }

    fn check(offer: Offer, want: &[(&str, Command)]) {
        let want: Vec<_> = want.iter().map(|&(l, c)| (l, Some(c))).collect();
        assert_eq!(listed(&offered(&offer)), want);
    }

    fn submenu(offer: Offer) -> Option<Vec<Row>> {
        offered(&offer).into_iter().find_map(|r| match r.action {
            Action::Submenu(sub) => Some(sub),
            _ => None,
        })
    }

    #[test]
    fn one_file() {
        use Command::*;
        check(
            FILE,
            &[
                ("Open", Open(2)),
                ("Copy", Copy),
                ("Cut", Cut),
                ("Rename…", Rename),
                ("Copy path", CopyPath),
                ("Properties…", Properties(false)),
                ("Delete…", Delete),
            ],
        );
        // A clipboard adds nothing to a file's menu.
        assert_eq!(listed(&offered(&Offer { has_clip: true, ..FILE })), listed(&offered(&FILE)));
    }

    #[test]
    fn one_folder_with_and_without_a_clipboard() {
        use Command::*;
        check(
            Offer { has_clip: true, ..FOLDER },
            &[
                ("Open", Open(0)),
                ("Open Terminal Here", OpenTerminal(Some(0))),
                ("Copy", Copy),
                ("Cut", Cut),
                ("Paste into folder", PasteInto(0)),
                ("Rename…", Rename),
                ("Copy path", CopyPath),
                ("Properties…", Properties(false)),
                ("Delete…", Delete),
            ],
        );
        check(
            FOLDER,
            &[
                ("Open", Open(0)),
                ("Open Terminal Here", OpenTerminal(Some(0))),
                ("Copy", Copy),
                ("Cut", Cut),
                ("Rename…", Rename),
                ("Copy path", CopyPath),
                ("Properties…", Properties(false)),
                ("Delete…", Delete),
            ],
        );
    }

    #[test]
    fn several_items() {
        use Command::*;
        let several = Offer { targets: 3, has_clip: true, ..PLAIN };
        check(several, &[("Copy", Copy), ("Cut", Cut), ("Copy paths", CopyPath), ("Delete…", Delete)]);
        // No hairline above the first row.
        let groups: Vec<bool> = offered(&several).iter().map(|r| r.new_group).collect();
        assert_eq!(groups, [false, false, true, true]);
    }

    #[test]
    fn a_downloadable_file_on_a_remote_host() {
        use Command::*;
        check(
            Offer { download: true, ..FILE },
            &[
                ("Open", Open(2)),
                ("Download", Download(2)),
                ("Copy", Copy),
                ("Cut", Cut),
                ("Rename…", Rename),
                ("Copy path", CopyPath),
                ("Properties…", Properties(false)),
                ("Delete…", Delete),
            ],
        );
    }

    #[test]
    fn empty_space() {
        use Command::*;
        let rest = [
            ("Create Folder…", NewFolder),
            ("Create Empty File…", NewFile),
            ("Open Terminal Here", OpenTerminal(None)),
            ("Select…", SelectMode),
            ("Select all", SelectAll),
            ("Grid view", ToggleView),
            ("Show hidden files", ToggleHidden),
            ("Folder Properties…", Properties(true)),
        ];
        check(PLAIN, &rest);
        check(Offer { has_clip: true, ..PLAIN }, &[&[("Paste here", Paste)], &rest[..]].concat());
        let mut other = rest;
        other[5].0 = "List view";
        check(Offer { view: View::Grid, ..PLAIN }, &other);
        let mut shown = rest;
        shown[6].0 = "Hide hidden files";
        check(Offer { hidden: true, ..PLAIN }, &shown);
    }

    #[test]
    fn open_with_is_only_for_files_and_shows_how_the_lookup_went() {
        assert!(submenu(FOLDER).is_none());
        for (apps, line) in [(Apps::Loading, "Looking for apps…"), (Apps::Found(&[]), "No apps found")] {
            let sub = submenu(Offer { apps, ..FILE }).unwrap();
            assert_eq!(listed(&sub), [(line, None)]);
            assert!(matches!(sub[0].action, Action::Dimmed));
        }
        let app = |name: &str, default| AppChoice { name: name.into(), command: "true".into(), default };
        let list = [app("Editor", true), app("Viewer", false)];
        let sub = submenu(Offer { apps: Apps::Found(&list), ..FILE }).unwrap();
        assert_eq!(listed(&sub), [("Editor  (default)", Some(Command::OpenWith(0))), ("Viewer", Some(Command::OpenWith(1)))]);
    }

    /// Every menu there is, so every row there is.
    fn every_menu() -> Vec<Row> {
        let all = [
            Offer { download: true, apps: Apps::Loading, ..FILE },
            Offer { has_clip: true, ..FOLDER },
            Offer { targets: 2, ..PLAIN },
            Offer { has_clip: true, ..PLAIN },
            Offer { view: View::Grid, hidden: true, ..PLAIN },
        ];
        all.iter().flat_map(offered).collect()
    }

    #[test]
    fn only_delete_is_danger() {
        assert!(every_menu().iter().all(|r| r.danger == (r.label == "Delete…")));
    }

    #[test]
    fn every_icon_is_in_the_font() {
        let ctx = egui::Context::default();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        let _ = ctx.run(Default::default(), |_| {});
        let font = FontId::new(14.0, FontFamily::Name(crate::render::FONT_REGULAR.into()));
        for row in every_menu() {
            let glyph = row.icon.unwrap_or_else(|| panic!("no icon for {}", row.label));
            assert!(ctx.fonts_mut(|f| f.has_glyph(&font, glyph)), "{}: U+{:X}", row.label, u32::from(glyph));
        }
    }

    #[test]
    fn rows_shrink_to_fit_a_short_screen() {
        use glass_menu::row_height;
        assert_eq!(row_height(true, 800.0, 10), 44.0);
        assert_eq!(row_height(false, 800.0, 10), 30.0);
        assert_eq!(row_height(true, 360.0, 10), 34.4);
        assert_eq!(row_height(false, 360.0, 10), 30.0);
        assert_eq!(row_height(true, 100.0, 10), 18.0);
    }
}
