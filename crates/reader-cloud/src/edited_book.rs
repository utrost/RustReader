//! Store every completed remote mutation before attempting the next one.
use super::{Account, Entry, Result};
use std::fs::File;

pub struct EditedCopy<'a> {
    pub snapshot: &'a File,
    pub downloaded_digest: &'a str,
    pub edited_digest: &'a str,
    pub rename_to: Option<&'a str>,
}

impl Account {
    pub fn sync_edited(
        &self,
        selected: &Entry,
        saved_tag: &str,
        copy: EditedCopy<'_>,
        checkpoint: impl FnMut(&Entry) -> Result<()>,
    ) -> Result<String> {
        let entry = self.refresh(selected)?;
        if entry.etag != saved_tag || saved_tag.is_empty() {
            return Err("The remote book changed. Download and review it before syncing.".into());
        }
        exchange(
            entry,
            copy.downloaded_digest != copy.edited_digest,
            copy.rename_to,
            |e| self.upload(&e.href, &e.etag, copy.snapshot),
            |e, name| self.rename(e, name),
            |e| self.verified_revision(e, copy.edited_digest),
            checkpoint,
        )
    }
}
fn exchange(
    mut e: Entry,
    changed: bool,
    name: Option<&str>,
    upload: impl FnOnce(&Entry) -> Result<String>,
    rename: impl FnOnce(&Entry, &str) -> Result<Entry>,
    verify: impl Fn(&Entry) -> Result<String>,
    mut checkpoint: impl FnMut(&Entry) -> Result<()>,
) -> Result<String> {
    if changed {
        e.etag = upload(&e)?;
        checkpoint(&e)
            .map_err(|err| format!("Uploaded, but could not save the new revision: {err}"))?;
        e.etag = verify(&e).map_err(|err| format!("Uploaded under the original name. {err}"))?;
        checkpoint(&e)?;
    }
    if let Some(name) = name.filter(|name| *name != e.name) {
        e = rename(&e, name).map_err(|err| {
            if changed {
                format!("Edits uploaded under the original name. {err}")
            } else {
                err
            }
        })?;
        checkpoint(&e).map_err(|err| {
            format!("Renamed on Nextcloud, but could not store the new location: {err}")
        })?;
        e.etag = verify(&e).map_err(|err| format!("Renamed to {name}. {err}"))?;
        checkpoint(&e)?;
        return Ok(format!("Uploaded as {name} on Nextcloud."));
    }
    if changed {
        Ok(format!("Uploaded {} to Nextcloud.", e.name))
    } else {
        checkpoint(&e)?;
        Ok("The local and downloaded copies already match.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry() -> Entry {
        Entry {
            file_id: Some(1),
            href: "/a.pdf".into(),
            name: "a.pdf".into(),
            etag: "old".into(),
            bytes: None,
            folder: false,
        }
    }
    #[test]
    fn retry_after_failed_move_only_renames_the_uploaded_revision() {
        let mut saved = entry();
        let err = exchange(
            saved.clone(),
            true,
            Some("b.pdf"),
            |_| Ok("put".into()),
            |_, _| Err("occupied".into()),
            |e| Ok(e.etag.clone()),
            |e| {
                saved = e.clone();
                Ok(())
            },
        )
        .unwrap_err();
        assert!(err.contains("original name"));
        assert_eq!(saved.etag, "put");
        exchange(
            saved.clone(),
            false,
            Some("b.pdf"),
            |_| panic!("repeated upload"),
            |e, name| {
                assert_eq!(e.etag, "put");
                Ok(Entry {
                    name: name.to_owned(),
                    etag: "moved".into(),
                    ..e.clone()
                })
            },
            |e| Ok(e.etag.clone()),
            |e| {
                saved = e.clone();
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(saved.name, "b.pdf");
        assert_eq!(saved.etag, "moved");
    }
    #[test]
    fn failed_checkpoint_stops_the_next_remote_mutation() {
        let err = exchange(
            entry(),
            true,
            Some("b.pdf"),
            |_| Ok("uploaded".into()),
            |_, _| panic!("renamed"),
            |_| panic!("verified"),
            |_| Err("disk full".into()),
        )
        .unwrap_err();
        assert!(err.contains("Uploaded") && err.contains("disk full"));
    }
}
