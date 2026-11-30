//! [`SqliteStore`]: the index in one SQLite file (rusqlite, bundled), in WAL mode, with indexes
//! on the columns lookups use. `PRAGMA user_version` holds [`SCHEMA_VERSION`]; an index of
//! another version is a cache of the repository, so it is deleted and built again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::model::{Edge, EdgeKind, FileIndex, FileRecord, Node, NodeKey, NodeKind, RawRef, Span};
use crate::store::{Store, StoreCounts};
use crate::{Error, Result};

/// Bump when the tables change: an index of another version is rebuilt, not misread.
pub const SCHEMA_VERSION: i64 = 2;

/// The `meta` key set while the edges are older than the files (see `Store::edges_stale`).
const EDGES_STALE: &str = "edges_stale";

const SCHEMA: &str = "
CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE files (
    path TEXT PRIMARY KEY,
    lang TEXT NOT NULL,
    hash TEXT NOT NULL,
    extractor TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    lines INTEGER NOT NULL
);
CREATE TABLE nodes (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    qual_name TEXT NOT NULL,
    file TEXT NOT NULL,
    start_line INTEGER NOT NULL,
    end_line INTEGER NOT NULL,
    start_byte INTEGER NOT NULL,
    end_byte INTEGER NOT NULL,
    signature TEXT NOT NULL,
    doc TEXT
);
CREATE INDEX nodes_name ON nodes(name);
CREATE INDEX nodes_qual_name ON nodes(qual_name);
CREATE INDEX nodes_file ON nodes(file);
CREATE TABLE refs (
    kind TEXT NOT NULL,
    from_id TEXT NOT NULL,
    name TEXT NOT NULL,
    qualifier TEXT,
    file TEXT NOT NULL,
    line INTEGER NOT NULL
);
CREATE INDEX refs_file ON refs(file);
CREATE TABLE edges (
    kind TEXT NOT NULL,
    from_id TEXT NOT NULL,
    to_id TEXT NOT NULL,
    confidence REAL NOT NULL
);
CREATE INDEX edges_from ON edges(from_id);
CREATE INDEX edges_to ON edges(to_id);
";

const FILE_COLUMNS: &str = "path, lang, hash, extractor, bytes, lines";

const NODE_COLUMNS: &str = "id, kind, name, qual_name, file, start_line, end_line, start_byte, end_byte, signature, doc";

/// The index in SQLite.
pub struct SqliteStore {
    conn: Connection,
    root: PathBuf,
}

impl SqliteStore {
    /// Open (creating it and its directory if needed) the index at `db` for the repository at
    /// `root`. An index of another schema version is deleted and created afresh. A directory
    /// named [`DEFAULT_DIR`](crate::store::DEFAULT_DIR) gets a `.gitignore` of `*`.
    pub fn open(root: &Path, db: &Path) -> Result<Self> {
        if let Some(dir) = db.parent() {
            std::fs::create_dir_all(dir)?;
            let ignore = dir.join(".gitignore");
            if dir.file_name().is_some_and(|n| n == crate::store::DEFAULT_DIR) && !ignore.exists() {
                std::fs::write(ignore, "*\n")?;
            }
        }
        match Self::open_file(root, db) {
            Err(Error::SchemaVersion { .. }) => {
                for suffix in ["", "-wal", "-shm"] {
                    let mut path = db.as_os_str().to_owned();
                    path.push(suffix);
                    match std::fs::remove_file(&path) {
                        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                        _ => {}
                    }
                }
                Self::open_file(root, db)
            }
            other => other,
        }
    }

