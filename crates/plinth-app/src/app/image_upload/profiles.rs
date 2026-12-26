//! Private, user-level presets. No document, workspace or extension may select a destination.
use super::service::Plugin;
use super::{Failure, Field, Provider};
use plinth_backend::fs;
use plinth_config::{WorkspaceLayout, files};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, path::Path};

const LIMIT: u64 = 128 * 1024;
pub(super) const MAX_PROFILES: usize = 24;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Profile {
    pub provider: Provider,
    pub fields: BTreeMap<Field, String>,
    pub credential: Option<String>,
    pub plugin: Option<Plugin>,
    pub auto: bool,
    pub port: Option<u16>,
}

impl Profile {
    pub fn value(&self, f: Field) -> &str {
        self.fields.get(&f).map_or("", String::as_str)
    }
    pub fn label(&self) -> String {
        let name = self.value(Field::Name);
        if name.is_empty() {
            self.provider.title().into()
        } else {
            format!("{} · {name}", self.provider.title())
        }
    }
    pub fn set(&mut self, f: Field, text: &str) -> Result<(), Failure> {
        if text.len() > 2048
            || text.chars().any(char::is_control)
            || (f == Field::Name && text.chars().count() > 48)
        {
            return Err(Failure::Config);
        }
        if self.value(f) == text && f != Field::Manifest {
            return Ok(());
        }
        if matches!(
            f,
            Field::Endpoint
                | Field::Header
                | Field::Manifest
                | Field::Access
                | Field::Account
                | Field::Repo
        ) && self.credential.is_some()
        {
            return Err(Failure::Bound);
        }
        if !text.is_empty() {
            match f {
                Field::Endpoint | Field::Domain => {
                    super::service::base_url(text)?;
                }
                Field::Program => {
                    super::service::program(text)?;
                }
                Field::Arguments => {
                    super::service::arguments(text)?;
                }
                Field::Manifest => {
                    let path = Path::new(text);
                    if !path.is_absolute()
                        || plinth_backend::is_remote(path)
                        || text.starts_with("//")
                        || text.starts_with(r"\\")
                    {
                        return Err(Failure::Config);
                    }
                    let plugin: Plugin =
                        serde_json::from_slice(&read(path)?.ok_or(Failure::Config)?)
                            .map_err(|_| Failure::Config)?;
                    plugin.validate()?;
                    self.plugin = Some(plugin);
                }
                _ => {}
            }
            self.fields.insert(f, text.into());
        } else {
            if f == Field::Manifest {
                self.plugin = None;
            }
            self.fields.remove(&f);
        }
        if f != Field::Name {
            self.auto = false;
        }
        Ok(())
    }

    pub fn account(&self) -> Result<String, Failure> {
        use sha2::{Digest, Sha256};
        let token = self.credential.as_deref().ok_or(Failure::Credential)?;
        if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Failure::Credential);
        }
        // Bind the keyring lookup to the destination. A modified endpoint cannot
        // retrieve a token provisioned for another service.
        let target = serde_json::to_vec(&(
            self.provider,
            self.value(Field::Endpoint),
            self.value(Field::Access),
            self.value(Field::Repo),
            self.value(Field::Account),
            self.value(Field::Header),
            &self.plugin,
        ))
        .map_err(|_| Failure::Config)?;
        Ok(format!("{token}-{:x}", Sha256::digest(target)))
    }
}

pub(super) fn random_id() -> Result<String, Failure> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).map_err(|_| Failure::Source)?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Book {
    pub active: usize,
    pub profiles: Vec<Profile>,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            active: 0,
            profiles: vec![Profile::default()],
        }
    }
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, Failure> {
    let m = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Failure::Config),
        Ok(m) => m,
    };
    if !m.is_file() || m.cloud_placeholder || m.len > LIMIT || m.unix.is_some_and(|u| u.nlink != 1)
    {
        return Err(Failure::Config);
    }
    let mut bytes = vec![];
    fs::read_checked(path, m, &mut bytes).map_err(|_| Failure::Config)?;
    Ok(Some(bytes))
}

