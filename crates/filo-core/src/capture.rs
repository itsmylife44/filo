use anyhow::Result;
use serde_json::json;

use crate::compaction;
use crate::git;
use crate::schema::{kinds, Event};
use crate::store::Store;

pub fn commit(store: &Store) -> Result<Event> {
    let data = git::head_commit(&store.repo_root)?;
    let ev = Event::new(kinds::COMMIT, "git", serde_json::to_value(&data)?);
    store.append(&ev)?;
    let archived = store.archive_session(&data.short_hash)?;
    if let Err(e) = compaction::compact_session(store, &archived, &data.short_hash) {
        eprintln!("filo: compaction skipped: {e:#}");
    }
    Ok(ev)
}

pub fn branch(store: &Store, prev: &str, new: &str, flag: &str) -> Result<Option<Event>> {
    if flag != "1" {
        return Ok(None);
    }
    let to = git::current_branch(&store.repo_root).unwrap_or_else(|_| "HEAD".to_string());
    let ev = Event::new(
        kinds::BRANCH,
        "git",
        json!({"from": prev, "to": to, "head": new}),
    );
    store.append(&ev)?;
    Ok(Some(ev))
}
