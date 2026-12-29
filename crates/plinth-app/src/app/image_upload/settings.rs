//! Profile edits only originate in the desktop settings window. A cached copy
//! renders the controls. Writes compare with disk and transfers bind a snapshot.
use super::*;
use crate::layout::Setting;

impl Profile {
    pub(super) fn destination(&self, port: u16) -> String {
        let address = match self.provider {
            Provider::PicGo | Provider::PicList => {
                format!("127.0.0.1:{}", self.port.unwrap_or(port))
            }
            Provider::Github => self.value(Field::Repo).into(),
            Provider::Command => self.value(Field::Program).into(),
            Provider::Plugin => self
                .plugin
                .as_ref()
                .map(|p| p.endpoint.clone())
                .unwrap_or_default(),
            Provider::Http => self.value(Field::Endpoint).into(),
            _ => format!(
                "{} {}/{}",
                self.value(Field::Endpoint),
                self.value(Field::Bucket),
                self.value(Field::Prefix)
            ),
        };
        format!("{} · {}", self.label(), address.trim())
    }
}

impl App {
    fn image_book(&self) -> &Book {
        self.tasks
            .uploads
            .book
            .get_or_init(|| Book::load().unwrap_or_default())
    }
    pub(crate) fn host_port(&self) -> Option<u16> {
        self.image_book()
            .current()
            .port
            .or(self.config.markdown_image_upload_port)
    }
    pub(in crate::app) fn save_host_port(&mut self, port: Option<u16>) -> Result<(), &'static str> {
        let shared = self.image_book().current().port.is_none();
        self.update_host(|book| {
            book.edit().auto = false;
            if !shared {
                book.edit().port = Some(port.unwrap_or(36677));
            }
            Ok(())
        })
        .map_err(Failure::message)?;
        if shared {
            self.config.markdown_image_upload_port = port;
        }
        Ok(())
    }
    pub(in crate::app) fn reload_image_hosts(&mut self) {
        self.tasks.uploads.book.take();
    }
    pub(crate) fn host_summary(&self) -> (Provider, bool, bool) {
        let p = self.image_book().current();
        (p.provider, p.credential.is_some(), p.auto)
    }
    pub(crate) fn host_value(&self, field: Field) -> String {
        let b = self.image_book();
        let p = b.current();
        match field {
            Field::Profile => p.label(),
            _ => p.value(field).into(),
        }
    }
    pub(in crate::app) fn host_menu(&self) -> (usize, usize) {
        let b = self.image_book();
        (b.active, b.profiles.len())
    }
    pub(in crate::app) fn host_label(&self, index: usize) -> String {
        let b = self.image_book();
        if let Some(profile) = b.profiles.get(index) {
            return profile.label();
        }
        Provider::ALL
            .get(index - b.profiles.len())
            .map(|p| p.title().to_owned())
            .unwrap_or_default()
    }
    pub(in crate::app) fn choose_host(&mut self, index: usize) {
        let adding = index >= self.host_menu().1;
        if let Err(e) = self.update_host(|book| book.choose(index)) {
            self.notify(NoticeKind::Error, e.message());
            return;
        }
        self.settings.selected = Setting::ImageHost(Field::Profile);
        self.show_host_form(adding);
    }

    fn show_host_form(&mut self, expanded: bool) {
        self.settings.host_expanded = expanded;
        self.settings.snapshots.invalidate_scroll();
        self.request_redraw();
    }
    pub(in crate::app) fn set_host_value(
        &mut self,
        field: Field,
        text: &str,
    ) -> Result<(), &'static str> {
        self.update_host(|b| b.edit().set(field, text))
            .map_err(Failure::message)
    }
    pub(in crate::app) fn set_host_auto(&mut self, on: bool) {
        if let Err(e) = self.update_host(|b| {
            let p = b.edit();
            if on
                && (p.provider.storage() || p.provider == Provider::Github)
                && p.credential.is_none()
            {
                return Err(Failure::Credential);
            }
            if on
                && (p.provider == Provider::Plugin && p.plugin.is_none()
                    || p.provider == Provider::Command && p.value(Field::Program).is_empty()
                    || p.provider == Provider::Http && p.value(Field::Endpoint).is_empty())
            {
                return Err(Failure::Config);
            }
            p.auto = on;
            Ok(())
        }) {
            self.notify(NoticeKind::Error, e.message());
        }
    }
    fn update_host(
        &mut self,
        edit: impl FnOnce(&mut Book) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let previous = self.image_book();
        let mut next = previous.clone();
        edit(&mut next)?;
        if previous == &next {
            return Ok(());
        }
        let saved = next.store(previous);
        self.tasks.uploads.book.take();
        if self.tasks.uploads.pending.is_some() {
            self.cancel_image_upload();
        }
        self.settings.snapshots.invalidate_scroll();
        self.request_redraw();
        saved
    }
    pub(in crate::app) fn host_action(&mut self, field: Field) {
        if field == Field::Edit {
            self.settings_leave_field();
            self.settings.selected = Setting::ImageHost(field);
            self.show_host_form(!self.settings.host_expanded);
            return;
        }
        let book = Arc::new(self.image_book().clone());
        let (detail, confirm) = match field {
            Field::Remove => (
                t!("host-remove-desc"),
                AlertButton::destructive(t!("host-remove-confirm")),
            ),
            Field::Secret => (
                t!("host-secret-desc"),
                AlertButton::new(t!("host-secret-confirm")),
            ),
            Field::Forget => (
                t!("host-forget-desc"),
                AlertButton::destructive(t!("host-forget-confirm")),
            ),
            _ => return,
        };
        let description = format!(
            "{}\n{}",
            book.current()
                .destination(self.upload_port().unwrap_or(36677)),
            detail
        );
        self.show_alert(
            field.label(),
            &description,
            vec![confirm, AlertButton::cancel(t!("common-cancel"))],
            None,
            move |index, _| {
                (index == 0).then(|| {
                    WorkspaceEvent::ImageUpload(Action(Command::Edit(book.clone(), field))).into()
                })
            },
        );
    }

    pub(super) fn apply_host_action(&mut self, book: &Book, field: Field) -> Result<(), Failure> {
        if Book::load()? != *book || self.image_book() != book {
            return Err(Failure::Changed);
        }
        if field == Field::Remove {
            self.update_host(Book::remove)?;
            self.show_host_form(false);
            self.settings.selected = Setting::ImageHost(Field::Profile);
            return Ok(());
        }
        let mut next = book.current().clone();
        next.auto = false;
        if field == Field::Secret {
            if next.credential.is_some() {
                return Err(Failure::Bound);
            }
            let text = self.clipboard_text().ok_or(Failure::Credential)?;
            next.credential = Some(profiles::random_id()?);
            let account = next.account()?;
            vault::set(&account, Some(text.trim()))?;
            if let Err(e) = self.update_host(|b| {
                *b.edit() = next;
                Ok(())
            }) {
                vault::set(&account, None)?;
                return Err(e);
            }
        } else if field == Field::Forget {
            let account = next.account()?;
            let mut detached = book.clone();
            next.credential = None;
            *detached.edit() = next;
            self.update_host(|b| {
                *b = detached.clone();
                Ok(())
            })?;
            if let Err(error) = vault::set(&account, None) {
                // Keep the reference for a retry if the OS denied removal.
                // Never overwrite another window's newer configuration.
                self.update_host(|b| {
                    if *b != detached {
                        return Err(Failure::Changed);
                    }
                    b.edit().credential.clone_from(&book.current().credential);
                    Ok(())
                })?;
                return Err(error);
            }
        } else {
            return Err(Failure::Config);
        }
        self.settings.selected = Setting::ImageHost(Field::Profile);
        Ok(())
    }
}