impl Book {
    pub fn current(&self) -> &Profile {
        &self.profiles[self.active]
    }
    pub fn edit(&mut self) -> &mut Profile {
        &mut self.profiles[self.active]
    }
    fn path() -> Result<std::path::PathBuf, Failure> {
        Ok(files::config_dir()
            .ok_or(Failure::Config)?
            .join("image-uploaders.json"))
    }
    pub fn load() -> Result<Self, Failure> {
        Self::load_from(&Self::path()?)
    }
    fn load_from(path: &Path) -> Result<Self, Failure> {
        let Some(bytes) = read(path)? else {
            return Ok(Self::default());
        };
        let book: Self = serde_json::from_slice(&bytes).map_err(|_| Failure::Config)?;
        if book.active >= book.profiles.len() || book.profiles.len() > MAX_PROFILES {
            return Err(Failure::Config);
        }
        Ok(book)
    }
    pub fn store(&self, previous: &Self) -> Result<(), Failure> {
        self.save_to(&Self::path()?, previous)
    }
    fn save_to(&self, path: &Path, previous: &Self) -> Result<(), Failure> {
        let dir = path.parent().ok_or(Failure::Config)?;
        files::ensure_private_dir(dir).map_err(|_| Failure::Config)?;
        let _lock = WorkspaceLayout::try_acquire_lock_at(&dir.join("image-uploaders.lock"))
            .map_err(|_| Failure::Config)?
            .ok_or(Failure::Changed)?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|_| Failure::Config)?;
        if bytes.len() as u64 > LIMIT {
            return Err(Failure::Config);
        }
        if !files::write_atomic_bytes_if(path, &bytes, || {
            Self::load_from(path).as_ref() == Ok(previous)
        })
        .map_err(|_| Failure::Config)?
        {
            return Err(Failure::Changed);
        }
        Ok(())
    }
    pub fn choose(&mut self, index: usize) -> Result<(), Failure> {
        if index < self.profiles.len() {
            self.active = index;
            return Ok(());
        }
        if self.profiles.len() >= MAX_PROFILES {
            return Err(Failure::Config);
        }
        let provider = *Provider::ALL
            .get(index - self.profiles.len())
            .ok_or(Failure::Config)?;
        self.active = self.profiles.len();
        self.profiles.push(Profile {
            port: provider.local().then_some(36677),
            provider,
            ..Profile::default()
        });
        Ok(())
    }
    pub fn remove(&mut self) -> Result<(), Failure> {
        if self.current().credential.is_some() {
            return Err(Failure::Bound);
        }
        self.profiles.remove(self.active);
        self.active = 0;
        if self.profiles.is_empty() {
            *self = Self::default()
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_window_does_not_overwrite_or_restore_a_removed_profile() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hosts.json");
        let first = Book::default();
        let mut second = first.clone();
        second.choose(3).unwrap();
        second.edit().set(Field::Repo, "owner/repo").unwrap();
        second.save_to(&file, &first).unwrap();
        assert_eq!(first.save_to(&file, &first), Err(Failure::Changed));
        assert!(Book::load_from(&file).unwrap() == second);
        let mut third = second.clone();
        third.remove().unwrap();
        third.save_to(&file, &second).unwrap();
        assert!(Book::load_from(&file).unwrap() == first);
    }
    #[test]
    fn endpoint_change_cannot_reuse_a_bearer_token() {
        let mut p = Profile {
            provider: Provider::Http,
            ..Profile::default()
        };
        p.set(Field::Endpoint, "https://upload.example.org/api")
            .unwrap();
        p.credential = Some(random_id().unwrap());
        let key = p.account().unwrap();
        assert_eq!(
            p.set(Field::Endpoint, "https://other.example.org"),
            Err(Failure::Bound)
        );
        p.fields
            .insert(Field::Endpoint, "https://other.example.org".into());
        assert_ne!(key, p.account().unwrap());
    }
}
