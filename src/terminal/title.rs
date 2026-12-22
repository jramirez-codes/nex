//! The pane's label: what it is built from, when it is built again, and reading it.

use super::Terminal;

impl Terminal {
    /// Build the label again, after a change to something it is made of.
    pub(super) fn rebuild_title(&mut self) {
        #[cfg(test)]
        {
            self.title_builds += 1;
        }
        self.title = compose_title(self.osc_title.as_deref(), &self.osc_title_owner, &self.process, self.cwd.as_deref());
    }

    /// The label shown in pane headers, e.g. "Node ~/Sites/rex-snake": the title the
    /// foreground program set, else its name and directory. Kept up to date as those change,
    /// so this only hands out the stored text.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Label the terminal `title` until something it is built from changes (for tests).
    #[cfg(test)]
    pub fn set_title(&mut self, title: &str) {
        title.clone_into(&mut self.title);
    }
}

/// A terminal's label (see [`Terminal::title`]): the program's own title while the process
/// that set it (`osc_title_owner`) is still the foreground one, else `Process ~/dir`.
pub(super) fn compose_title(osc_title: Option<&str>, osc_title_owner: &str, process: &str, cwd: Option<&std::path::Path>) -> String {
    if let Some(t) = osc_title.filter(|t| !t.trim().is_empty())
        && osc_title_owner == process
    {
        return t.to_string();
    }
    let mut name = process.to_string();
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    match cwd {
        Some(cwd) => format!("{name} {}", crate::uri::tilde(cwd)),
        None => name,
    }
}