    fn open_file(root: &Path, db: &Path) -> Result<Self> {
        let conn = Connection::open(db)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn, root)
    }

    /// A throwaway index in memory (for tests).
    pub fn open_in_memory(root: &Path) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, root)
    }

    fn init(conn: Connection, root: &Path) -> Result<Self> {
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version == 0 {
            conn.execute_batch(SCHEMA)?;
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        } else if version != SCHEMA_VERSION {
            return Err(Error::SchemaVersion { found: version, expected: SCHEMA_VERSION });
        }
        Ok(SqliteStore { conn, root: root.to_path_buf() })
    }

    fn query_nodes(&self, sql: &str, params: impl rusqlite::Params) -> Result<Vec<Node>> {
        let mut stmt = self.conn.prepare_cached(sql)?;
        let rows = stmt.query_map(params, node_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn query_edges(&self, column: &str, id: &str, kind: Option<EdgeKind>, limit: usize) -> Result<Vec<Edge>> {
        let sql = format!(
            "SELECT kind, from_id, to_id, confidence FROM edges
             WHERE {column} = ?1 AND (?2 IS NULL OR kind = ?2)
             ORDER BY confidence DESC, from_id, to_id LIMIT ?3"
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(params![id, kind.map(EdgeKind::as_str), limit as i64], |r| {
            Ok(Edge { kind: edge_kind(&r.get::<_, String>(0)?)?, from: r.get(1)?, to: r.get(2)?, confidence: r.get::<_, f64>(3)? as f32 })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn bad_column(what: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, format!("unknown {what} in the index").into())
}

fn node_kind(s: &str) -> rusqlite::Result<NodeKind> {
    NodeKind::parse(s).ok_or_else(|| bad_column("node kind"))
}

fn edge_kind(s: &str) -> rusqlite::Result<EdgeKind> {
    EdgeKind::parse(s).ok_or_else(|| bad_column("edge kind"))
}

fn node_from_row(r: &Row<'_>) -> rusqlite::Result<Node> {
    Ok(Node {
        id: r.get(0)?,
        kind: node_kind(&r.get::<_, String>(1)?)?,
        name: r.get(2)?,
        qual_name: r.get(3)?,
        file: r.get(4)?,
        span: Span { start_line: r.get(5)?, end_line: r.get(6)?, start_byte: r.get(7)?, end_byte: r.get(8)? },
        signature: r.get(9)?,
        doc: r.get(10)?,
    })
}

fn file_from_row(r: &Row<'_>) -> rusqlite::Result<FileRecord> {
    Ok(FileRecord { path: r.get(0)?, lang: r.get(1)?, hash: r.get(2)?, extractor: r.get(3)?, bytes: r.get::<_, i64>(4)? as u64, lines: r.get(5)? })
}

/// `s` with LIKE's wildcards escaped (with `\`).
fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

impl Store for SqliteStore {
    fn root(&self) -> &Path {
        &self.root
    }

    fn file_records(&self) -> Result<HashMap<String, FileRecord>> {
        let mut stmt = self.conn.prepare_cached(&format!("SELECT {FILE_COLUMNS} FROM files"))?;
        let rows = stmt.query_map([], |r| file_from_row(r).map(|f| (f.path.clone(), f)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn apply(&mut self, upserts: &[FileIndex], removals: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut del_file = tx.prepare_cached("DELETE FROM files WHERE path = ?1")?;
            let mut del_nodes = tx.prepare_cached("DELETE FROM nodes WHERE file = ?1")?;
            let mut del_refs = tx.prepare_cached("DELETE FROM refs WHERE file = ?1")?;
            let paths = upserts.iter().filter_map(|f| f.file.as_ref().map(|r| r.path.as_str())).chain(removals.iter().map(String::as_str));
            for path in paths {
                del_file.execute([path])?;
                del_nodes.execute([path])?;
                del_refs.execute([path])?;
            }
            let mut ins_file = tx.prepare_cached(&format!("INSERT INTO files ({FILE_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"))?;
            let mut ins_node = tx.prepare_cached(&format!(
                "INSERT OR REPLACE INTO nodes ({NODE_COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
            ))?;
            let mut ins_ref = tx.prepare_cached(
                "INSERT INTO refs (kind, from_id, name, qualifier, file, line)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for f in upserts {
                if let Some(r) = &f.file {
                    ins_file.execute(params![r.path, r.lang, r.hash, r.extractor, r.bytes as i64, r.lines])?;
                }
                for n in &f.nodes {
                    ins_node.execute(params![
                        n.id,
                        n.kind.as_str(),
                        n.name,
                        n.qual_name,
                        n.file,
                        n.span.start_line,
                        n.span.end_line,
                        n.span.start_byte,
                        n.span.end_byte,
                        n.signature,
                        n.doc,
                    ])?;
                }
                for r in &f.refs {
                    ins_ref.execute(params![r.kind.as_str(), r.from, r.name, r.qualifier, r.file, r.line])?;
                }
            }
        }
        tx.execute("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, '1')", [EDGES_STALE])?;
        tx.commit()?;
        Ok(())
    }

    fn replace_edges(&mut self, edges: &[Edge]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM edges", [])?;
        {
            let mut ins = tx.prepare_cached("INSERT INTO edges (kind, from_id, to_id, confidence) VALUES (?1, ?2, ?3, ?4)")?;
            for e in edges {
                ins.execute(params![e.kind.as_str(), e.from, e.to, f64::from(e.confidence)])?;
            }
        }
        tx.execute("DELETE FROM meta WHERE key = ?1", [EDGES_STALE])?;
        tx.commit()?;
        Ok(())
    }

    fn edges_stale(&self) -> Result<bool> {
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM meta WHERE key = ?1", [EDGES_STALE], |r| r.get(0))?;
        Ok(n > 0)
    }

    fn node_keys(&self) -> Result<Vec<NodeKey>> {
        let mut stmt = self.conn.prepare_cached("SELECT id, kind, name, qual_name, file FROM nodes ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok(NodeKey { id: r.get(0)?, kind: node_kind(&r.get::<_, String>(1)?)?, name: r.get(2)?, qual_name: r.get(3)?, file: r.get(4)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn raw_refs(&self) -> Result<Vec<RawRef>> {
        let mut stmt = self.conn.prepare_cached("SELECT kind, from_id, name, qualifier, file, line FROM refs ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| {
            Ok(RawRef {
                kind: edge_kind(&r.get::<_, String>(0)?)?,
                from: r.get(1)?,
                name: r.get(2)?,
                qualifier: r.get(3)?,
                file: r.get(4)?,
                line: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn counts(&self) -> Result<StoreCounts> {
        let count = |table: &str| -> Result<usize> {
            let n: i64 = self.conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
            Ok(n as usize)
        };
        Ok(StoreCounts { files: count("files")?, nodes: count("nodes")?, edges: count("edges")? })
    }

    fn files(&self, prefix: Option<&str>, offset: usize, limit: usize) -> Result<Vec<FileRecord>> {
        // Not LIKE: that is case-insensitive, and paths are not.
        let prefix = prefix.unwrap_or("");
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {FILE_COLUMNS} FROM files WHERE substr(path, 1, length(?1)) = ?1
                 ORDER BY path LIMIT ?2 OFFSET ?3"
        ))?;
        let rows = stmt.query_map(params![prefix, limit as i64, offset as i64], file_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn file(&self, path: &str) -> Result<Option<FileRecord>> {
        let mut stmt = self.conn.prepare_cached(&format!("SELECT {FILE_COLUMNS} FROM files WHERE path = ?1"))?;
        Ok(stmt.query_row([path], file_from_row).optional()?)
    }

    fn nodes_in_file(&self, path: &str) -> Result<Vec<Node>> {
        self.query_nodes(&format!("SELECT {NODE_COLUMNS} FROM nodes WHERE file = ?1 ORDER BY start_byte, id"), [path])
    }

    fn node(&self, id: &str) -> Result<Option<Node>> {
        Ok(self.query_nodes(&format!("SELECT {NODE_COLUMNS} FROM nodes WHERE id = ?1"), [id])?.pop())
    }

    fn nodes_named(&self, name: &str, file: Option<&str>, limit: usize) -> Result<Vec<Node>> {
        self.query_nodes(
            &format!(
                "SELECT {NODE_COLUMNS} FROM nodes WHERE (name = ?1 OR qual_name = ?1) AND (?2 IS NULL OR file = ?2)
                 ORDER BY id LIMIT ?3"
            ),
            params![name, file, limit as i64],
        )
    }

    fn search_nodes(&self, pattern: &str, kind: Option<NodeKind>, offset: usize, limit: usize) -> Result<Vec<Node>> {
        let like = format!("%{}%", like_escape(pattern));
        self.query_nodes(
            &format!(
                "SELECT {NODE_COLUMNS} FROM nodes
                 WHERE name LIKE ?1 ESCAPE '\\' AND (?2 IS NULL OR kind = ?2)
                 ORDER BY name, id LIMIT ?3 OFFSET ?4"
            ),
            params![like, kind.map(NodeKind::as_str), limit as i64, offset as i64],
        )
    }

    fn edges_to(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Result<Vec<Edge>> {
        self.query_edges("to_id", id, kind, limit)
    }

    fn edges_from(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Result<Vec<Edge>> {
        self.query_edges("from_id", id, kind, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::node_id;

    fn node(file: &str, qual: &str, kind: NodeKind, start: u32) -> Node {
        let name = qual.rsplit("::").next().unwrap().to_string();
        Node {
            id: node_id(file, qual, 0),
            kind,
            name,
            qual_name: qual.to_string(),
            file: file.to_string(),
            span: Span { start_line: start, end_line: start + 2, start_byte: start * 10, end_byte: start * 10 + 20 },
            signature: format!("fn {qual}()"),
            doc: Some("Docs.".into()),
        }
    }

    fn file(path: &str, hash: &str, nodes: Vec<Node>) -> FileIndex {
        FileIndex {
            file: Some(FileRecord { path: path.into(), lang: "rust".into(), hash: hash.into(), extractor: "x1".into(), bytes: 100, lines: 10 }),
            nodes,
            refs: vec![RawRef {
                kind: EdgeKind::Calls,
                from: node_id(path, "main", 0),
                name: "helper".into(),
                qualifier: None,
                file: path.into(),
                line: 2,
            }],
        }
    }

    #[test]
    fn apply_replaces_a_files_rows_and_removes_others() {
        let mut s = SqliteStore::open_in_memory(Path::new("/repo")).unwrap();
        s.apply(
            &[
                file("src/a.rs", "h1", vec![node("src/a.rs", "main", NodeKind::Function, 1)]),
                file("src/b.rs", "h2", vec![node("src/b.rs", "helper", NodeKind::Function, 1)]),
            ],
            &[],
        )
        .unwrap();
        assert_eq!(s.counts().unwrap(), StoreCounts { files: 2, nodes: 2, edges: 0 });
        assert_eq!(s.raw_refs().unwrap().len(), 2);

        // Reindexing a.rs replaces its rows; removing b.rs drops all of its.
        s.apply(
            &[file("src/a.rs", "h3", vec![node("src/a.rs", "main", NodeKind::Function, 1), node("src/a.rs", "Foo::new", NodeKind::Method, 5)])],
            &["src/b.rs".to_string()],
        )
        .unwrap();
        let records = s.file_records().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records["src/a.rs"].hash, "h3");
        assert_eq!(records["src/a.rs"].extractor, "x1");
        assert_eq!(s.counts().unwrap().nodes, 2);
        assert_eq!(s.raw_refs().unwrap().len(), 1);
        let names: Vec<_> = s.nodes_in_file("src/a.rs").unwrap().into_iter().map(|n| n.qual_name).collect();
        assert_eq!(names, ["main", "Foo::new"]);
    }

    #[test]
    fn lookups() {
        let mut s = SqliteStore::open_in_memory(Path::new("/repo")).unwrap();
        s.apply(
            &[file(
                "src/a.rs",
                "h",
                vec![
                    node("src/a.rs", "Foo", NodeKind::Struct, 1),
                    node("src/a.rs", "Foo::new", NodeKind::Method, 5),
                    node("src/a.rs", "foo_100%", NodeKind::Function, 9),
                ],
            )],
            &[],
        )
        .unwrap();
        let n = s.node("src/a.rs::Foo::new").unwrap().unwrap();
        assert_eq!(n.kind, NodeKind::Method);
        assert_eq!(n.span.start_line, 5);
        assert_eq!(n.doc.as_deref(), Some("Docs."));
        assert!(s.node("nope").unwrap().is_none());
        assert_eq!(s.nodes_named("new", None, 10).unwrap().len(), 1);
        assert_eq!(s.nodes_named("Foo::new", None, 10).unwrap().len(), 1);
        assert_eq!(s.search_nodes("FOO", None, 0, 10).unwrap().len(), 2);
        assert_eq!(s.search_nodes("foo", Some(NodeKind::Struct), 0, 10).unwrap().len(), 1);
        assert_eq!(s.search_nodes("100%", None, 0, 10).unwrap().len(), 1);
        assert_eq!(s.search_nodes("_", None, 0, 10).unwrap().len(), 1);
        assert_eq!(s.search_nodes("foo", None, 1, 1).unwrap().len(), 1);
        assert_eq!(s.files(Some("src/"), 0, 10).unwrap().len(), 1);
        assert_eq!(s.files(Some("lib/"), 0, 10).unwrap().len(), 0);
        assert_eq!(s.files(Some("SRC/"), 0, 10).unwrap().len(), 0, "prefixes are case-sensitive");
        assert_eq!(s.files(Some("src/a"), 0, 10).unwrap().len(), 1);
        assert_eq!(s.file("src/a.rs").unwrap().unwrap().hash, "h");
    }

    #[test]
    fn edges_are_replaced_and_found_both_ways() {
        let mut s = SqliteStore::open_in_memory(Path::new("/repo")).unwrap();
        let e = |from: &str, to: &str, c: f32| Edge { kind: EdgeKind::Calls, from: from.into(), to: to.into(), confidence: c };
        s.replace_edges(&[e("a", "b", 0.5), e("c", "b", 0.9), e("a", "d", 1.0)]).unwrap();
        let to_b = s.edges_to("b", None, 10).unwrap();
        assert_eq!(to_b.iter().map(|e| e.from.as_str()).collect::<Vec<_>>(), ["c", "a"]);
        assert_eq!(s.edges_from("a", Some(EdgeKind::Calls), 10).unwrap().len(), 2);
        assert_eq!(s.edges_from("a", Some(EdgeKind::Implements), 10).unwrap().len(), 0);
        s.replace_edges(&[e("x", "y", 1.0)]).unwrap();
        assert_eq!(s.counts().unwrap().edges, 1);
    }

    #[test]
    fn a_file_index_survives_reopening_and_other_versions_are_rebuilt() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(".nex-context/index.db");
        {
            let mut s = SqliteStore::open(dir.path(), &db).unwrap();
            s.apply(&[file("src/a.rs", "h", vec![])], &[]).unwrap();
        }
        // The index directory keeps itself out of git.
        assert_eq!(std::fs::read_to_string(dir.path().join(".nex-context/.gitignore")).unwrap(), "*\n");
        let s = SqliteStore::open(dir.path(), &db).unwrap();
        assert_eq!(s.counts().unwrap().files, 1);
        drop(s);
        let conn = Connection::open(&db).unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
        drop(conn);
        let s = SqliteStore::open(dir.path(), &db).unwrap();
        assert_eq!(s.counts().unwrap().files, 0, "an index of another version starts over");
        let version: i64 = s.conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    #[test]
    fn a_db_outside_the_default_dir_gets_no_gitignore() {
        let dir = tempfile::tempdir().unwrap();
        SqliteStore::open(dir.path(), &dir.path().join("elsewhere/i.db")).unwrap();
        assert!(!dir.path().join("elsewhere/.gitignore").exists());
    }

    #[test]
    fn edges_are_stale_from_apply_until_replace_edges() {
        let mut s = SqliteStore::open_in_memory(Path::new("/repo")).unwrap();
        assert!(!s.edges_stale().unwrap());
        s.apply(&[file("src/a.rs", "h", vec![])], &[]).unwrap();
        assert!(s.edges_stale().unwrap());
        s.replace_edges(&[]).unwrap();
        assert!(!s.edges_stale().unwrap());
    }

    #[test]
    fn nodes_named_filters_by_file_before_the_limit() {
        let mut s = SqliteStore::open_in_memory(Path::new("/repo")).unwrap();
        s.apply(
            &[
                file("src/a.rs", "h", vec![node("src/a.rs", "new", NodeKind::Function, 1)]),
                file("src/b.rs", "h", vec![node("src/b.rs", "new", NodeKind::Function, 1)]),
            ],
            &[],
        )
        .unwrap();
        let found = s.nodes_named("new", Some("src/b.rs"), 1).unwrap();
        assert_eq!(found.iter().map(|n| n.file.as_str()).collect::<Vec<_>>(), ["src/b.rs"]);
        assert_eq!(s.nodes_named("new", None, 10).unwrap().len(), 2);
    }
}
