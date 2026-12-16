//! Files dropped or pasted into a pane running `ssh`: copied to the remote host on a worker
//! thread (see `crate::remote`), then their remote paths typed into the pane. When the host
//! wants a password, nex offers once to turn on connection sharing (see `sharing`), so later
//! uploads reuse the pane's login. In a pane on a host nex connects to itself, a pasted image is
//! uploaded over that connection.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::jobs::Jobs;
use crate::pane::PaneId;
use crate::platform::{self, ClipboardFiles, PastedImage};
use crate::remote::exec::Transport;
use crate::remote::ssh::host::RemoteHost;
use crate::remote::{self, RemoteError, SshTarget};
use crate::ui::toast::Toast;

use crate::app::App;
use crate::app::ssh::sharing::LoginHelp;

/// Uploads on their way, each with what to do once it's done.
pub(in crate::app) type Uploads = Jobs<Result<Vec<String>, RemoteError>, Upload>;

/// An upload on its way to a pane's remote host.
pub(in crate::app) struct Upload {
    pane: PaneId,
    host: String,
    /// What was sent, typed instead if the upload fails (none for a pasted image, whose
    /// local copy is only a temp file).
    fallback: Vec<PathBuf>,
    /// The temp file a pasted image was saved to, removed once the upload is done.
    temp: Option<PathBuf>,
}

/// Whether a paste uploads the clipboard's image instead of pasting text: in a pane whose host
/// nex can upload to, an image on the clipboard wins over text, as on the desktop (where copied
/// files and images upload before any text is pasted).
pub(in crate::app) fn paste_uploads_image(uploads_on: bool, on_host: bool, has_image: bool) -> bool {
    uploads_on && on_host && has_image
}

impl App {
    /// The host pane `id` is connected to with `ssh`, if uploads are on and it is.
    pub(in crate::app) fn ssh_target(&mut self, id: PaneId) -> Option<SshTarget> {
        if !self.cfg.ssh_upload {
            return None;
        }
        self.panes.terminal_mut(id)?.ssh_target()
    }

    /// The host pane `id` is on, if it's a terminal on nex's own connection.
    pub(in crate::app) fn pane_host(&mut self, id: PaneId) -> Option<Arc<RemoteHost>> {
        self.panes.terminal_mut(id)?.remote.as_ref().map(|r| r.host.clone())
    }

    /// The clipboard's image pasted into a pane on a host: read and copied there.
    pub(in crate::app) fn upload_clipboard_image(&mut self, ctx: &egui::Context, pane: PaneId, host: Arc<RemoteHost>) {
        self.start_image_upload(ctx, pane, host, || match platform::clipboard_image() {
            Ok(Some(image)) => Ok(image),
            Ok(None) => Err("the clipboard no longer holds an image".into()),
            Err(e) => Err(RemoteError::Other(format!("couldn't read the image: {e}"))),
        });
    }

    /// An image already in hand (from the on-screen keyboard), copied to a pane's host.
    pub(in crate::app) fn upload_image(&mut self, ctx: &egui::Context, pane: PaneId, host: Arc<RemoteHost>, image: PastedImage) {
        self.start_image_upload(ctx, pane, host, move || Ok(image));
    }

    /// Upload the image `read` returns to `host`, both on a worker thread.
    fn start_image_upload(
        &mut self,
        ctx: &egui::Context,
        pane: PaneId,
        host: Arc<RemoteHost>,
        read: impl FnOnce() -> Result<PastedImage, RemoteError> + Send + 'static,
    ) {
        let t = Transport::Nex(host);
        let label = t.label();
        self.chrome.toast = Some(Toast::new(ctx, format!("Uploading image to {label}…")));
        let up = Upload { pane, host: label, fallback: Vec::new(), temp: None };
        self.ssh.uploads.push("nex-upload", ctx.clone(), up, move || {
            let image = read()?;
            remote::upload_bytes(&t, &image.name, &image.bytes).map(|path| vec![path])
        });
    }

