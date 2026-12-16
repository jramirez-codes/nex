//! The Properties dialog: a file's or folder's name (which can be edited), kind, location,
//! size, dates, permissions and owner. A folder's contents are added up on a background
//! job, and the dialog shows the running total until that finishes. A file on the
//! ssh host has a Download button where this device can take it (see `fs/download.rs`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use egui::{Color32, Id, Key, RichText, Sense, Vec2};
use egui_glass::Material;

use crate::pane::PaneId;
use crate::terminal::tilde;
use crate::ui::theme::{ACCENT, Theme};

use crate::file_explorer::fs::backend::FsBackend;
use crate::file_explorer::fs::ops::{human_size, thousands};
use crate::file_explorer::fs::remote::Details;
use crate::file_explorer::view::items::{paint_icon, sizes};
use crate::file_explorer::{Entry, FileExplorer};
use crate::jobs::Job;

pub(in crate::file_explorer) struct Properties {
    path: PathBuf,
    /// The name field.
    name: String,
    entry: Entry,
    /// The folder it's in, for people.
    location: Option<String>,
    info: Info,
    /// What takes a moment, as far as it has come in.
    slow: Slow,
    /// Reading it: a stream of updates (see `SlowMsg`).
    job: Job<SlowMsg>,
    /// Tells a folder walk to stop (the dialog closed).
    stop: Arc<AtomicBool>,
}

impl Drop for Properties {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// What's read straight away (here; on an ssh host it comes with the slow part).
#[derive(Default)]
struct Info {
    link_target: Option<PathBuf>,
    modified: Option<String>,
    accessed: Option<String>,
    created: Option<String>,
    mode: Option<u32>,
    owner: Option<(String, String)>,
}

/// What takes a moment: the MIME type (a command) and a folder's contents (a walk).
#[derive(Default)]
struct Slow {
    mime: Option<String>,
    /// `(bytes, items)` so far.
    contents: Option<(u64, usize)>,
    /// The details, for a file on an ssh host.
    info: Option<Info>,
    done: bool,
}

/// One update from the job reading what takes a moment.
enum SlowMsg {
    Mime(Option<String>),
    /// The details, for a file on an ssh host (its MIME type comes with them).
    Details(Option<String>, Info),
    /// `(bytes, items)` so far, or at the end (`None`: couldn't be read).
    Contents(Option<(u64, usize)>),
    Done,
}

impl From<Details> for Info {
    fn from(d: Details) -> Self {
        Info {
            link_target: d.link_target,
            modified: epoch_time(d.modified),
            accessed: epoch_time(d.accessed),
            created: epoch_time(d.created),
            mode: d.mode,
            owner: d.owner,
        }
    }
}

/// Seconds since 1970 as a local time.
fn epoch_time(secs: Option<u64>) -> Option<String> {
    secs.and_then(|s| crate::platform::format_local_time(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s)))
}

/// `rwxr-xr-x (755)`.
fn permissions(mode: u32) -> String {
    let bits: String = (0..9).map(|i| if mode & (0o400 >> i) != 0 { b"rwx"[i % 3] as char } else { '-' }).collect();
    format!("{bits} ({:o})", mode & 0o777)
}

/// "PNG image" style names for common MIME types.
fn kind(mime: &str, ext: Option<&str>) -> String {
    let ext = ext.map(str::to_uppercase);
    let named = |what: &str| ext.as_ref().map_or_else(|| what.to_string(), |e| format!("{e} {}", what.to_lowercase()));
    let (top, sub) = mime.split_once('/').unwrap_or((mime, ""));
    let label = match (top, sub) {
        ("inode", "directory") => "Folder".into(),
        ("image", _) => named("Image"),
        ("video", _) => named("Video"),
        ("audio", _) => named("Audio"),
        ("text", _) => named("Text"),
        ("application", "pdf") => "PDF document".into(),
        ("application", s) if ["zip", "gzip", "x-tar", "x-xz", "x-bzip2", "zstd", "x-7z-compressed", "vnd.rar"].contains(&s) => named("Archive"),
        ("application", s) if s.contains("executable") || s == "x-sharedlib" => "Program".into(),
        _ => named("File"),
    };
    format!("{label} ({mime})")
}

impl Properties {
    #[cfg(test)]
    pub(in crate::file_explorer) fn path(&self) -> &std::path::Path {
        &self.path
    }

