//! A separate session-bus connection owns each window's menu. Plasma can
//! rediscover the address from the window even after the panel restarts.
mod dbus;

use super::{App, MenuCommand, MenuEntry};
use crate::app::ShellEvent;
use crate::keymap::{Mods, Os, Stroke};
use crate::plinth::WindowProxy;
use std::sync::mpsc::Sender;
use winit::window::WindowId;
use zbus::blocking::Connection;

const PATH: &str = "/MenuBar";

pub(crate) struct Export {
    _bus: Connection,
    _surface: Option<crate::wayland::AppMenu>,
}

#[derive(Debug)]
pub struct Event(Message);

impl Event {
    pub(crate) fn is_click(&self) -> bool {
        matches!(self.0, Message::Click(_))
    }
}

#[derive(Debug)]
enum Message {
    Ready(WindowId, Connection),
    Read(Sender<Vec<Item>>),
    Click(MenuCommand),
}

pub(crate) fn start(id: WindowId, proxy: WindowProxy) {
    if !std::env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|s| s.split(':').any(|part| part.eq_ignore_ascii_case("KDE")))
        && std::env::var_os("KDE_FULL_SESSION").is_none()
    {
        return;
    }
    // Session bus discovery and authentication can block. Never wait for them on the UI thread.
    let _ = std::thread::Builder::new()
        .name("plasma-menu".into())
        .spawn(move || {
            let Ok(bus) = zbus::blocking::connection::Builder::session()
                .and_then(|builder| builder.serve_at(PATH, dbus::Menu::new(proxy.clone())))
                .and_then(|builder| builder.build())
            else {
                return;
            };
            let _ = proxy.send_event(ShellEvent::PlasmaMenu(Event(Message::Ready(id, bus))).into());
        });
}

impl App {
    pub(in crate::app) fn plasma_event(&mut self, event: Event) {
        let Some(window) = self.window.handle.as_ref() else {
            return;
        };
        match event.0 {
            Message::Ready(id, bus) if id == window.id() => {
                let Some(name) = bus.unique_name() else {
                    return;
                };
                let surface = if crate::wayland::is_wayland(window) {
                    let Some(menu) = crate::wayland::AppMenu::attach(window, name.as_str(), PATH)
                    else {
                        return;
                    };
                    Some(menu)
                } else {
                    if !crate::x11::publish_menu(window, name.as_str(), PATH) {
                        return;
                    }
                    None
                };
                self.window.plasma = Some(Export {
                    _bus: bus,
                    _surface: surface,
                });
            }
            Message::Read(reply) => {
                let _ = reply.send(self.plasma_items());
            }
            // A panel may still show the previous window's menu after a focus change.
            Message::Click(command)
                if self.window.focused
                    && !self.window.hidden
                    && (0..Self::title_menu_labels().len()).any(|index| {
                        MenuEntry::offers(&self.title_menu_section(index), command)
                    }) =>
            {
                self.run_app_menu_command(command);
                self.request_redraw();
            }
            _ => {}
        }
    }

    fn plasma_items(&self) -> Vec<Item> {
        Self::title_menu_labels()
            .into_iter()
            .enumerate()
            .map(|(index, label)| {
                Item::Submenu(
                    label.to_owned(),
                    self.plasma_section(self.title_menu_section(index)),
                )
            })
            .collect()
    }

    fn plasma_section(&self, entries: Vec<MenuEntry>) -> Vec<Item> {
        let context = self.key_context();
        entries
            .into_iter()
            .filter_map(|entry| {
                Some(match entry {
                    MenuEntry::Submenu(label, _, items) => {
                        Item::Submenu(label, self.plasma_section(items))
                    }
                    MenuEntry::Separator => Item::Separator,
                    MenuEntry::Item(command, enabled) => Item::Action {
                        command,
                        enabled,
                        label: self.menu_label(command).title,
                        checked: match command {
                            MenuCommand::DesktopAction(action) => self.desktop_toggle(action),
                            MenuCommand::ToggleFullscreen => Some(self.menu_checked(command)),
                            _ => None,
                        },
                        shortcut: command.shortcut(context).map(shortcut),
                    },
                    _ => return None,
                })
            })
            .collect()
    }
}

#[derive(Debug, PartialEq)]
enum Item {
    Separator,
    Submenu(String, Vec<Item>),
    Action {
        command: MenuCommand,
        enabled: bool,
        label: String,
        checked: Option<bool>,
        shortcut: Option<Vec<String>>,
    },
}

fn shortcut(stroke: Stroke) -> Vec<String> {
    let mut keys = Vec::new();
    for (flag, name) in [
        (Mods::CTRL, "Control"),
        (Mods::ALT, "Alt"),
        (Mods::SHIFT, "Shift"),
        (Mods::META, "Super"),
    ] {
        if stroke.mods.has(flag) {
            keys.push(name.to_owned());
        }
    }
    keys.push(
        Stroke {
            mods: Mods::NONE,
            ..stroke
        }
        .label(Os::CURRENT),
    );
    keys
}
