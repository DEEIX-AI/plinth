//! 本机恢复材料的入口。扫描和复核都在用户主动请求后后台执行。
use std::io;
use std::sync::Arc;
use std::time::SystemTime;

use super::*;
use plinth_config::files;
use plinth_i18n::t;
mod plan;
pub(crate) use plan::{Plan, Report};

/// 本机恢复材料扫描与清理事件。
#[derive(Debug)]
pub enum RecoveryEvent {
    /// 完成恢复目录扫描，等待用户确认。
    Scanned(Box<io::Result<Plan>>),
    /// 用户确认本次预览中的副本。
    ConfirmCleanup(Arc<Plan>),
    /// 系统废纸篓处理结果。
    Cleaned(Report),
}

impl From<RecoveryEvent> for UserEvent {
    fn from(event: RecoveryEvent) -> Self {
        Self::Recovery(event)
    }
}

impl App {
    pub(in crate::app) fn handle_recovery_event(&mut self, event: RecoveryEvent) {
        match event {
            RecoveryEvent::Scanned(result) => self.preview_recovery(*result),
            RecoveryEvent::ConfirmCleanup(plan) => self.clean_recovery(plan),
            RecoveryEvent::Cleaned(report) => self.finish_recovery(report),
        }
    }

    pub(in crate::app) fn open_recovery_folder(&mut self, name: &str) {
        let open = || -> io::Result<()> {
            let dir = files::state_dir()
                .ok_or(io::ErrorKind::NotFound)?
                .join(name);
            if plinth_backend::fs::is_symlink(&dir) {
                return Err(io::ErrorKind::NotADirectory.into());
            }
            files::ensure_private_dir(&dir)?;
            if !cfg!(test) {
                crate::system::open_with_default_app(&dir)?;
            }
            Ok(())
        };
        if let Err(e) = open() {
            self.notify(
                NoticeKind::Error,
                t!("settings-recovery-error", error = e.to_string()),
            );
        }
    }

    pub(in crate::app) fn recovery_busy(&self) -> bool {
        #[cfg(feature = "experimental-modules")]
        if self.tasks.syncing {
            return true;
        }
        self.tasks.cleaning_recovery
    }

    fn recovery_available(&mut self) -> bool {
        if self.recovery_busy() {
            self.flash(t!("settings-recovery-busy"));
            return false;
        }
        true
    }

    pub(in crate::app) fn scan_recovery(&mut self) {
        if !self.recovery_available() {
            return;
        }
        let state = files::state_dir();
        let scan = move || Plan::scan(state.ok_or(io::ErrorKind::NotFound)?, SystemTime::now());
        if let Some(proxy) = self.link.proxy.clone() {
            self.tasks.cleaning_recovery = true;
            plinth_editor::background::spawn_blocking(move || {
                let _ = proxy.send_event(RecoveryEvent::Scanned(Box::new(scan())).into());
            });
        } else {
            self.preview_recovery(scan());
        }
    }

    pub(in crate::app) fn preview_recovery(&mut self, result: io::Result<Plan>) {
        self.tasks.cleaning_recovery = false;
        let plan = match result {
            Ok(plan) => Arc::new(plan),
            Err(e) => {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-recovery-error", error = e.to_string()),
                );
                return;
            }
        };
        let count = plan.candidates().count();
        if count == 0 {
            self.flash_done(t!("settings-recovery-none"));
            return;
        }
        let title = t!("settings-recovery-confirm", count = count);
        let mut detail = t!("settings-recovery-detail").to_string();
        for path in plan.candidates().take(4) {
            let rel = path.strip_prefix(&plan.state).unwrap_or(path);
            detail.push_str(&format!("\n• {}", rel.display()));
        }
        if count > 4 {
            detail.push_str("\n…");
        }
        self.show_confirm(&title, &detail, t!("settings-recovery-trash"), move |ok| {
            ok.then(|| RecoveryEvent::ConfirmCleanup(Arc::clone(&plan)).into())
        });
    }

    pub(in crate::app) fn clean_recovery(&mut self, plan: Arc<Plan>) {
        if !self.recovery_available() {
            return;
        }
        if files::state_dir().as_ref() != Some(&plan.state) {
            self.notify(NoticeKind::Warning, t!("settings-recovery-changed"));
            return;
        }
        let open: Vec<_> = self
            .editor
            .documents
            .iter()
            .filter_map(|doc| doc.path.clone())
            .collect();
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        self.tasks.cleaning_recovery = true;
        plinth_editor::background::spawn_blocking(move || {
            let report = plan.apply(&open, crate::system::move_to_trash);
            let _ = proxy.send_event(RecoveryEvent::Cleaned(report).into());
        });
    }

    pub(in crate::app) fn finish_recovery(&mut self, report: Report) {
        self.tasks.cleaning_recovery = false;
        let mut message = t!(
            "settings-recovery-summary",
            moved = report.moved,
            skipped = report.skipped,
            failed = report.failed
        );
        if let Some(error) = report.error {
            message.push_str(&format!("\n{error}"));
        }
        self.notify(
            if report.failed + report.skipped == 0 {
                NoticeKind::Done
            } else {
                NoticeKind::Warning
            },
            message,
        );
    }
}

#[cfg(test)]
mod tests;
