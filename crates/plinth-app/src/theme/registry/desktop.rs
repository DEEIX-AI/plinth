//! 桌面端主题目录扫描、安装/卸载、监听与草稿往返读取。

use std::sync::Arc;

use plinth_theme::Theme;

use super::ThemeRegistry;
use crate::theme::install::{self, InstallError};

pub(crate) type ThemeLoadErrors = Vec<(Option<String>, String)>;

impl ThemeRegistry {
    pub(super) fn init_desktop(&mut self, proxy: Option<&crate::plinth::WindowProxy>) {
        if let Some(proxy) = proxy {
            self._watcher = self
                .ensure_directory()
                .ok()
                .and_then(|root| watch(proxy.clone(), root));
            for (_, error) in self.reload() {
                eprintln!("{error}");
            }
        }
    }

    pub(crate) fn is_user_theme_index(&self, index: usize) -> bool {
        self.custom
            .get(index)
            .is_some_and(|(_, theme)| theme.is_some())
    }

    pub(crate) fn user_theme_toml_path(&self, id: &str) -> Option<std::path::PathBuf> {
        if !self
            .custom
            .iter()
            .any(|(key, theme)| key == id && theme.is_some())
        {
            return None;
        }
        let path = self.user_dir.as_ref()?.join(id).join("theme.toml");
        std::fs::symlink_metadata(&path)
            .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
            .then_some(path)
    }

    pub(super) fn saved_draft_desktop(
        &self,
        id: &str,
        dark: bool,
    ) -> Option<plinth_theme::ThemeDraft> {
        if !self
            .custom
            .iter()
            .any(|(key, theme)| key == id && theme.is_some())
        {
            return None;
        }
        let file = self.user_dir.as_ref()?.join(id).join("theme.toml");
        let source = std::fs::read_to_string(file).ok()?;
        let draft = plinth_theme::ThemeDraft::from_toml(&source, dark).ok()?;
        // 旧工作室导出的布局开关已停用。比较时只略过原序列化器生成的这一行。
        let canonical = draft.to_toml();
        let lines = source.split_inclusive('\n').filter(|line| {
            !matches!(
                *line,
                "compact_search = true\n" | "compact_search = false\n"
            )
        });
        (draft.id == id && canonical.split_inclusive('\n').eq(lines)).then_some(draft)
    }

    pub(crate) fn remove_user_theme(
        &mut self,
        index: usize,
        expected: &Arc<Theme>,
    ) -> Result<(), InstallError> {
        let Some((id, slot)) = self.custom.get_mut(index).filter(|(_, slot)| {
            slot.as_ref()
                .is_some_and(|theme| Arc::ptr_eq(theme, expected))
        }) else {
            return Err(InstallError::CannotRemove(expected.meta.id.clone()));
        };
        let root = self
            .user_dir
            .as_deref()
            .ok_or(InstallError::ThemeDirNotFound)?;
        install::remove(id, root)?;
        *slot = None;
        Ok(())
    }

    fn directory(&self) -> Option<std::path::PathBuf> {
        self.user_dir
            .clone()
            .or_else(plinth_config::files::themes_dir)
    }

    pub(crate) fn ensure_directory(&self) -> std::io::Result<std::path::PathBuf> {
        let root = self
            .directory()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
        std::fs::create_dir_all(&root)?;
        Ok(root)
    }

    pub(crate) fn reload(&mut self) -> ThemeLoadErrors {
        self.directory()
            .map_or_else(Default::default, |dir| self.scan(&dir))
    }

