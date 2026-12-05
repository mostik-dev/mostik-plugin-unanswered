//! Folding texts for matching, and writing them into notices and drafts on one line.

use mostik_plugin_api::{draft_problem, unmarked};

use crate::lang::either;

/// Lowercase, `ё` -> `е`.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            c if c.is_ascii() => out.push(c.to_ascii_lowercase()),
            'а'..='я' => out.push(c),
            'А'..='Я' => out.push(char::from_u32(c as u32 + 32).unwrap_or(c)),
            'ё' | 'Ё' => out.push('е'),
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

pub fn word_char(c: char) -> bool {
    match c {
        c if c.is_ascii() => c.is_ascii_alphanumeric() || c == '_',
        'а'..='я' | 'А'..='Я' | 'ё' | 'Ё' => true,
        c => c.is_alphanumeric(),
    }
}

/// How many words `s` has.
pub fn words(s: &str) -> usize {
    s.split(|c: char| !word_char(c)).filter(|w| !w.is_empty()).count()
}

/// `s` on one line, at most `cut` chars and `…` where it is cut: lines join with ` / `, spaces
/// collapse, and the quotes «» it is shown in become "".
pub fn snippet(s: &str, cut: usize) -> String {
    let mut out = String::new();
    let (mut n, mut gap) = (0, "");
    for c in s.chars() {
        if c == '\n' {
            gap = " / ";
            continue;
        }
        if c.is_whitespace() {
            if gap.is_empty() {
                gap = " ";
            }
            continue;
        }
        if !out.is_empty() && !gap.is_empty() {
            let len = gap.chars().count();
            if n + len >= cut {
                out.push('…');
                return out;
            }
            n += len;
            out += gap;
        }
        gap = "";
        if n >= cut {
            out.push('…');
            return out;
        }
        out.push(match c {
            '«' | '»' => '"',
            c => c,
        });
        n += 1;
    }
    out
}

/// `s` as a draft may quote it, at most `cut` chars: on one line, links and sites as a word, mentions as
/// names, no markup; none when Mostik would refuse it still. Text in a draft goes out as the user's words
/// once inserted: a link written to pass for another, hidden markup or a mention by ID are refused.
pub fn for_draft(s: &str, cut: usize) -> Option<String> {
    let words: Vec<String> = snippet(s, cut)
        .split(' ')
        .map(|w| match w {
            w if w.contains("://") || site(w) => either("(ссылка)", "(link)").into(),
            w => w.trim_start_matches('@').to_owned(),
        })
        .collect();
    let mut text = unmarked(&words.join(" ").replace('`', "'").replace("](", "] ("));
    for mark in ["**", "__", "~~", "++"] {
        while text.contains(mark) {
            text = text.replace(mark, &mark[..1]);
        }
    }
    (!text.trim().is_empty() && draft_problem(&text).is_none()).then_some(text)
}

/// A word with a site's name in it that has letters outside ASCII and a Latin top level (`пример.com`):
/// Mostik takes it for a site's name written to pass for another.
fn site(word: &str) -> bool {
    word.split(|c: char| !(c.is_alphanumeric() || c == '.' || c == '-'))
        .any(|run| {
            let host = run.trim_matches(['.', '-']);
            let top = host.rsplit('.').next().unwrap_or_default();
            host.contains('.') && !host.is_ascii() && top.len() >= 2 && top.chars().all(|c| c.is_ascii_alphabetic())
        })
}

/// The first words of `s` that make a search query of at most `max` chars.
pub fn query(s: &str, max: usize) -> String {
    let mut out = String::new();
    for word in s.split(|c: char| !word_char(c)).filter(|w| !w.is_empty()) {
        if out.chars().count() + word.chars().count() + 1 > max {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out += word;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_lowers_and_drops_yo() {
        assert_eq!(fold("Нашёл ЁЖИКА, OK"), "нашел ежика, ok");
    }

    #[test]
    fn snippets_are_one_line_and_cut() {
        assert_eq!(snippet("  Кто   владелец?\n\nТаблицы  ", 80), "Кто владелец? / Таблицы");
        assert_eq!(snippet("раз два три", 7), "раз два…");
        assert_eq!(snippet("«цитата»", 80), "\"цитата\"");
        assert_eq!(snippet("", 10), "");
        assert_eq!(snippet("ровно", 5), "ровно");
    }

    #[test]
    fn a_draft_quotes_plain_text() {
        use mostik_plugin_api::{Lang, guest::in_lang};
        let shown = |s: &str| in_lang(Lang::Ru, || for_draft(s, 80));
        assert_eq!(shown("см. https://x.ru/a?b=1 тут").as_deref(), Some("см. (ссылка) тут"));
        assert_eq!(
            shown("зайди на пример.com, там").as_deref(),
            Some("зайди на (ссылка) там")
        );
        assert_eq!(shown("т.е. v1.2 и a.b.com").as_deref(), Some("т.е. v1.2 и a.b.com"));
        assert_eq!(shown("**срочно** нужен `код`").as_deref(), Some("*срочно* нужен 'код'"));
        assert_eq!(shown("@Вера [тут](x) глянь").as_deref(), Some("Вера [тут] (x) глянь"));
        assert_eq!(shown("смешанное слово PАY"), None);
        assert_eq!(shown("  "), None);
    }

    #[test]
    fn words_are_counted_and_taken_for_a_query() {
        assert_eq!(words("Залил?"), 1);
        assert_eq!(words("Кто знает, где PAY-12?"), 5);
        assert_eq!(query("Кто знает, где PAY-12? Срочно", 16), "Кто знает где");
        assert_eq!(query("???", 10), "");
    }
}
