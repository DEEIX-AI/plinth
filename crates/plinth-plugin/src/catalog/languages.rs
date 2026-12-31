//! Each official language build targets a minimum desktop version. History is
//! validated in ascending order before choosing a compatible immutable ZIP.
use super::{Release, Version};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct LanguageBuild {
    version: String,
    sha256: String,
}

fn build(version: &str) -> Option<(Version, u32)> {
    let (base, revision) = match version.split_once("+rev.") {
        Some((v, n))
            if n.len() <= 9 && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()) =>
        {
            (v, n.parse().ok()?)
        }
        Some(_) => return None,
        None => (version, 0),
    };
    let v = Version::parse(base).ok()?;
    (v.pre.is_empty() && v.build.is_empty()).then_some((v, revision))
}

fn host(version: &str) -> &str {
    version.split('+').next().unwrap_or_default()
}

fn tag(id: &str, version: &str) -> String {
    format!("{id}-plinth-v{}", version.replace("+rev.", "-r"))
}

pub(super) fn newer(incoming: &str, local: &str) -> bool {
    build(incoming)
        .zip(build(local))
        .is_some_and(|(a, b)| a > b)
}

impl Release {
    pub(super) fn valid_languages(&self) -> bool {
        let Some(history) = &self.language_history else {
            return true;
        };
        if !self.official
            || !self.id.starts_with("plinth.locale-")
            || self.categories != ["languages"]
            || self.min_plinth != host(&self.version)
            || self.tag != tag(&self.id, &self.version)
            || self.asset != format!("{}.zip", self.tag)
        {
            return false;
        }
        let mut previous = Version::new(0, 1, 2);
        for (version, hash) in history
            .iter()
            .map(|b| (&b.version, &b.sha256))
            .chain([(&self.version, &self.sha256)])
        {
            let Some((base, _)) = build(version) else {
                return false;
            };
            if base <= previous || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return false;
            }
            previous = base;
        }
        true
    }

    pub(super) fn select_language(&mut self, target: &str) -> bool {
        let Some(history) = &mut self.language_history else {
            // A pre-migration cached catalog has no host-specific downloads.
            return !self.official
                || self.categories != ["languages"]
                || Version::parse(target).is_ok_and(|v| v < Version::new(0, 1, 3));
        };
        // Never offer a newer desktop's pack. A gap in publication history
        // should still leave the most recent usable translation available.
        let Some((target, 0)) = build(target) else {
            return false;
        };
        let eligible = |version: &str| build(version).is_some_and(|(base, _)| base <= target);
        if !eligible(&self.version) {
            let Some(index) = history.iter().rposition(|b| eligible(&b.version)) else {
                return false;
            };
            let selected = history.swap_remove(index);
            self.version = selected.version;
            self.sha256 = selected.sha256;
            self.min_plinth = host(&self.version).to_owned();
            self.tag = tag(&self.id, &self.version);
            self.asset = format!("{}.zip", self.tag);
        }
        history.clear();
        true
    }

    /// The four old `WinC` packs used independent versions. Only replace those
    /// installations, never a future synchronized pack with the same number.
    pub fn is_update_for(&self, local: &str, legacy_language: bool) -> bool {
        (self.language_history.is_some()
            && legacy_language
            && crate::legacy_version(&self.id, local))
            || self.newer_than(local)
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse_for;
    use super::*;
    use serde_json::{Value, json};

    fn pack(id: &str, version: &str) -> Value {
        let release = tag(id, version);
        json!({
            "id":id, "name":"French", "version":version, "minPlinth":host(version),
            "repository":"DEEIX-AI/plinth-extensions", "tag":release, "asset":format!("{release}.zip"),
            "sha256":"a".repeat(64), "categories":["languages"], "official":true,
            "summary":{"en":"French","zh":"法语"}, "languageHistory":[]
        })
    }

    fn read(row: &Value, target: &str) -> Result<Vec<Release>, String> {
        parse_for(
            &serde_json::to_vec(&json!({"schema":1,"extensions":[row]})).unwrap(),
            target,
        )
    }

    #[test]
    fn host_selects_one_verified_revision_or_none() {
        let mut row = pack("plinth.locale-fr-fr", "0.1.4");
        row["languageHistory"] = json!([{"version":"0.1.3+rev.10","sha256":"b".repeat(64)}]);
        let old = read(&row, "0.1.3").unwrap().pop().unwrap();
        assert!(old.valid());
        assert_eq!(old.sha256, "b".repeat(64));
        assert_eq!(old.min_plinth, "0.1.3");
        assert_eq!(
            old.url(),
            concat!(
                "https://github.com/DEEIX-AI/plinth-extensions/releases/download/",
                "plinth.locale-fr-fr-plinth-v0.1.3-r10/plinth.locale-fr-fr-plinth-v0.1.3-r10.zip"
            )
        );
        assert!(old.newer_than("0.1.3+rev.9"));
        assert!(!old.newer_than("0.1.3+rev.10"));
        assert!(!old.newer_than("0.1.4"));
        let latest = read(&row, "0.1.4").unwrap().pop().unwrap();
        assert_eq!(latest.version, "0.1.4");
        assert!(latest.newer_than(&old.version));
        for target in ["0.1.2", "0.1.4-beta.1"] {
            assert!(read(&row, target).unwrap().is_empty());
        }
        row.as_object_mut().unwrap().remove("languageHistory");
        assert!(read(&row, "0.1.4").unwrap().is_empty());
        row["id"] = json!("author.fr");
        row["official"] = json!(false);
        row["repository"] = json!("author/fr");
        assert_eq!(read(&row, "0.1.5").unwrap().len(), 1);
    }

    #[test]
    fn language_catalog_uses_the_newest_build_not_ahead_of_the_host() {
        let row = pack("plinth.locale-fr-fr", "0.1.5+rev.2");
        let latest = read(&row, "0.1.6").unwrap().pop().unwrap();
        assert!(latest.valid());
        assert_eq!(latest.version, "0.1.5+rev.2");
        assert_eq!(latest.min_plinth, "0.1.5");
        assert!(latest.compatible());
        assert!(!latest.is_update_for("0.1.6", false));
        assert!(read(&row, "0.1.4").unwrap().is_empty());

        let mut row = pack("plinth.locale-fr-fr", "0.1.7");
        row["languageHistory"] = json!([
            {"version":"0.1.3","sha256":"b".repeat(64)},
            {"version":"0.1.4+rev.3","sha256":"c".repeat(64)}
        ]);
        let fallback = read(&row, "0.1.6").unwrap().pop().unwrap();
        assert!(fallback.valid());
        assert_eq!(fallback.min_plinth, "0.1.4");
        assert_eq!(fallback.sha256, "c".repeat(64));
        assert!(
            fallback
                .url()
                .ends_with("plinth.locale-fr-fr-plinth-v0.1.4-r3.zip")
        );
    }

    #[test]
    fn legacy_detection_needs_the_original_manifest_marker() {
        let id = "plinth.locale-de-de";
        let header = |text| plinth_config::Json::parse(text).unwrap();
        let old = header(r#"{"winc":">=0.3.0"}"#);
        assert!(crate::legacy_language(id, "0.3.2", &old));
        assert!(!crate::legacy_language(id, "0.3.2", &header("{}")));
        assert!(!crate::legacy_language(
            id,
            "0.3.2",
            &header(r#"{"winc":"other"}"#)
        ));
        assert!(!crate::legacy_language(id, "0.3.3", &old));
        assert!(!crate::legacy_language(
            "plinth.locale-it-it",
            "0.3.2",
            &old
        ));
    }

    #[test]
    fn only_legacy_packs_can_cross_version_series() {
        for locale in ["ja-jp", "fr-fr", "ko-kr", "de-de"] {
            let id = format!("plinth.locale-{locale}");
            let release = read(&pack(&id, "0.1.3"), "0.1.3").unwrap().pop().unwrap();
            for version in ["0.3.0", "0.3.1", "0.3.2"] {
                assert!(release.is_update_for(version, true));
                assert!(!release.is_update_for(version, false));
            }
            assert!(!release.is_update_for("0.3.3", true));
            let future = read(&pack(&id, "0.3.2"), "0.3.2").unwrap().pop().unwrap();
            assert!(future.is_update_for("0.3.2", true));
            assert!(!future.is_update_for("0.3.2", false));
        }
        let other = read(&pack("plinth.locale-it-it", "0.1.3"), "0.1.3")
            .unwrap()
            .pop()
            .unwrap();
        assert!(!other.is_update_for("0.3.2", true));
    }

    #[test]
    fn rejects_ambiguous_or_untrusted_history_before_filtering() {
        let mut row = pack("plinth.locale-fr-fr", "0.1.4");
        let previous = json!({"version":"0.1.3","sha256":"b".repeat(64)});
        for history in [
            json!([previous, previous]),
            json!([{"version":"0.1.4","sha256":"c".repeat(64)}]),
            json!([{"version":"0.1.3","sha256":"bad"}]),
            json!([{"version":"0.1.3+rev.01","sha256":"b".repeat(64)}]),
        ] {
            row["languageHistory"] = history;
            assert!(read(&row, "0.1.5").is_err());
        }
        row["languageHistory"] = json!([]);
        for (field, value) in [
            ("categories", json!(["themes"])),
            ("repository", json!("DEEIX-AI/plinth-registry")),
            ("tag", json!("other")),
            ("minPlinth", json!("0.1.3")),
        ] {
            let mut invalid = row.clone();
            invalid[field] = value;
            assert!(read(&invalid, "0.1.4").is_err());
        }
        row["id"] = json!("author.fr");
        row["official"] = json!(false);
        row["repository"] = json!("author/fr");
        assert!(read(&row, "0.1.3").is_err());
    }
}
