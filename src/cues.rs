//! What tells a question, a request and a question taken back. A guess by signs and words, in Russian
//! and English: what it misses the user marks by hand, what it takes wrongly they dismiss.

use crate::text::{fold, word_char, words};

/// Words that ask without a `?`. Folded: a word start, a whole word after `=`, or a phrase.
const ASKING: &[&str] = &[
    "подскаж",
    "кто знает",
    "кто-нибудь знает",
    "правильно понимаю",
    "верно понимаю",
    "верно ли",
    "можно ли",
    "нужно ли",
    "есть ли",
    "в курсе ли",
    "does anyone",
    "do we know",
    "should we",
    "can we",
    "am i right",
];

/// Words that ask someone to do something.
const REQUESTS: &[&str] = &[
    "=посмотри",
    "=посмотрите",
    "=посмотришь",
    "=глянь",
    "=гляньте",
    "=глянешь",
    "=глянете",
    "=пришлите",
    "=пришлешь",
    "=скинь",
    "=скиньте",
    "=скинешь",
    "=проверь",
    "=проверьте",
    "=проверишь",
    "=сделай",
    "=сделайте",
    "=сделаешь",
    "=напиши",
    "=напишите",
    "=напишешь",
    "=ответь",
    "=ответьте",
    "=помоги",
    "=помогите",
    "=поможешь",
    "=подтверди",
    "=подтвердите",
    "=можешь",
    "=можете",
    "=сможешь",
    "=сможете",
    "не мог бы",
    "не могла бы",
    "не могли бы",
    "будь добр",
    "будьте добры",
    "дай знать",
    "дайте знать",
    "=please",
    "=pls",
    "can you",
    "could you",
    "would you",
    "take a look",
    "have a look",
    "let me know",
];

/// Words that ask, or tell what came: «Пришли отчёт», «@Борис пришли отчёт», but «Деньги пришли», «Мы
/// пришли», «Вчера пришли документы», «Деньги пришли на счёт» (see [`sends`]).
const SEND_OR_CAME: &[&str] = &["пришли"];
/// Who came, and when, before such a word; where to or from, and how, after it.
const CAME_WHO: &[&str] = &["мы", "вы", "они", "все", "люди", "ребята", "гости"];
const CAME_WHEN: &[&str] = &["вчера", "позавчера", "уже", "наконец", "недавно", "давно", "только"];
#[rustfmt::skip]
const CAME_HOW: &[&str] = &[
    "в", "во", "на", "к", "ко", "из", "от", "с", "со", "по", "за", "до", "вовремя", "наконец", "уже", "только",
    "обратно", "домой", "раньше", "позже", "вместе", "сегодня", "вчера", "утром", "днем", "вечером", "ночью", "все",
    "оба",
];

/// Words after which a request begins as if a clause did: «Пожалуйста, пришли» and «пожалуйста пришли».
const POLITE: &[&str] = &["пожалуйста", "плиз", "плз", "please"];

/// Words of the asker that take their question back.
const CLOSING: &[&str] = &[
    "неактуальн",
    "не актуальн",
    "=отбой",
    "=разобрался",
    "=разобралась",
    "=разобрались",
    "снимаю вопрос",
    "вопрос снят",
    "уже не нужн",
    "уже не надо",
    "передумал",
    "сам справил",
    "сама справил",
    "=решилось",
    "never mind",
    "=nevermind",
    "=nvm",
    "figured it out",
    "no longer needed",
    "ignore that",
];

/// The same, only in a short message: «Нашёл!», but not «нашёл схему, но не владельца».
const SHORT_CLOSING: &[&str] = &[
    "=нашел",
    "=нашла",
    "=нашлось",
    "=забей",
    "=забейте",
    "found it",
    "=solved",
];
const SHORT: usize = 3;

/// Chars scanned: the head and tail of a text.
const START: usize = 800;
const END: usize = 400;

/// Folded text indexed by word starts.
struct Starts {
    folded: String,
    /// Word starts by first letter.
    at: Vec<(char, usize)>,
}

impl Starts {
    fn of(s: &str) -> Self {
        let folded = fold(&ends(s));
        let mut at = Vec::new();
        let mut inside = false;
        for (i, c) in folded.char_indices() {
            if word_char(c) && !inside {
                at.push((c, i));
            }
            inside = word_char(c);
        }
        at.sort_unstable();
        Starts { folded, at }
    }

