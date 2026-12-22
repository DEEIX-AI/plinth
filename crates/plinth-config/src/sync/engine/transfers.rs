//! 一轮同步内共享已校验的下载内容。发布前的远端复核始终绕过这个缓存。
use super::*;
use std::borrow::Cow;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Seek, SeekFrom, Write};
use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
const MEMORY_LIMIT: usize = 8 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Transfers {
    downloaded: HashMap<String, Payload>,
    #[cfg(not(target_arch = "wasm32"))]
    resident: usize,
    #[cfg(not(target_arch = "wasm32"))]
    scratch: Option<Rc<std::fs::File>>,
}

#[derive(Clone)]
pub(super) enum Payload {
    Memory(Rc<Vec<u8>>),
    #[cfg(not(target_arch = "wasm32"))]
    Stored {
        file: Rc<std::fs::File>,
        offset: u64,
        len: usize,
        digest: [u8; 32],
    },
}

impl Payload {
    fn len(&self) -> usize {
        match self {
            Self::Memory(bytes) => bytes.len(),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Stored { len, .. } => *len,
        }
    }

    pub(super) fn bytes(&self) -> io::Result<Cow<'_, [u8]>> {
        match self {
            Self::Memory(bytes) => Ok(Cow::Borrowed(bytes.as_slice())),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Stored {
                file,
                offset,
                len,
                digest,
            } => {
                let mut reader = file.as_ref();
                reader.seek(SeekFrom::Start(*offset))?;
                let mut bytes = vec![0; *len];
                reader.read_exact(&mut bytes)?;
                if Sha256::digest(&bytes).as_slice() != digest {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Invalid sync buffer",
                    ));
                }
                Ok(Cow::Owned(bytes))
            }
        }
    }
}

impl Transfers {
    pub(super) fn fetch(
        &mut self,
        remote: &dyn RemoteStore,
        key: Option<&[u8; 32]>,
        entry: &ManifestEntry,
    ) -> Result<Payload, PrepareError> {
        if let Some(payload) = self.downloaded.get(&entry.blob_hash) {
            if payload.len() as u64 != entry.size {
                return Err(PrepareError::Remote(format!(
                    "Content mismatch for {}",
                    entry.blob_hash
                )));
            }
            return Ok(payload.clone());
        }
        let bytes = fetch_remote_blob(remote, key, entry).map_err(PrepareError::Remote)?;
        let payload = self.store(bytes).map_err(PrepareError::Local)?;
        self.downloaded
            .insert(entry.blob_hash.clone(), payload.clone());
        Ok(payload)
    }

    pub(super) fn store(&mut self, bytes: Vec<u8>) -> io::Result<Payload> {
        // 只约束计划保留的正文。活动对象、三方合并与清单元数据另计。
        #[cfg(not(target_arch = "wasm32"))]
        {
            if bytes.capacity() > MEMORY_LIMIT - self.resident {
                let file = match &self.scratch {
                    Some(file) => Rc::clone(file),
                    None => {
                        let file = Rc::new(plinth_backend::local::scratch_file()?);
                        self.scratch = Some(Rc::clone(&file));
                        file
                    }
                };
                let mut writer = file.as_ref();
                let offset = writer.seek(SeekFrom::End(0))?;
                writer.write_all(&bytes)?;
                return Ok(Payload::Stored {
                    file,
                    offset,
                    len: bytes.len(),
                    digest: Sha256::digest(&bytes).into(),
                });
            }
            self.resident += bytes.capacity();
        }
        Ok(Payload::Memory(Rc::new(bytes)))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_cache_hits_still_check_the_declared_size_and_expire_after_sync() {
        let remote = MemoryStore::default();
        let mut plan = Transfers::default();
        let mut entry = build_local_entry(None, b"note", 0);
        let object = object_key(&entry.blob_hash, false).unwrap();
        remote.put_object(&object, b"note", None).unwrap();
        assert!(plan.fetch(&remote, None, &entry).is_ok());
        entry.size += 1;
        assert!(matches!(
            plan.fetch(&remote, None, &entry),
            Err(PrepareError::Remote(_))
        ));
        entry.size -= 1;
        remote.delete_object(&object).unwrap();
        assert!(matches!(
            Transfers::default().fetch(&remote, None, &entry),
            Err(PrepareError::Remote(_))
        ));
    }

    #[test]
    fn lifecycle_sync_bounds_the_plan_and_rechecks_spilled_bytes() {
        let mut plan = Transfers::default();
        let resident = plan.store(vec![1; MEMORY_LIMIT]).unwrap();
        let a = plan.store(vec![2; 16]).unwrap();
        let b = plan.store(vec![3; 16]).unwrap();
        assert!(matches!(resident.bytes().unwrap(), Cow::Borrowed(_)));
        assert_eq!(b.bytes().unwrap().as_ref(), &[3; 16]);
        assert_eq!(a.bytes().unwrap().as_ref(), &[2; 16]);
        let mut file = plan.scratch.as_deref().unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(&[9]).unwrap();
        assert_eq!(a.bytes().unwrap_err().kind(), io::ErrorKind::InvalidData);
        file.set_len(16).unwrap();
        assert_eq!(b.bytes().unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }
}
