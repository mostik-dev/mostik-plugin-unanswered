//! The plugin's own chat: its welcome, the list below it, and the buttons of its messages. The user writes
//! nothing there and presses nothing to get the list: it keeps itself up to date (see `report`). A question is
//! let go by the «не жду» button by it. A button names what it is about (a question by its chat and time, never
//! by a place in a list), so a press of an older message does what it says, and a second one does no harm.

use mostik_plugin_api::{Effect, PostAuthor, action_mark, key_ok};

use crate::actions::stop_many;
use crate::host::Host;
use crate::lang::either;
use crate::report::{self, LIST};

/// The key of the welcome in the plugin's chat.
const WELCOME: &str = "welcome";
/// The action that stops waiting for a question: `s:<chat>:<ts>`.
const STOP: &str = "s";

/// A button of `action` that says `label`.
pub fn button(action: &str, label: &str) -> String {
    action_mark(action, label)
}

/// The «не жду» button of question `ts` of `chat`, when its action fits in a key.
pub fn stop_button(chat: &str, ts: u64) -> Option<String> {
    let action = format!("{STOP}:{chat}:{ts}");
    key_ok(&action).then(|| button(&action, either("не жду", "stop waiting")))
}

/// The welcome, what the plugin does, and the list below it as the looks left it. Written again each time
/// Mostik asks: the same again changes nothing in the chat, another version or language changes it in place,
/// and one that was not written (or left the chat) is written now.
pub fn hello(host: &mut impl Host) -> Result<Vec<Effect>, String> {
    Ok(vec![
        Effect::Post {
            key: Some(WELCOME.into()),
            text: welcome().into(),
        },
        report::live(host)?,
    ])
}

fn welcome() -> &'static str {
    either(
        "Здесь ваши вопросы в чатах, на которые ещё не ответили. Список ниже обновляется сам, пока Мостик \
         открыт: нажимать ничего не нужно.\n\
         • «не жду» убирает вопрос из списка.\n\
         • Если ответа нет больше 4 часов, я напомню (с 9 до 19). Срок можно увеличить в настройках.\n\
         • «Жду ответа» в меню любого сообщения: следить и за ним, даже без вопроса.\n\
         За сколько дней искать вопросы и что ещё можно выключить, в настройках плагина. Без ИИ, в Телемост я \
         ничего не отправляю.",
        "Here are your questions in chats that nobody answered yet. The list below keeps itself up to date while \
         Mostik is open: there is nothing to press.\n\
         • «stop waiting» takes a question off the list.\n\
         • If no answer comes in 4 hours, I remind you (from 9 to 19). A longer wait is in the settings.\n\
         • «Wait for an answer» in any message's menu: follow that one too, even with no question.\n\
         How many days back to look and what else to turn off is in the plugin's settings. No AI, and I send \
         nothing to Telemost.",
    )
}

/// What the button of `action` in message `n` does.
pub fn press(host: &mut impl Host, n: u64, action: &str) -> Result<Vec<Effect>, String> {
    let mut words = action.split(':');
    match words.next() {
        // A button for a list, of an earlier version: the list is there by itself now.
        Some(LIST) => Ok(vec![report::live(host)?]),
        Some(STOP) => {
            let (Some(chat), Some(ts), None) = (words.next(), words.next().and_then(|t| t.parse().ok()), words.next())
            else {
                return Err(format!("no action {action}"));
            };
            stop(host, n, action, chat, ts)
        }
        _ => Err(format!("no action {action}")),
    }
}

/// Stops waiting for question `ts` of `chat`: it leaves the list, and a reminder (message `n`) says so in place
/// of its button.
fn stop(host: &mut impl Host, n: u64, action: &str, chat: &str, ts: u64) -> Result<Vec<Effect>, String> {
    stop_many(host, &[(chat, ts)])?;
    let changed = host
        .own_post(n)
        .filter(|p| p.author == PostAuthor::Plugin && p.key.as_deref() != Some(LIST))
        .and_then(|p| Some((p.key?, pressed(&p.text, action)?)));
    let mut out: Vec<Effect> = changed
        .map(|(key, text)| Effect::Post { key: Some(key), text })
        .into_iter()
        .collect();
    out.push(report::live(host)?);
    Ok(out)
}

