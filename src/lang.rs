//! The plugin's own words in the call's language. Its arguments and cues are read in both languages.

use mostik_plugin_api::{Lang, guest};

/// Picks by the call's language.
pub fn either<T>(ru: T, en: T) -> T {
    match guest::lang() {
        Lang::Ru => ru,
        Lang::En => en,
    }
}

/// `format!` with a template per language, same arguments.
macro_rules! tr {
    ($ru:literal, $en:literal $(, $($args:tt)*)?) => {
        match ::mostik_plugin_api::guest::lang() {
            ::mostik_plugin_api::Lang::Ru => format!($ru $(, $($args)*)?),
            ::mostik_plugin_api::Lang::En => format!($en $(, $($args)*)?),
        }
    };
}
pub(crate) use tr;

/// `n` with its noun: Russian 1/2/5 forms, English singular/plural.
pub fn plural(n: usize, ru: [&str; 3], en: [&str; 2]) -> String {
    let ru = match (n % 10, n % 100) {
        (_, 11..=14) => ru[2],
        (1, _) => ru[0],
        (2..=4, _) => ru[1],
        _ => ru[2],
    };
    let en = if n == 1 { en[0] } else { en[1] };
    format!("{n} {}", either(ru, en))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mostik_plugin_api::guest::in_lang;

    #[test]
    fn numbers_take_their_words() {
        let replies = |n| plural(n, ["ответ", "ответа", "ответов"], ["reply", "replies"]);
        in_lang(Lang::Ru, || {
            let said: Vec<String> = [0, 1, 2, 5, 11, 21, 22, 112].map(replies).into();
            assert_eq!(
                said,
                [
                    "0 ответов",
                    "1 ответ",
                    "2 ответа",
                    "5 ответов",
                    "11 ответов",
                    "21 ответ",
                    "22 ответа",
                    "112 ответов"
                ]
            );
        });
        in_lang(Lang::En, || {
            assert_eq!((replies(1), replies(21)), ("1 reply".into(), "21 replies".into()))
        });
    }

    #[test]
    fn a_text_is_in_the_language_of_the_call() {
        let n = 3;
        let text = || tr!("их {n}: {}", "{n} of them: {}", either("да", "yes"));
        assert_eq!(in_lang(Lang::Ru, text), "их 3: да");
        assert_eq!(in_lang(Lang::En, text), "3 of them: yes");
    }
}