    fn has(&self, cue: &str) -> bool {
        let (word, whole) = cue.strip_prefix('=').map_or((cue, false), |w| (w, true));
        self.at(word, whole).next().is_some()
    }

    /// Where `word` begins a word: the whole word when `whole`.
    fn at<'a>(&'a self, word: &'a str, whole: bool) -> impl Iterator<Item = usize> + 'a {
        let first = word.chars().next();
        let from = first.map_or(self.at.len(), |f| self.at.partition_point(|(c, _)| *c < f));
        self.at[from..]
            .iter()
            .take_while(move |(c, _)| Some(*c) == first)
            .map(|(_, i)| *i)
            .filter(move |i| {
                let rest = &self.folded[*i..];
                rest.starts_with(word) && !(whole && rest[word.len()..].starts_with(word_char))
            })
    }

    /// Whether `word` is there, as a whole word, asking rather than telling what came (see [`sends`]).
    fn sends(&self, word: &str) -> bool {
        self.at(word, true)
            .any(|i| sends(&self.folded[..i], &self.folded[i + word.len()..]))
    }

    fn any(&self, cues: &[&str]) -> bool {
        cues.iter().any(|w| self.has(w))
    }
}

/// Head and tail of a long text; short ones whole.
fn ends(s: &str) -> std::borrow::Cow<'_, str> {
    // Chars never outnumber bytes.
    if s.len() <= START + END {
        return s.into();
    }
    let n = s.chars().count();
    if n <= START + END {
        return s.into();
    }
    let head: String = s.chars().take(START).collect();
    let tail: String = s.chars().skip(n - END).collect();
    // Do not start the tail mid-word.
    let tail = tail.find(|c: char| !word_char(c)).map_or("", |at| &tail[at..]);
    format!("{head}\n{tail}").into()
}

/// A word ending in `?` (not of a link) or words that ask.
pub fn question(s: &str) -> bool {
    let s = ends(s);
    marked(&s) || Starts::of(&s).any(ASKING)
}

/// Words that ask someone to do something.
pub fn request(s: &str) -> bool {
    let starts = Starts::of(s);
    starts.any(REQUESTS) || SEND_OR_CAME.iter().any(|w| starts.sends(w))
}

/// Whether a word that asks or tells what came ([`SEND_OR_CAME`]), between `before` and `after`, asks. It tells
/// what came when nothing follows it in its sentence («Деньги пришли.»), when who came or when is before it
/// («Мы пришли», «Вчера пришли документы»), and, but where a clause begins, when where to or how follows it
/// («Деньги пришли на счёт», «Деньги пришли, спасибо»; «Пришли в чат ссылку», «Пришли, пожалуйста» ask).
fn sends(before: &str, after: &str) -> bool {
    let after = after.trim_start_matches([' ', '\t']);
    if after.is_empty() || after.starts_with(['.', '!', '?', '…', '\n', ')', ';', '/']) {
        return false;
    }
    let last = before
        .rsplit(|c: char| !word_char(c))
        .find(|w| !w.is_empty())
        .unwrap_or("");
    let clause = opens(before);
    if !clause && (CAME_WHO.contains(&last) || CAME_WHEN.contains(&last)) {
        return false;
    }
    let next = after.split(|c: char| !word_char(c)).next().unwrap_or("");
    clause || !(after.starts_with(',') || CAME_HOW.contains(&next))
}

/// Whether a word after `before` begins a clause: it is the first of the text or of a line, or comes after a
/// sign that ends or parts one, a mention («@Борис пришли»), or a polite word ([`POLITE`]).
fn opens(before: &str) -> bool {
    let before = before.trim_end_matches([' ', '\t']);
    // A line break is ` / ` in a text kept on one line (`text::snippet`).
    let parts = [
        '\n', '.', ',', '!', '?', ';', ':', '(', '«', '"', '—', '–', '-', '…', '/',
    ];
    if before.is_empty() || before.ends_with(parts) {
        return true;
    }
    let last = before.rsplit(|c: char| !word_char(c)).next().unwrap_or("");
    // A mention where a clause begins: «@Борис пришли», not «Мы с @Борис пришли».
    let head = &before[..before.len() - last.len()];
    let mention = head.strip_suffix('@').is_some_and(opens);
    mention || POLITE.contains(&last)
}

