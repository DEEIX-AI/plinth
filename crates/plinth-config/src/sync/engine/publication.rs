//! 一轮同步只基于一次清单快照。条件写需要原版本，成功后依照回读的版本确认本地基线。
use super::*;

pub(super) struct Publication<'a> {
    remote: &'a dyn RemoteStore,
    key: Option<&'a [u8; 32]>,
    name: &'static str,
    snapshot: Option<RemoteObject>,
}

impl<'a> Publication<'a> {
    pub(super) fn read(
        remote: &'a dyn RemoteStore,
        key: Option<&'a [u8; 32]>,
        baseline: &WorkspaceManifest,
    ) -> Result<(WorkspaceManifest, Self), String> {
        let name = if key.is_some() {
            "manifest.enc"
        } else {
            "manifest.json"
        };
        let snapshot = remote.get_object(name)?;
        let manifest = match &snapshot {
            Some((bytes, _)) => WorkspaceManifest::from_json_bytes(&plaintext(key, bytes)?)?,
            None if baseline.files.is_empty() => WorkspaceManifest::default(),
            None => return Err("Remote manifest missing for an existing workspace".into()),
        };
        Ok((
            manifest,
            Self {
                remote,
                key,
                name,
                snapshot,
            },
        ))
    }

    pub(super) fn exists(&self) -> bool {
        self.snapshot.is_some()
    }

    /// 同时比较完整字节和版本标识，包括清单原先不存在的情况。
    pub(super) fn verify(&self) -> Result<(), String> {
        if self.remote.get_object(self.name)? != self.snapshot {
            return Err("Remote manifest changed during sync".into());
        }
        Ok(())
    }

    /// 新引用的对象包括两端独立产生的同一版本。每个地址只回读一次，不遍历历史对象。
    pub(super) fn verify_objects(
        &self,
        plan: &[(Target<'_>, Action<'_>)],
        manifest: &WorkspaceManifest,
    ) -> Result<(), String> {
        let mut verified = HashSet::new();
        for (target, action) in plan {
            let entry = match action {
                Action::Agree => manifest.files.get(target.rel),
                _ => action.upload(),
            };
            if let Some(entry) = entry
                && verified.insert(&entry.blob_hash)
            {
                fetch_remote_blob(self.remote, self.key, entry)?;
            }
        }
        Ok(())
    }

    pub(super) fn publish(&mut self, next: &WorkspaceManifest) -> Result<(), String> {
        let expected = match &self.snapshot {
            Some((_, Some(tag))) if !tag.trim().is_empty() => Some(tag.as_str()),
            Some(_) => return Err("Remote manifest has no version for conditional write".into()),
            None => None,
        };
        let plain = next.to_json_bytes();
        let payload = match self.key {
            Some(k) => encrypt_blob(k, &plain)?,
            None => plain,
        };
        let receipt = self.remote.put_object(self.name, &payload, expected)?;
        let published = self.remote.get_object(self.name)?;
        if !published.as_ref().is_some_and(|(data, tag)| {
            data == &payload
                && receipt
                    .as_ref()
                    .is_none_or(|id| !id.trim().is_empty() && Some(id) == tag.as_ref())
        }) {
            return Err("Could not confirm published manifest".into());
        }
        self.snapshot = published;
        Ok(())
    }
}
