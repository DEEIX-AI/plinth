//! 首次设置只占用空白开始页。外观沿用设置页的即时保存行为。
use super::*;
use plinth_i18n::LocaleChoice;
use winit::keyboard::{Key, NamedKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupPage {
    Appearance,
    Workspace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupAction {
    Language(LocaleChoice),
    Theme(ThemeChoice),
    Style(usize),
    Size(Option<u8>),
    Next,
    Back,
    Personal,
    Folder,
    Write,
    Skip,
}

impl App {
    pub(crate) fn setup_page(&self) -> Option<SetupPage> {
        self.setup
            .filter(|_| self.state.setup_pending && self.is_start_home())
    }

    pub(in crate::app) fn setup_key(&mut self, key: &Key) -> bool {
        use SetupAction::*;
        let action = match (self.setup_page(), key) {
            (Some(SetupPage::Appearance), Key::Named(NamedKey::Enter)) => Next,
            (Some(SetupPage::Workspace), Key::Named(NamedKey::Escape)) => Back,
            (Some(SetupPage::Appearance), Key::Named(NamedKey::Escape)) => Skip,
            _ => return false,
        };
        self.run_start_action(StartAction::Setup(action));
        true
    }

    pub(in crate::app) fn run_setup(&mut self, action: SetupAction) {
        use SetupAction::*;
        use SetupPage::*;
        match (self.setup_page(), action) {
            (Some(Appearance), Language(choice)) => self.set_settings_language(choice),
            (Some(Appearance), Theme(choice)) => self.set_theme_choice(choice),
            (Some(Appearance), Style(index)) => self.select_builtin_theme(self.palette.dark, index),
            (Some(Appearance), Size(px)) => self.set_markdown_font_size(px.map(f32::from)),
            (Some(Appearance), Next) => self.setup = Some(Workspace),
            (Some(Workspace), Back) => self.setup = Some(Appearance),
            // 只有成功打开目录时 remember_workspace 才会结束设置。
            (Some(Workspace), Folder) => self.run_start_action(StartAction::OpenFolder),
            (Some(Workspace), Personal) => self.create_personal_workspace(),
            (Some(Workspace), Write) | (Some(_), Skip) => {
                self.update_preference(|state| state.setup_pending = false);
                self.setup = None;
                if action == Write {
                    self.new_file();
                }
            }
            _ => return,
        }
        self.hits.start.clear();
    }
}
