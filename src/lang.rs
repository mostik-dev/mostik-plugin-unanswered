//! The plugin's own words in the call's language: that of Mostik's interface.

use mostik_plugin_api::{Lang, guest};

/// Picks by the call's language.
pub fn either<T>(ru: T, en: T) -> T {
    match guest::lang() {
        Lang::Ru => ru,
        Lang::En => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mostik_plugin_api::guest::in_lang;

    #[test]
    fn a_word_is_in_the_language_of_the_call() {
        assert_eq!(in_lang(Lang::Ru, || either("да", "yes")), "да");
        assert_eq!(in_lang(Lang::En, || either("да", "yes")), "yes");
    }
}
