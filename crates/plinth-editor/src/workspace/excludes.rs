//! A shared workspace filter for the tree, file index and project search.

use std::path::Path;

#[derive(Default)]
pub(super) struct Excludes {
    pub(super) patterns: Vec<String>,
    #[cfg(not(target_arch = "wasm32"))]
    compiled: Option<ignore::overrides::Override>,
}

impl Excludes {
    pub(super) fn set(&mut self, patterns: &[String]) -> bool {
        if self.patterns == patterns {
            return false;
        }
        self.patterns = patterns.to_vec();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut builder = ignore::overrides::OverrideBuilder::new("");
            for pattern in patterns.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
                for glob in relative_globs(pattern) {
                    // Keep valid patterns even when a rule is being edited.
                    let _ = builder.add(&format!("!{glob}"));
                }
            }
            self.compiled = builder.build().ok();
        }
        true
    }

    pub(super) fn matches(&self, path: &Path, directory: bool) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.compiled
                .as_ref()
                .is_some_and(|rules| rules.matched(path, directory).is_ignore())
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (path, directory);
            false
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn relative_globs(pattern: &str) -> [String; 2] {
    let pattern = pattern.trim_end_matches('/');
    let anchored = pattern.starts_with("./") || pattern.starts_with('/');
    let body = pattern.trim_start_matches("./").trim_start_matches('/');
    let base = if anchored || body.contains('/') {
        format!("/{body}")
    } else {
        format!("**/{body}")
    };
    let descendants = format!("{base}/**");
    [base, descendants]
}