    fn open(ctx: &egui::Context, path: PathBuf) -> Option<Self> {
        let link = std::fs::symlink_metadata(&path).ok()?;
        let meta = std::fs::metadata(&path).unwrap_or_else(|_| link.clone());
        let name = path.file_name().map_or_else(|| tilde(&path), |n| n.to_string_lossy().into_owned());
        let entry = Entry::new(
            name.clone(),
            path.clone(),
            meta.is_dir(),
            (!meta.is_dir()).then_some(meta.len()),
            link.file_type().is_symlink(),
            crate::platform::is_executable(&meta),
        );
        let backend = FsBackend::Local;
        let info = Info::from(backend.details(&path));
        let location = path.parent().map(tilde);
        let stop = Arc::new(AtomicBool::new(false));
        let mut job = Job::new();
        let (st, p, is_dir) = (stop.clone(), path.clone(), entry.is_dir);
        job.stream("nex-properties", ctx.clone(), move |tx| {
            let mime = if is_dir { None } else { crate::platform::mime_type(&p) };
            tx.send(SlowMsg::Mime(mime));
            if is_dir {
                let contents = backend.tree_summary(&p, &st, &mut |bytes, items| {
                    if !tx.send(SlowMsg::Contents(Some((bytes, items)))) {
                        st.store(true, Ordering::Relaxed);
                    }
                });
                tx.send(SlowMsg::Contents(contents));
            }
            tx.send(SlowMsg::Done);
        });
        Some(Self { path, name, entry, location, info, slow: Slow::default(), job, stop })
    }

    /// Properties of `entry`, on the machine `backend` works on (an ssh host): everything
    /// comes from there, in the background.
    fn open_in_background(ctx: &egui::Context, backend: FsBackend, entry: Entry, location: Option<String>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let mut job = Job::new();
        let (st, p, is_dir) = (stop.clone(), entry.path.clone(), entry.is_dir);
        job.stream("nex-properties", ctx.clone(), move |tx| {
            let mut details = backend.details(&p);
            let mime = details.mime.take().filter(|_| !is_dir);
            if !tx.send(SlowMsg::Details(mime, Info::from(details))) {
                st.store(true, Ordering::Relaxed);
            }
            if is_dir && !st.load(Ordering::Relaxed) {
                let contents = backend.tree_summary(&p, &st, &mut |_, _| {});
                tx.send(SlowMsg::Contents(contents));
            }
            tx.send(SlowMsg::Done);
        });
        let (path, name) = (entry.path.clone(), entry.name.clone());
        Self { path, name, entry, location, info: Info::default(), slow: Slow::default(), job, stop }
    }

    /// Take in what the job has sent since the last frame.
    fn poll(&mut self) {
        while let Some(msg) = self.job.poll() {
            match msg {
                SlowMsg::Mime(mime) => self.slow.mime = mime,
                SlowMsg::Details(mime, info) => {
                    self.slow.mime = mime;
                    self.slow.info = Some(info);
                }
                SlowMsg::Contents(contents) => self.slow.contents = contents,
                SlowMsg::Done => self.slow.done = true,
            }
        }
    }

    /// `(label, value)` rows for the dialog.
    fn rows(&self) -> Vec<(&'static str, String)> {
        let slow = &self.slow;
        let done = slow.done;
        let info = slow.info.as_ref().unwrap_or(&self.info);
        let e = &self.entry;
        let mut rows = Vec::new();
        let ext = e.path.extension().map(|x| x.to_string_lossy().into_owned());
        let kind = match (e.is_dir, slow.mime.as_deref()) {
            (true, _) => "Folder".to_string(),
            (false, Some(mime)) => kind(mime, ext.as_deref()),
            (false, None) if done => ext.map_or_else(|| "File".into(), |x| format!("{} file", x.to_uppercase())),
            (false, None) => "…".into(),
        };
        rows.push(("Kind", if e.is_symlink { format!("Link to {}", kind.to_lowercase()) } else { kind }));
        if let Some(target) = &info.link_target {
            rows.push(("Link target", target.display().to_string()));
        }
        if let Some(location) = &self.location {
            rows.push(("Location", location.clone()));
        }
        if let Some(size) = e.size {
            rows.push(("Size", format!("{} ({} bytes)", human_size(size), thousands(size))));
        } else {
            let text = match slow.contents {
                Some((bytes, items)) => {
                    let items = if items == 1 { "1 item".into() } else { format!("{} items", thousands(items as u64)) };
                    format!("{items}, {}{}", human_size(bytes), if done { "" } else { " …" })
                }
                None if done => "Unknown".into(),
                None => "Calculating…".into(),
            };
            rows.push(("Contents", text));
        }
        for (label, t) in [("Modified", &info.modified), ("Accessed", &info.accessed), ("Created", &info.created)] {
            if let Some(t) = t {
                rows.push((label, t.clone()));
            }
        }
        if let Some(mode) = info.mode {
            rows.push(("Permissions", permissions(mode)));
        }
        if let Some((user, group)) = &info.owner {
            rows.push(("Owner", format!("{user}, group {group}")));
        }
        rows
    }
}

