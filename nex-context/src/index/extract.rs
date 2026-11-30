//! One file → [`FileIndex`]: parse it with its language's grammar, run its tags query, and turn
//! the captures into nodes (nested into qualified names by their byte ranges) and raw references.

use crate::Result;
use crate::lang::Language;
use crate::model::FileIndex;

/// blake3 of `src`, hex.
pub fn content_hash(src: &[u8]) -> String {
    blake3::hash(src).to_hex().to_string()
}

/// Extract the file at repository-relative path `rel` with contents `src`.
///
/// STUB: returns only the file record (no nodes or references) until the indexing change fills
/// it in.
pub fn extract(rel: &str, src: &[u8], lang: &dyn Language) -> Result<FileIndex> {
    Ok(FileIndex {
        file: Some(crate::model::FileRecord {
            path: rel.to_string(),
            lang: lang.id().to_string(),
            hash: content_hash(src),
            bytes: src.len() as u64,
            lines: src.split(|&b| b == b'\n').count() as u32,
        }),
        nodes: Vec::new(),
        refs: Vec::new(),
    })
}