/// `text` with words saying it was done in place of the button of `action`.
fn pressed(text: &str, action: &str) -> Option<String> {
    let start = text.find(&format!("{{do:{action}|"))?;
    let end = start + text[start..].find('}')? + 1;
    let done = either("(больше не жду)", "(no longer waiting)");
    Some(format!("{}{done}{}", &text[..start], &text[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Fake, chat, said};
    use crate::store::{ChatState, Entry, Index, Open, Status};
    use mostik_plugin_api::{Lang, MessageView, PostView, guest::in_lang};

    fn posted(effects: &[Effect]) -> Vec<(Option<String>, String)> {
        effects
            .iter()
            .filter_map(|e| match e {
                Effect::Post { key, text } => Some((key.clone(), text.clone())),
                _ => None,
            })
            .collect()
    }

    /// A chat whose question at `ts` the last look left open.
    fn looked(text: &str) -> (Fake, u64) {
        let ask = MessageView {
            mine: true,
            ..said("c1", 300, "Я", text)
        };
        let mut host = Fake::new(vec![chat("c1", "dev")], vec![ask.clone()]);
        host.clock = mostik_plugin_api::Clock {
            ts: crate::fake::NOW,
            utc_offset_min: 180,
        };
        let mut index = Index::load(&mut host);
        index.chats.insert(
            "c1".into(),
            Entry {
                at: ask.ts,
                newest: ask.ts,
                read_at: ask.ts,
                since: ask.ts - 30 * crate::time::DAY,
                open: vec![Open {
                    ts: ask.ts,
                    thread: None,
                    text: text.into(),
                    status: Status::Waiting,
                    marked: false,
                    from: None,
                    replies: 0,
                    reactions: String::new(),
                    thread_at: 0,
                }],
            },
        );
        index.save(&mut host, None).unwrap();
        (host, ask.ts)
    }

    #[test]
    fn the_welcome_has_nothing_to_press_and_the_list_comes_with_it() {
        let (mut host, _) = looked("Залил?");
        let first = in_lang(Lang::Ru, || hello(&mut host)).unwrap();
        let [(welcome_key, text), (list_key, list)] = &posted(&first)[..] else {
            panic!("{first:?}")
        };
        assert_eq!(
            (welcome_key.as_deref(), list_key.as_deref()),
            (Some(WELCOME), Some(LIST))
        );
        assert!(
            text.starts_with("Здесь ваши вопросы") && !text.contains("{do:"),
            "{text}"
        );
        assert!(!text.contains(['—', '–', '→']), "{text}");
        assert!(list.contains("«Залил?»"), "{list}");
        // Asked again, the same messages under the same keys: Mostik changes nothing.
        assert_eq!(in_lang(Lang::Ru, || hello(&mut host)).unwrap(), first);
        // No request: a welcome may make none.
        assert!(host.asked.is_empty(), "{:?}", host.asked);
        let english = in_lang(Lang::En, || hello(&mut host)).unwrap();
        assert!(posted(&english)[0].1.starts_with("Here are your questions"));
        for lang in [Lang::Ru, Lang::En] {
            let m = in_lang(lang, welcome);
            assert!(m.chars().count() <= mostik_plugin_api::limits::MAX_POST);
            assert_eq!(mostik_plugin_api::text_problem(m, true), None);
        }
    }

    #[test]
    fn a_button_of_a_list_of_before_shows_the_list_as_it_is() {
        let (mut host, _) = looked("Кто владелец?");
        for action in ["list", "list:14:all", "list:7:c1"] {
            let out = in_lang(Lang::Ru, || press(&mut host, 1, action).unwrap());
            assert!(matches!(&posted(&out)[..], [(Some(k), list)] if k == LIST && list.contains("Кто владелец?")));
        }
        assert!(host.asked.is_empty() && press(&mut host, 1, "s:c1").is_err() && press(&mut host, 1, "x").is_err());
    }

    #[test]
    fn stop_waiting_takes_it_off_the_list_and_says_so_in_a_reminder() {
        let (mut host, ts) = looked("Залил?");
        let action = format!("s:c1:{ts}");
        // In the list: it is gone from it.
        let list = in_lang(Lang::Ru, || report::live(&mut host)).unwrap();
        let Effect::Post { text, .. } = &list else { panic!() };
        host.posts.push(PostView {
            n: 4,
            ts: 1,
            edited: None,
            author: PostAuthor::Plugin,
            key: Some(LIST.into()),
            text: text.clone(),
        });
        let out = in_lang(Lang::Ru, || press(&mut host, 4, &action).unwrap());
        let [(key, list)] = &posted(&out)[..] else {
            panic!("{out:?}")
        };
        assert_eq!(key.as_deref(), Some(LIST));
        assert!(
            !list.contains("Залил?") && list.starts_with("Вопросов без ответа"),
            "{list}"
        );
        assert_eq!(ChatState::load(&mut host, "c1").dismissed, [ts]);
        // In a reminder: its button says it was done, and the list is changed too.
        let (mut host, ts) = looked("Залил?");
        let text = format!(
            "Ждут ответа больше 4 часов: 2\n• 5 ч · dev: «Залил?» {{link:c1:{ts}}} {{do:{action}|не жду}}\n• 6 ч · dev: \
             «А это?» {{do:s:c1:{ts}0|не жду}}"
        );
        host.posts.push(PostView {
            n: 5,
            ts: 1,
            edited: None,
            author: PostAuthor::Plugin,
            key: Some("remind:1".into()),
            text,
        });
        let out = in_lang(Lang::Ru, || press(&mut host, 5, &action).unwrap());
        let [(key, changed), (list_key, _)] = &posted(&out)[..] else {
            panic!("{out:?}")
        };
        assert_eq!((key.as_deref(), list_key.as_deref()), (Some("remind:1"), Some(LIST)));
        assert!(
            changed.contains("«Залил?» {link:c1:") && changed.contains("} (больше не жду)\n"),
            "{changed}"
        );
        // The other question's button stays.
        assert!(changed.contains("0|не жду}"), "{changed}");
        // Again, or in a message that is not there: let go still, the list as it is.
        let again = in_lang(Lang::Ru, || press(&mut host, 9, &action).unwrap());
        assert!(matches!(&posted(&again)[..], [(Some(k), _)] if k == LIST));
        assert_eq!(ChatState::load(&mut host, "c1").dismissed, [ts]);
    }

    #[test]
    fn actions_fit_mostiks_keys() {
        let chat = format!("c{}", "0123456789abcdef".repeat(2));
        assert!(stop_button(&chat, u64::MAX).is_some());
        assert_eq!(stop_button(&"x".repeat(70), 1), None);
    }
}