impl FileExplorer {
    /// What the listing says about `path` (the folder being shown is a folder).
    fn entry_for(&self, path: &Path) -> Entry {
        self.entries.iter().find(|e| e.path == path).cloned().unwrap_or_else(|| {
            let name = path.file_name().map_or_else(|| self.shown_path(path), |n| n.to_string_lossy().into_owned());
            Entry::new(name, path.to_path_buf(), true, None, false, false)
        })
    }

    /// Open Properties for the single target, or for the folder being shown (`folder`, or
    /// when several items are selected).
    pub fn show_properties(&mut self, folder: bool) {
        let targets = self.targets();
        let path = match targets.as_slice() {
            [one] if !folder => one.clone(),
            _ => self.dir.clone(),
        };
        self.pending_properties = Some(path);
    }

    /// Open a Properties request from this frame, then draw the dialog. Enter applies a new
    /// name and closes; Escape or a tap outside closes without renaming.
    pub(in crate::file_explorer) fn properties_dialog(&mut self, ctx: &egui::Context, pane: PaneId, c: &Theme) {
        // The key that opened the dialog (Alt+Enter) mustn't also close it.
        let just_opened = self.pending_properties.is_some();
        if let Some(path) = self.pending_properties.take() {
            // A file here is read right away; one on a host can't be without a trip there.
            self.properties = if self.backend.is_remote() {
                let location = path.parent().map(|p| self.shown_path(p));
                Some(Properties::open_in_background(ctx, self.backend.clone(), self.entry_for(&path), location))
            } else {
                Properties::open(ctx, path)
            };
        }
        let Some(mut props) = self.properties.take() else { return };
        props.poll();
        let s = sizes(self.touch, 1.0);
        // The folder being shown can't be renamed from inside itself.
        let editable = props.path != self.dir;
        let changed = editable && props.name.trim() != props.entry.name;
        let (mut confirm, mut cancel) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if just_opened {
            (confirm, cancel) = (false, false);
        }
        let touch = self.touch;
        // A file on the host can be downloaded to this device from here too.
        let download = self.entries.iter().position(|e| e.path == props.path).filter(|&i| self.can_download(i));
        let mut download_clicked = false;
        let rows = props.rows();
        let frame = egui::Frame::popup(&ctx.style()).fill(c.card).corner_radius(12).inner_margin(18.0);
        let mat = Material::THICK.tinted(c.card.gamma_multiply(0.6));
        let modal = egui::Modal::new(Id::new(("files-properties", pane))).frame(egui::Frame::NONE).show(ctx, |ui| {
            egui_glass::show(ui, frame, &mat, |ui| {
                ui.set_width(380.0f32.min(ctx.content_rect().width() - 48.0));
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(40.0, 36.0), Sense::hover());
                    let size = if props.entry.is_dir { Vec2::new(36.0, 29.0) } else { Vec2::splat(34.0) };
                    paint_icon(ui.painter(), egui::Rect::from_center_size(r.center(), size), &props.entry, 1.0, c, true, false);
                    ui.add_space(6.0);
                    let field = egui::TextEdit::singleline(&mut props.name)
                        .font(egui::FontId::proportional(s.font + 2.0))
                        .text_color(c.text_bright)
                        .desired_width(f32::INFINITY)
                        .margin(Vec2::new(8.0, 6.0))
                        .interactive(editable);
                    ui.add(field);
                });
                ui.add_space(12.0);
                egui::Grid::new(("files-properties-grid", pane)).num_columns(2).spacing([16.0, 7.0]).show(ui, |ui| {
                    for (label, value) in &rows {
                        ui.label(RichText::new(*label).size(s.font).color(c.text_dim));
                        ui.add(egui::Label::new(RichText::new(value).size(s.font).color(c.text)).wrap());
                        ui.end_row();
                    }
                });
                ui.add_space(16.0);
                let button = |label: &str, fill: Color32, text: Color32| {
                    egui::Button::new(RichText::new(label).size(s.font).color(text))
                        .fill(fill)
                        .corner_radius(s.button / 2.0)
                        .min_size(Vec2::new(if touch { 110.0 } else { 88.0 }, s.button))
                };
                // A row just as tall as the buttons (a bare right-to-left layout would take all
                // the height the modal offers, and the modal would grow to fill the window).
                let row = Vec2::new(ui.available_width(), s.button);
                ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if changed {
                        confirm |= ui.add(button("Rename", ACCENT, Color32::WHITE)).clicked();
                        ui.add_space(6.0);
                        cancel |= ui.add(button("Cancel", Color32::from_white_alpha(18), c.text_bright)).clicked();
                    } else {
                        cancel |= ui.add(button("Close", Color32::from_white_alpha(18), c.text_bright)).clicked();
                        if download.is_some() {
                            ui.add_space(6.0);
                            download_clicked = ui.add(button("Download", ACCENT, Color32::WHITE)).clicked();
                        }
                    }
                });
            })
            .inner
        });
        cancel |= modal.backdrop_response.clicked();
        if cancel {
            return;
        }
        if let (true, Some(i)) = (download_clicked, download) {
            self.download(ctx, i);
            return;
        }
        if confirm {
            if changed {
                let new_name = props.name.trim().to_string();
                match self.rename_item(&props.path, &new_name) {
                    Ok(_) => self.set_status(format!("Renamed to “{new_name}”"), false),
                    Err(e) => {
                        self.set_status(e, true);
                        self.properties = Some(props);
                    }
                }
            }
            return;
        }
        self.properties = Some(props);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_explorer::tests::fixture;
    use std::time::{Duration, Instant};

    /// Poll as frames would until the job is done.
    fn settle(props: &mut Properties) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !props.slow.done {
            assert!(Instant::now() < deadline, "the job never finished");
            std::thread::sleep(Duration::from_millis(1));
            props.poll();
        }
    }

    fn row(props: &Properties, label: &str) -> String {
        props.rows().into_iter().find(|(l, _)| *l == label).unwrap_or_else(|| panic!("no {label} row")).1
    }

    #[test]
    fn a_folder_s_size_comes_in_through_the_job() {
        let dir = fixture("properties-folder");
        let sized = dir.join("beta");
        std::fs::write(sized.join("one"), [0u8; 3]).unwrap();
        std::fs::write(sized.join("two"), [0u8; 4]).unwrap();
        let mut props = Properties::open(&egui::Context::default(), sized).unwrap();
        settle(&mut props);
        assert_eq!(props.slow.contents, Some((7, 2)));
        let contents = row(&props, "Contents");
        assert!(contents.starts_with("2 items, ") && !contents.ends_with(" …"), "{contents}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_s_kind_comes_in_through_the_job() {
        let dir = fixture("properties-file");
        let mut props = Properties::open(&egui::Context::default(), dir.join("zeta.txt")).unwrap();
        settle(&mut props);
        assert_ne!(row(&props, "Kind"), "…");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn closing_stops_the_walk() {
        let dir = fixture("properties-close");
        let props = Properties::open(&egui::Context::default(), dir.clone()).unwrap();
        let stop = props.stop.clone();
        drop(props);
        assert!(stop.load(Ordering::Relaxed));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn permission_bits() {
        assert_eq!(permissions(0o755), "rwxr-xr-x (755)");
        assert_eq!(permissions(0o640), "rw-r----- (640)");
    }

    #[test]
    fn kinds() {
        assert_eq!(kind("image/png", Some("png")), "PNG image (image/png)");
        assert_eq!(kind("application/pdf", Some("pdf")), "PDF document (application/pdf)");
        assert_eq!(kind("application/zip", None), "Archive (application/zip)");
        assert_eq!(kind("application/octet-stream", None), "File (application/octet-stream)");
    }
}