    pub(crate) fn scan(&mut self, dir: &std::path::Path) -> ThemeLoadErrors {
        use std::{collections::HashSet, fs};

        if self.user_dir.as_deref() != Some(dir) {
            self.user_dir = Some(dir.to_owned());
            for (_, theme) in &mut self.custom {
                *theme = None;
            }
        }
        let mut errors = Vec::new();
        let mut present = HashSet::new();
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                for (_, theme) in &mut self.custom {
                    *theme = None;
                }
                return errors;
            }
            Err(e) => return vec![(None, format!("{}: {e}", dir.display()))],
        };
        let mut paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => match entry.file_type() {
                    Ok(kind) if kind.is_dir() || kind.is_symlink() => paths.push(entry.path()),
                    Ok(_) => {}
                    Err(error) => errors.push((None, error.to_string())),
                },
                Err(e) => errors.push((None, e.to_string())),
            }
        }
        paths.sort();
        for path in paths {
            let Some(id) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !plinth_theme::valid_id(id) || !plinth_theme::installable_id(id) {
                continue;
            }
            present.insert(id.to_owned());
            let (theme, diagnostics) = plinth_theme::load_dir(&path);
            let Some(theme) = theme else {
                if let Some(error) = diagnostics.errors.first() {
                    errors.push((Some(id.to_owned()), format!("{id}: {error}")));
                }
                continue;
            };
            let existing = self.custom.iter_mut().find(|(key, _)| key == id);
            if let Some((_, existing)) = existing {
                if existing.as_deref() != Some(&theme) {
                    *existing = Some(Arc::new(theme));
                }
            } else {
                self.custom.push((id.to_owned(), Some(Arc::new(theme))));
            }
        }
        for (id, theme) in &mut self.custom {
            if !present.contains(id) {
                *theme = None;
            }
        }
        errors
    }
}

fn watch(
    proxy: crate::plinth::WindowProxy,
    root: std::path::PathBuf,
) -> Option<notify::RecommendedWatcher> {
    use notify::{Event, RecursiveMode, Watcher};
    use std::{sync::mpsc, time::Duration};

    let (send, receive) = mpsc::sync_channel(1);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        if event.is_err() || event.is_ok_and(|event| !event.kind.is_access()) {
            let _ = send.try_send(());
        }
    })
    .ok()?;
    watcher.watch(&root, RecursiveMode::Recursive).ok()?;
    std::thread::Builder::new()
        .name("plinth-themes".to_owned())
        .spawn(move || {
            while receive.recv().is_ok() {
                while receive.recv_timeout(Duration::from_millis(150)).is_ok() {}
                if proxy
                    .send_event(crate::app::ThemeEvent::FilesChanged.into())
                    .is_err()
                {
                    break;
                }
            }
        })
        .ok()?;
    Some(watcher)
}

#[cfg(test)]
#[test]
fn broken_update_preserves_existing_theme_and_restored_update_replaces_it() {
    use std::fs;

    let root = std::env::temp_dir().join(format!("plinth-theme-registry-{}", std::process::id()));
    let dir = root.join("plinth.ash");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("theme.toml");
    let source = include_str!("../../../../plinth-theme/testdata/plinth.ash/theme.toml");
    fs::write(&path, source).unwrap();
    let mut registry = ThemeRegistry::default();

    assert!(registry.scan(&root).is_empty());
    let ash = registry.select(Some("plinth.ash"), false);
    assert!(Arc::ptr_eq(
        &ash,
        &registry.select(Some("plinth.ash"), true)
    ));

    fs::write(&path, "color_scheme = oops").unwrap();
    let errors = registry.scan(&root);
    assert_eq!(errors[0].0.as_deref(), Some("plinth.ash"));
    assert!(Arc::ptr_eq(
        &ash,
        &registry.select(Some("plinth.ash"), false)
    ));

    fs::write(&path, source.replace("1.65", "1.75")).unwrap();
    assert!(registry.scan(&root).is_empty());
    let changed = registry.select(Some("plinth.ash"), false);
    assert!(!Arc::ptr_eq(&ash, &changed));
    assert_eq!(changed.light.as_ref().unwrap().style.line_height, 1.75);

    fs::remove_dir_all(&root).unwrap();
    assert!(registry.scan(&root).is_empty());
    assert_eq!(
        registry.select(Some("plinth.ash"), false).meta.id,
        plinth_theme::DEFAULT_THEME_ID
    );
}
