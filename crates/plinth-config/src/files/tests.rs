//! `files` 的测试：原子写入、符号链接与权限、并发写入、临时文件名、Windows 路径前缀，以及便携版的
//! 数据目录和首次运行时的导入。

use super::*;

/// 测试用的空目录，每个测试一个。
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plinth-files-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    crate::files::canonicalize(dir).unwrap()
}

/// 回归：保存配置曾把符号链接替换成普通文件，权限也恢复成默认值。
#[cfg(unix)]
#[test]
fn writes_follow_symlinks_and_keep_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("link");
    let real = dir.join("dotfiles-config.json");
    std::fs::write(&real, "{}").unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
    let link = dir.join("config.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    write_atomic(&link, "{\"a\": 1}").unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(std::fs::read_to_string(&real).unwrap(), "{\"a\": 1}");
    let mode = std::fs::metadata(&real).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
    // 目录里只有目标文件和链接，没有遗留的临时文件。
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 回归：临时文件名固定时，同时写同一个文件的多个进程会互相覆盖或删掉对方的临时文件。
#[test]
fn concurrent_writes_use_their_own_temporary_files() {
    use std::io::ErrorKind;

    let dir = scratch("concurrent");
    let path = dir.join("state.json");
    // Windows 上改名换掉一个别人正在换的文件会被拒绝，靠重试等对方换完；十几个写入方一刻不停地
    // 抢同一个文件时会超出重试的时限。这与临时文件名无关，Windows 上少用几个写入方。
    let (writers, rounds) = if cfg!(windows) { (4, 5) } else { (16, 20) };
    let writers: Vec<_> = (0..writers)
        .map(|n| {
            let path = path.clone();
            std::thread::spawn(move || {
                for _ in 0..rounds {
                    // 每个写入方一个字母，各次写入的字节数相同：据此判断读到的是哪一次完整的写入。
                    let letter = char::from(b'a' + n);
                    match write_atomic(&path, &letter.to_string().repeat(1000)) {
                        Ok(()) => {}
                        // Windows 上竞争激烈时可能超出重试的时限而放弃这次写入。放弃不损坏文件，
                        // 结尾的检查仍然成立。
                        Err(e) if cfg!(windows) && e.kind() == ErrorKind::PermissionDenied => {}
                        Err(e) => panic!("{e}"),
                    }
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    // 内容是某一次完整的写入，不是几次混在一起。
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.len(), 1000);
    assert!(text.chars().all(|c| c == text.chars().next().unwrap()));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn overrides_precede_data_root_and_portable_layout() {
    let temp = tempfile::tempdir().unwrap();
    let exe = temp.path().join("plinth.exe");
    let portable = || portable_dir_beside(&exe);
    assert!(portable().is_none());
    let data = temp.path().join("data");
    std::fs::create_dir(&data).unwrap();
    for (layer, key, subdir) in [
        (Layer::Config, "PLINTH_CONFIG_DIR", "config"),
        (Layer::State, "PLINTH_STATE_DIR", "state"),
        (Layer::Data, "PLINTH_STATE_DIR", "state"),
        (Layer::Cache, "PLINTH_CACHE_DIR", "cache"),
        (Layer::Logs, "PLINTH_LOGS_DIR", "logs"),
        (Layer::Runtime, "PLINTH_RUNTIME_DIR", "runtime"),
    ] {
        let var = |k: &str| (k == "PLINTH_DATA_ROOT").then(|| temp.path().to_owned());
        let specific = |k: &str| {
            if k == key {
                Some(temp.path().join("specific"))
            } else {
                var(k)
            }
        };
        assert_eq!(
            layer.resolve(specific, portable).unwrap(),
            temp.path().join("specific")
        );
        assert_eq!(
            layer.resolve(var, portable).unwrap(),
            temp.path().join(subdir)
        );
        let expected = if subdir == "runtime" {
            data.clone()
        } else {
            data.join(subdir)
        };
        assert_eq!(layer.resolve(|_| None, portable).unwrap(), expected);
    }

    let old = data.join("local-history/1234567890abcdef/42.snap");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "existing").unwrap();
    let state = Layer::State.resolve(|_| None, portable).unwrap();
    assert_eq!(state, data);
    assert_eq!(
        std::fs::read_to_string(state.join("local-history/1234567890abcdef/42.snap")).unwrap(),
        "existing"
    );
}

#[test]
fn linux_fonts_keep_the_legacy_library_until_a_data_library_exists() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("share/plinth/fonts");
    let legacy = dir.path().join("state/plinth/fonts");
    let library = || choose_fonts_dir(data.clone(), legacy.clone());
    assert_eq!(library(), data);
    std::fs::create_dir_all(legacy.join("imports")).unwrap();
    std::fs::write(legacy.join("imports/local.ttf"), "import").unwrap();
    std::fs::write(legacy.join("font-tags.json"), "{}").unwrap();
    assert_eq!(library(), legacy);
    assert_eq!(
        std::fs::read(library().join("imports/local.ttf")).unwrap(),
        b"import"
    );
    assert!(!data.exists());

    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("font-tags.json"), "new").unwrap();
    assert_eq!(library(), data);
    assert_eq!(
        std::fs::read(library().join("font-tags.json")).unwrap(),
        b"new"
    );
    assert_eq!(std::fs::read(legacy.join("font-tags.json")).unwrap(), b"{}");
    assert!(legacy.join("imports/local.ttf").is_file());
    assert_eq!(fonts_dir().unwrap(), state_dir().unwrap().join("fonts"));
}

#[test]
fn mac_support_uses_canonical_spelling_or_existing_legacy_directory() {
    let base = tempfile::tempdir().unwrap();
    let dir = mac_support_dir(base.path());
    assert_eq!(dir, base.path().join("Plinth"));
    let legacy = base.path().join("plinth");
    std::fs::create_dir_all(legacy.join("local-history")).unwrap();
    let chosen = mac_support_dir(base.path());
    assert!(chosen.join("local-history").is_dir());
    assert_eq!(chosen, if dir.exists() { dir } else { legacy });
    assert_eq!(std::fs::read_dir(base.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn private_directories_are_created_and_repaired_without_following_symlinks() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o7777;
    let dirs = [
        backups_dir(),
        discarded_drafts_dir(),
        local_history_dir(),
        history_dir(),
        logs_dir(),
        locks_dir(),
    ]
    .map(Option::unwrap);
    for dir in &dirs {
        ensure_private_dir(dir).unwrap();
        assert_eq!(mode(dir), 0o700);
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    maintain_storage();
    for dir in &dirs {
        assert_eq!(mode(dir), 0o700);
    }
    let target = tempfile::tempdir().unwrap();
    let old_mode = mode(target.path());
    let link = dirs[0].join("link");
    symlink(target.path(), &link).unwrap();
    assert!(ensure_private_dir(&link).is_err());
    assert_eq!(mode(target.path()), old_mode);
}
