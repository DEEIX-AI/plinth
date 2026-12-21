//! 热退出备份的测试：备份间隔随内容大小放大，超过上限时封顶。

use super::*;

impl App {
    pub(in crate::app) fn interrupt_backup(&mut self, id: DocumentId) {
        let backups = self.backups().unwrap();
        let (planned, _) = self
            .plan_snapshot(&backups, self.editor.index_of(id).unwrap())
            .unwrap();
        let (_, results) = mpsc::channel();
        self.backup.job = Some(BackupJob {
            results,
            pending: vec![(id, planned)],
        });
    }

    /// 测试用：本窗口是否持有备份锁。
    pub(in crate::app) fn holds_backup_lock(&self) -> bool {
        self.backup.lock.as_ref().is_some_and(|l| l.1.is_some())
    }

    /// 测试用：清除已排定的备份到期时刻，下一次 [`App::backup_tick`] 重新排定。
    pub(in crate::app) fn forget_backup_due(&mut self) {
        self.backup.due = None;
    }
}

/// 回归：先写新备份再删旧备份，路径变化的文档在两步之间中止时仍保留旧备份；删除时跳过刚
/// 写好的文件和这次写失败的文档的旧备份。
#[test]
fn stale_backups_are_removed_only_when_safe() {
    let dir = std::env::temp_dir().join(format!("plinth-stale-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str| {
        let path = dir.join(name);
        std::fs::write(&path, "x").unwrap();
        path
    };
    let (reused, kept, gone) = (file("reused"), file("kept"), file("gone"));
    let removes = vec![
        // 关闭的标签的旧备份，与新打开的标签刚写的备份同名。
        (DocumentId(1), reused.clone()),
        // 改了路径、新备份没写成的文档：旧备份是该文档仅有的备份。
        (DocumentId(2), kept.clone()),
        (DocumentId(3), gone.clone()),
    ];
    let failed = vec![(DocumentId(2), "磁盘已满".to_owned())];
    remove_stale(removes, &[reused.as_path()], &failed);
    assert!(reused.exists() && kept.exists());
    assert!(!gone.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn startup_keeps_live_backup_slots_and_reaps_released_ones() {
    use plinth_config::files;

    let root = files::backups_dir().unwrap();
    let slot = Backups::folderless(&root, 5);
    let held = slot.lock().unwrap();
    let path = root.join("empty-5.lock");
    files::maintain_storage();
    assert!(path.is_file());
    assert!(slot.lock().is_none());
    drop(held);
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    files::maintain_storage();
    assert!(!path.exists());
}
