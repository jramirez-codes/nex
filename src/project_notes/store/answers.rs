//! What a host's answers to the note requests hold.

use std::io;
use std::path::PathBuf;

use nex_host::notes::Saved;
use nex_host::proto::Response;

use crate::project_notes::Note;

/// What a `NoteList` answer holds, for each of `dirs` in the order asked.
pub(super) fn folders_of(dirs: &[PathBuf], response: Response) -> io::Result<Vec<(PathBuf, io::Result<Vec<Note>>)>> {
    let folders = response.folders.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "nex-host sent no folders: it is too old for notes"))?;
    let mut folders = folders.into_iter();
    Ok(dirs
        .iter()
        .map(|dir| {
            let notes = match folders.next() {
                Some(folder) => match folder.error {
                    Some(e) => Err(io::Error::other(e)),
                    None => Ok(folder.notes),
                },
                None => Err(io::Error::other("nex-host didn't list this folder")),
            };
            (dir.clone(), notes)
        })
        .collect())
}

/// What a `NoteMake` answer holds: the note, and the text its file holds (`sent` when the
/// answer has none).
pub(super) fn made_of(response: Response, sent: Option<&str>) -> io::Result<(Note, String)> {
    let note = response.note.ok_or_else(|| io::Error::other("nex-host sent no note"))?;
    let text = match (response.text, sent) {
        (Some(text), _) => text,
        (None, Some(sent)) => sent.to_string(),
        (None, None) => return Err(io::Error::other("nex-host sent no text")),
    };
    Ok((note, text))
}

/// What a `NoteSave` answer says happened.
pub(super) fn saved_of(response: Response) -> io::Result<Saved> {
    let note = response.note.ok_or_else(|| io::Error::other("nex-host sent no note"))?;
    if response.changed {
        let text = response.text.ok_or_else(|| io::Error::other("nex-host sent no text"))?;
        Ok(Saved::Changed { text, note })
    } else {
        Ok(Saved::Written(note))
    }
}
