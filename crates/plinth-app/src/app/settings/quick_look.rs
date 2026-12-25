//! User-initiated, read-only diagnostics. Registration and a '+' election do not tell
//! us which matching provider Finder will actually choose. Test that in Finder.
use super::*;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

const OUR_ID: &str = "io.github.loosand.plinth.quicklook";
const TYPES: [&str; 3] = [
    "net.daringfireball.markdown",
    "public.markdown",
    "net.ia.markdown",
];

/// macOS Quick Look diagnostic events routed through [`UserEvent`].
#[derive(Debug)]
pub enum QuickLookEvent {
    /// Diagnostic inspection finished with formatted output.
    Report(u64, String),
    /// User chose an action button in the diagnostic alert.
    Choice(u64, usize),
}

impl From<QuickLookEvent> for UserEvent {
    fn from(event: QuickLookEvent) -> Self {
        Self::QuickLook(event)
    }
}

impl App {
    pub(in crate::app) fn handle_quick_look_event(&mut self, event: QuickLookEvent) {
        match event {
            QuickLookEvent::Report(request, report) => self.quick_look_report(request, &report),
            QuickLookEvent::Choice(request, choice) => self.quick_look_choice(request, choice),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Registration {
    #[default]
    Missing,
    Registered,
    Disabled,
    Unknown,
}

#[derive(Default)]
struct Providers {
    ours: Registration,
    others: BTreeSet<String>,
}

impl Providers {
    fn add(&mut self, listing: &str) -> Option<()> {
        for line in listing.lines().map(str::trim).filter(|l| !l.is_empty()) {
            // Summary lines and superseded copies are not current candidates.
            if line.starts_with(['(', '=']) {
                continue;
            }
            let (label, path) = line.split_once('\t')?;
            let (state, label) = match label.as_bytes().first()? {
                b'-' => (Registration::Disabled, &label[1..]),
                b'?' | b'!' => (Registration::Unknown, &label[1..]),
                b'+' => (Registration::Registered, &label[1..]),
                _ => (Registration::Registered, label),
            };
            let (id, _) = label.trim().split_once('(')?;
            if id.is_empty() {
                return None;
            }
            if id == OUR_ID {
                self.ours = match self.ours {
                    Registration::Missing => state,
                    previous if previous == state => state,
                    _ => Registration::Unknown,
                };
            } else if state == Registration::Registered {
                let app = Path::new(path.rsplit('\t').next()?)
                    .ancestors()
                    .find(|p| p.extension().is_some_and(|e| e == "app"))
                    .and_then(Path::file_stem)
                    .and_then(|s| s.to_str())
                    .unwrap_or(id);
                self.others
                    .insert(app.chars().filter(|c| !c.is_control()).take(48).collect());
            }
        }
        Some(())
    }

    fn inspect() -> Option<Self> {
        // Only report contenders for the types Launch Services currently assigns
        // to these suffixes. A different Markdown UTI can have different providers.
        let mut result = Self::default();
        let mut queried = BTreeSet::new();
        for ext in ["md", "markdown"] {
            let uti = crate::macos::preferred_uti_for_extension(ext)?;
            if !TYPES.contains(&uti.as_str()) {
                result.ours = Registration::Unknown;
                continue;
            }
            if !queried.insert(uti.clone()) {
                continue;
            }
            let out = Command::new("/usr/bin/pluginkit")
                .args(["-m", "-v", "-p", "com.apple.quicklook.preview"])
                .arg(format!("QLSupportedContentTypes={uti}"))
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            // Different statuses for .md and .markdown must not be reported as a match.
            let mut current = Self::default();
            current.add(std::str::from_utf8(&out.stdout).ok()?)?;
            result.others.extend(current.others);
            if queried.len() == 1 && result.ours == Registration::Missing {
                result.ours = current.ours;
            } else if result.ours != current.ours {
                result.ours = Registration::Unknown;
            }
        }
        Some(result)
    }

    fn description(&self) -> String {
        let mut text = match self.ours {
            Registration::Registered => t!("settings-quick-look-registered"),
            Registration::Disabled => t!("settings-quick-look-disabled"),
            Registration::Missing => t!("settings-quick-look-missing"),
            Registration::Unknown => t!("settings-quick-look-unknown"),
        }
        .to_owned();
        if !self.others.is_empty() {
            let names = self
                .others
                .iter()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            text.push_str("\n\n");
            text.push_str(&t!("settings-quick-look-peers", names = names));
        }
        text
    }
}

impl App {
    pub(super) fn inspect_quick_look(&mut self) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        self.settings.quick_look_request = self.settings.quick_look_request.wrapping_add(1);
        let request = self.settings.quick_look_request;
        std::thread::spawn(move || {
            let text = Providers::inspect().map_or_else(
                || t!("settings-quick-look-unknown").to_owned(),
                |p| p.description(),
            );
            let _ = proxy.send_event(UserEvent::QuickLook(QuickLookEvent::Report(request, text)));
        });
    }

    fn current_quick_look(&self, request: u64) -> bool {
        self.settings.open
            && self.settings.selected == Setting::QuickLook
            && request == self.settings.quick_look_request
    }

    pub(in crate::app) fn quick_look_report(&mut self, request: u64, report: &str) {
        if !self.current_quick_look(request) {
            return;
        }
        let detail = format!("{report}\n\n{}", t!("settings-quick-look-guide"));
        self.show_alert(
            t!("settings-quick-look"),
            &detail,
            vec![
                AlertButton::new(t!("settings-quick-look-open")),
                AlertButton::new(t!("settings-quick-look-test")),
                AlertButton::cancel(t!("common-close")),
            ],
            None,
            move |index, _| Some(UserEvent::QuickLook(QuickLookEvent::Choice(request, index))),
        );
    }

    pub(in crate::app) fn quick_look_choice(&mut self, request: u64, choice: usize) {
        if !self.current_quick_look(request) {
            return;
        }
        let result = match choice {
            // A fixed system URL. Never extend the schemes allowed in user Markdown.
            0 => crate::system::open_with_default_app(Path::new(
                if objc2::available!(macos = 15.0) {
                    "x-apple.systempreferences:com.apple.LoginItems-Settings.extension"
                } else {
                    "x-apple.systempreferences:com.apple.ExtensionsPreferences"
                },
            )),
            1 => {
                let sample = std::env::current_exe()
                    .ok()
                    .and_then(|exe| Some(exe.parent()?.parent()?.join("Resources/Quick Look.md")));
                let Some(path) = sample.filter(|p| plinth_backend::fs::is_file(p)) else {
                    self.flash(t!("settings-quick-look-missing"));
                    return;
                };
                crate::system::reveal_in_file_manager(&path)
            }
            _ => return,
        };
        if let Err(error) = result {
            self.flash(t!("settings-link-open-failed", error = error.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registrations_never_infer_a_winner_from_election_or_order() {
        let mut report = Providers::default();
        let output = format!(
            "+    other.a(2.1)\tuuid\tdate\t/Applications/Other App.app/Contents/PlugIns/Quick.appex\n     {OUR_ID}(1)\tuuid\tdate\t/Applications/plinth.app/Contents/PlugIns/PlinthQuickLook.appex\n-    ignored(1)\tuuid\tdate\t/Applications/Disabled.app/Contents/PlugIns/D.appex\n (3 plug-ins)"
        );
        report.add(&output).unwrap();
        report.add(&output).unwrap();
        assert_eq!(report.ours, Registration::Registered);
        assert_eq!(report.others.into_iter().collect::<Vec<_>>(), ["Other App"]);
        let mut disabled = Providers::default();
        disabled
            .add(&format!("-    {OUR_ID}(1)\tuuid\tdate\t/path"))
            .unwrap();
        assert_eq!(disabled.ours, Registration::Disabled);
        assert!(disabled.add("unknown output").is_none());
    }

    #[test]
    fn superseded_and_unknown_elections_are_not_active_providers() {
        let mut report = Providers::default();
        report
            .add(&format!(
                "=    {OUR_ID}(0)\tuuid\tdate\t/path\n?    other.a(1)\tuuid\tdate\t/path"
            ))
            .unwrap();
        assert_eq!(report.ours, Registration::Missing);
        assert!(report.others.is_empty());
    }

    #[test]
    fn conflicting_elections_do_not_depend_on_record_order() {
        let mut report = Providers::default();
        report
            .add(&format!(
                "+    {OUR_ID}(1)\tuuid\tdate\t/path\n-    {OUR_ID}(1)\tuuid\tdate\t/path"
            ))
            .unwrap();
        assert_eq!(report.ours, Registration::Unknown);
    }

    #[test]
    fn extension_targets_only_the_markdown_types_queried_for_conflicts() {
        let plist = include_str!("../../../../plinth-quicklook/Info.plist");
        let (_, rest) = plist
            .split_once("<key>QLSupportedContentTypes</key>")
            .unwrap();
        let (types, _) = rest.split_once("</array>").unwrap();
        assert_eq!(types.matches("<string>").count(), TYPES.len());
        for uti in TYPES {
            assert!(types.contains(&format!("<string>{uti}</string>")));
        }
    }
}