    /// Files dropped on a terminal: their paths typed, or, in an `ssh` session, copied to the
    /// remote host and the remote paths typed.
    pub(in crate::app) fn insert_or_upload(&mut self, ctx: &egui::Context, id: PaneId, paths: Vec<PathBuf>) {
        match self.ssh_target(id) {
            Some(target) => self.start_upload(ctx, id, target, paths.clone(), paths, None),
            None => self.insert_paths(id, &paths),
        }
    }

    /// Files or an image pasted into an `ssh` session: copied to the remote host.
    pub(in crate::app) fn upload_clipboard(&mut self, ctx: &egui::Context, id: PaneId, target: SshTarget, files: ClipboardFiles) {
        match files {
            ClipboardFiles::Paths(paths) => self.start_upload(ctx, id, target, paths.clone(), paths, None),
            ClipboardFiles::Png(png) => match remote::save_png(&png) {
                Ok(path) => self.start_upload(ctx, id, target, vec![path.clone()], Vec::new(), Some(path)),
                Err(e) => self.chrome.toast = Some(Toast::long(ctx, format!("Couldn't save the image: {e}"))),
            },
        }
    }

    fn start_upload(
        &mut self,
        ctx: &egui::Context,
        pane: PaneId,
        target: SshTarget,
        paths: Vec<PathBuf>,
        fallback: Vec<PathBuf>,
        temp: Option<PathBuf>,
    ) {
        let host = target.host().to_string();
        let what = match (temp.is_some(), paths.len()) {
            (true, _) => "image".to_string(),
            (false, 1) => "1 file".to_string(),
            (false, n) => format!("{n} files"),
        };
        self.chrome.toast = Some(Toast::new(ctx, format!("Uploading {what} to {host}…")));
        let up = Upload { pane, host, fallback, temp };
        self.ssh.uploads.push("nex-upload", ctx.clone(), up, move || remote::upload(&target, &paths));
    }

    /// Type the remote paths of finished uploads into their panes.
    pub(in crate::app) fn poll_uploads(&mut self, ctx: &egui::Context) {
        if self.ssh.uploads.is_empty() {
            return;
        }
        for (up, result) in self.ssh.uploads.poll() {
            let result = result.unwrap_or_else(|| Err("the upload stopped".into()));
            if let Some(temp) = &up.temp {
                remote::remove_saved(temp);
            }
            match result {
                Ok(remote_paths) => {
                    if let Some(t) = self.panes.terminal_mut(up.pane) {
                        t.paste(&format!("{} ", remote_paths.join(" ")));
                    }
                    self.chrome.toast = Some(Toast::new(ctx, format!("Uploaded to {}", up.host)));
                }
                Err(e) => {
                    self.upload_failed(ctx, &up.host, e);
                    if !up.fallback.is_empty() {
                        self.insert_paths(up.pane, &up.fallback);
                    }
                }
            }
        }
        if !self.ssh.uploads.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn upload_failed(&mut self, ctx: &egui::Context, host: &str, e: RemoteError) {
        let msg = match e {
            RemoteError::Other(e) => format!("Couldn't upload to {host}: {e}"),
            RemoteError::NeedsLogin => match self.login_help(host, "Drop the file again") {
                LoginHelp::LogInAgain => {
                    format!("Couldn't upload: log out of {host} (type exit) and ssh back in, then drop the file again.")
                }
                LoginHelp::Offered => return,
                LoginHelp::None => format!("Couldn't upload: {host} needs a password, and the upload can't type one."),
            },
        };
        self.chrome.toast = Some(Toast::long(ctx, msg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_wins_over_text_on_a_host() {
        assert!(paste_uploads_image(true, true, true));
    }

    #[test]
    fn nothing_uploads_without_an_image_a_host_or_uploads_on() {
        assert!(!paste_uploads_image(false, true, true));
        assert!(!paste_uploads_image(true, false, true));
        assert!(!paste_uploads_image(true, true, false));
    }
}