/// Words that take a question back: «разобрался», «неактуально».
pub fn closes(s: &str) -> bool {
    let starts = Starts::of(s);
    starts.any(CLOSING) || (words(s) <= SHORT && starts.any(SHORT_CLOSING))
}

/// It mentions someone: `@` before a name, as Mostik writes a mention for plugins.
pub fn addressed(s: &str) -> bool {
    let mut before = ' ';
    for (i, c) in s.char_indices() {
        if c == '@' && !word_char(before) && s[i + 1..].starts_with(word_char) {
            return true;
        }
        before = c;
    }
    false
}

fn marked(s: &str) -> bool {
    s.contains('?')
        && s.split_whitespace().any(|w| {
            let end = w.trim_end_matches([')', '»', '"', '\'', '*', '_', '.', ',', '!', '…']);
            end.ends_with('?') && !w.contains("://")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_go_by_signs_and_words() {
        for s in [
            "Как быть?",
            "(а зачем?)",
            "что??",
            "Подскажите порядок полей",
            "Верно ли это",
            "does anyone know",
        ] {
            assert!(question(s), "{s}");
        }
        for s in ["", "Готово!", "https://a.ru/x?", "см. https://a.ru/x?y=1 там", "a?b"] {
            assert!(!question(s), "{s}");
        }
        // Long text: head and tail only.
        assert!(question(&format!("{} а зачем?", "пункт ".repeat(2000))));
        assert!(!question(&format!(
            "{}зачем? {}",
            "пункт ".repeat(500),
            "пункт ".repeat(500)
        )));
    }

    #[test]
    fn requests_are_whole_words() {
        for s in [
            "Посмотри PR, пожалуйста",
            "Глянешь вечером",
            "could you check it",
            "Пришлёшь логи",
        ] {
            assert!(request(s), "{s}");
        }
        for s in ["Посмотрим завтра", "Я посмотрел", "Проверено", "пришлось"]
        {
            assert!(!request(s), "{s}");
        }
    }

    #[test]
    fn a_word_that_also_tells_what_came_asks_by_the_words_around_it() {
        for s in [
            "Пришли отчёт",
            "Привет, пришли файл",
            "Пожалуйста пришли логи",
            "Логи упали.\nПришли конфиг",
            "Деньги пришли. Пришли чек",
            "Логи упали. / Пришли конфиг",
            "@Борис пришли отчёт",
            "До вечера пришли отчёт",
            "Сегодня пришли отчёт",
            "Пришли в чат ссылку",
            "Пришли, пожалуйста, файл",
            "Пришли мне логи",
            "@Борис пришли в чат ссылку",
            "@Борис пришли, пожалуйста, файл",
            "@Борис пришли сегодня отчёт",
        ] {
            assert!(request(s), "{s}");
        }
        for s in [
            "Деньги пришли. Еще раз спасибо",
            "Деньги пришли",
            "Мы пришли",
            "Мы пришли к выводу",
            "Вчера пришли документы",
            "Деньги пришли на счёт",
            "Деньги пришли, спасибо",
            "Документы уже пришли от банка",
            "Деньги пришли сегодня утром.",
            "Мы с @boris пришли вовремя",
            "Пришлось ждать",
        ] {
            assert!(!request(s), "{s}");
        }
    }

    #[test]
    fn a_question_is_taken_back_by_words() {
        for s in [
            "Разобрался, спасибо",
            "Уже неактуально",
            "Нашёл!",
            "Всё, нашла",
            "never mind",
            "Отбой",
        ] {
            assert!(closes(s), "{s}");
        }
        for s in [
            "Найдёшь?",
            "Решили так",
            "актуально",
            "Нашёл схему, но не владельца",
            "Мы разобрали задачу",
        ] {
            assert!(!closes(s), "{s}");
        }
    }

    #[test]
    fn a_mention_is_an_at_before_a_name() {
        assert!(addressed("@Борис посмотри"));
        assert!(addressed("Вопрос к (@Вера Ш)"));
        assert!(!addressed("пиши на a@b.ru"));
        assert!(!addressed("@ всем"));
        assert!(!addressed("email@"));
    }
}
