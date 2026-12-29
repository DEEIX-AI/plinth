//! Keep the browser on its existing small word list.
use plinth_richtext::spell;
pub(super) type Dictionary = ();
#[derive(Default)]
pub(super) struct Cache(Vec<String>);
impl Cache {
    pub(super) fn prepare(&mut self, _: u64, custom: Vec<String>) -> Option<&'static Dictionary> {
        self.0 = custom;
        Some(&())
    }
    pub(super) fn accepts(&mut self, _: &Dictionary, w: &str) -> bool {
        spell::is_known_english_word(w, &self.0)
    }
}
pub(in crate::app) fn suggestions(w: &str) -> Vec<String> {
    spell::suggest_words(w, &[], 5)
}
