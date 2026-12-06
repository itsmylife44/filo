use std::fs;
use std::sync::Once;

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::schema::Event;
use crate::store::Store;

/// Dimensionality of the local embedding vectors.
pub const DIM: usize = 256;

/// A decision-log search result with its vector distance.
#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    /// Event id.
    pub id: String,
    /// Event kind (`decision` or `discarded`).
    pub kind: String,
    /// Decision text.
    pub text: String,
    /// Rationale, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Event timestamp (RFC 3339).
    pub ts: String,
    /// Distance to the query vector (lower is closer).
    pub distance: f64,
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Embed text into a normalized [`DIM`]-dimensional vector via deterministic
/// feature hashing (words + character 3-grams). Fully offline.
pub fn embed(text: &str) -> Vec<f32> {
    let mut v = vec![0f32; DIM];
    let lower = text.to_lowercase();
    for tok in lower.split(|c: char| !c.is_alphanumeric()) {
        let chars: Vec<char> = tok.chars().collect();
        if chars.len() < 2 {
            continue;
        }
        let h = fnv1a(tok.as_bytes());
        v[(h % DIM as u64) as usize] += 1.0;
        if chars.len() >= 3 {
            for w in chars.windows(3) {
                let g: String = w.iter().collect();
                let gh = fnv1a(g.as_bytes());
                v[(gh % DIM as u64) as usize] += 0.5;
            }
        }
    }
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

static VEC_INIT: Once = Once::new();

fn register_vec() {
    // SAFETY: `sqlite3_vec_init` is the sqlite-vec extension entry point and has the
    // standard SQLite extension-init ABI `(db, errMsg, api) -> i32`. We erase its
    // concrete fn-item type to a bare pointer and transmute to the fn-pointer type
    // `sqlite3_auto_extension` expects; SQLite calls it with the real arguments, so
    // the ABI matches. The pointer is a valid static function, and registration runs
    // exactly once (Once) before any connection is opened.
    VEC_INIT.call_once(|| unsafe {
        rusqlite::ffi::sqlite3_auto_extension(Some(std::mem::transmute::<
            *const (),
            unsafe extern "C" fn(
                *mut rusqlite::ffi::sqlite3,
                *mut *mut std::os::raw::c_char,
                *const rusqlite::ffi::sqlite3_api_routines,
            ) -> i32,
        >(
            sqlite_vec::sqlite3_vec_init as *const ()
        )));
    });
}

fn content_hash(events: &[Event]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for e in events {
        if let Ok(s) = serde_json::to_string(e) {
            for b in s.as_bytes() {
                h ^= *b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        }
    }
    format!("{h:016x}")
}

/// Path to the sqlite-vec index file (gitignored, rebuildable).
pub fn index_path(store: &Store) -> std::path::PathBuf {
    store.filo_dir().join("index").join("decisions.sqlite")
}

/// Open the index, rebuilding it automatically when the decision log changed.
pub fn open_index(store: &Store) -> Result<Connection> {
    register_vec();
    let path = index_path(store);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(&path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
         CREATE TABLE IF NOT EXISTS decisions_meta(rowid INTEGER PRIMARY KEY, id TEXT, ts TEXT, kind TEXT, text TEXT, reason TEXT);
         CREATE VIRTUAL TABLE IF NOT EXISTS vec_decisions USING vec0(embedding float[256]);",
    )?;
    let events = store.decisions()?;
    let hash = content_hash(&events);
    let stored: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key='content_hash'", [], |r| {
            r.get(0)
        })
        .optional()?;
    if stored.as_deref() != Some(hash.as_str()) {
        rebuild(&conn, &events)?;
        conn.execute(
            "INSERT INTO meta(key,value) VALUES('content_hash',?1)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![hash],
        )?;
    }
    Ok(conn)
}

/// Re-embed and reinsert all decision events into the index (transactional).
pub fn rebuild(conn: &Connection, events: &[Event]) -> Result<()> {
    conn.execute_batch("BEGIN; DELETE FROM vec_decisions; DELETE FROM decisions_meta;")?;
    {
        let mut ins_meta = conn.prepare(
            "INSERT INTO decisions_meta(rowid,id,ts,kind,text,reason) VALUES(?1,?2,?3,?4,?5,?6)",
        )?;
        let mut ins_vec =
            conn.prepare("INSERT INTO vec_decisions(rowid,embedding) VALUES(?1,?2)")?;
        for (i, e) in events.iter().enumerate() {
            let rowid = (i + 1) as i64;
            let text = e.text();
            let reason = e.reason();
            let emb = embed(&format!("{text} {}", reason.as_deref().unwrap_or("")));
            ins_meta.execute(params![
                rowid,
                e.id,
                e.ts.to_rfc3339(),
                e.kind,
                text,
                reason
            ])?;
            ins_vec.execute(params![rowid, serde_json::to_string(&emb)?])?;
        }
    }
    conn.execute_batch("COMMIT")?;
    Ok(())
}

/// KNN search over the decision log; returns up to `limit` closest hits.
pub fn search(conn: &Connection, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
    let emb = embed(query);
    if emb.iter().all(|x| *x == 0.0) {
        return Ok(Vec::new());
    }
    let json = serde_json::to_string(&emb)?;
    let mut stmt = conn.prepare(
        "SELECT rowid, distance FROM vec_decisions WHERE embedding MATCH ?1 AND k = ?2 ORDER BY distance",
    )?;
    let rows: Vec<(i64, f64)> = stmt
        .query_map(params![json, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (rowid, distance) in rows {
        let hit = conn.query_row(
            "SELECT id,ts,kind,text,reason FROM decisions_meta WHERE rowid=?1",
            params![rowid],
            |r| {
                Ok(SearchHit {
                    id: r.get(0)?,
                    ts: r.get(1)?,
                    kind: r.get(2)?,
                    text: r.get(3)?,
                    reason: r.get(4)?,
                    distance,
                })
            },
        )?;
        out.push(hit);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedding_is_normalized_and_deterministic() {
        let a = embed("use SQLite for the vector index");
        let b = embed("use SQLite for the vector index");
        assert_eq!(a, b);
        let norm: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
        assert!(embed("").iter().all(|x| *x == 0.0));
    }

    #[test]
    fn similar_texts_closer_than_unrelated() {
        let q = embed("sqlite vector index");
        let near = embed("use SQLite for the vector index local-first");
        let far = embed("authenticate agents with local API tokens");
        let dist =
            |a: &[f32], b: &[f32]| -> f32 { a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum() };
        assert!(dist(&q, &near) < dist(&q, &far));
    }
}
