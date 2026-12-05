//! Items of a message's menu: wait for an answer to it, and stop waiting. Each changes the list of the plugin's
//! chat in place, and says what it did in a notice.

use std::collections::BTreeMap;

use mostik_plugin_api::limits::MAX_NOTICE;
use mostik_plugin_api::{ChatView, Effect, MessageView, text_problem};

use crate::host::Host;
use crate::lang::either;
use crate::report;
use crate::store::{self, ChatState, Index, KEPT_TEXT, Marked, Open, Status};
use crate::text::{query, snippet};

pub const WAIT: &str = "wait";
pub const STOP: &str = "stop-waiting";
/// The switch of both items: off, they are not in the menu.
pub const MENU: &str = "menu";

/// How much of a message a notice shows.
const NOTICED: usize = 60;

pub fn act(host: &mut impl Host, action: &str, chat: &ChatView, message: &MessageView) -> Result<Vec<Effect>, String> {
    match action {
        WAIT => wait(host, chat, message),
        STOP => stop(host, chat, message),
        _ => Err(format!("no action {action}")),
    }
}

fn notice(text: String) -> Vec<Effect> {
    vec![Effect::Notice { text }]
}

/// The message as a notice quotes it: its text, or its first file.
fn named(message: &MessageView, cut: usize) -> String {
    let text = match message.text.trim() {
        "" => message.files.first().map_or("", String::as_str),
        text => text,
    };
    snippet(text, cut)
}

/// `template` with `{}` for the message, which goes out where Mostik would refuse it.
fn about(template: [&str; 2], message: &MessageView) -> String {
    let quoted = named(message, NOTICED);
    let with = either(template[0], template[1]).replace("{}", &format!("«{quoted}»"));
    match quoted.is_empty() || text_problem(&with, false).is_some() || with.chars().count() > MAX_NOTICE {
        true => either(template[0], template[1]).replace(" {}", ""),
        false => with,
    }
}

fn wait(host: &mut impl Host, chat: &ChatView, message: &MessageView) -> Result<Vec<Effect>, String> {
    let readable = host.chats()?.iter().any(|c| c.id == chat.id && c.read);
    if !readable {
        return Ok(notice(
            either(
                "Этот чат плагину пока не виден: Мостик ещё загружает чаты, попробуйте через минуту.",
                "The plugin does not see this chat yet: Mostik is still loading chats, try in a minute.",
            )
            .into(),
        ));
    }
    let mut state = ChatState::load(host, &chat.id);
    if state.marked_at(message.ts).is_some() {
        return Ok(notice(about(
            [
                "Уже жду ответа на {}; снять: «Больше не жду».",
                "Already waiting for an answer to {}; to stop: «Stop waiting».",
            ],
            message,
        )));
    }
    let Some((thread, mine, replies)) = place(host, chat, message) else {
        return Ok(notice(
            either(
                "Не нашёл это сообщение в истории чата: отметить можно сообщение с текстом.",
                "Did not find this message in the chat's history: a message with text can be marked.",
            )
            .into(),
        ));
    };
    let text = named(message, KEPT_TEXT);
    let from = (!mine).then(|| message.author.clone());
    state.marked.push(Marked {
        ts: message.ts,
        thread,
        author: message.author.clone(),
        mine,
        text: text.clone(),
    });
    state.dismissed.retain(|ts| *ts != message.ts);
    let now = store::now(host).max(message.ts);
    state.save(host, &chat.id, now)?;
    // Until the chat is checked, the list tells of it as marked now.
    let mut index = Index::load(host);
    let entry = index.chats.entry(chat.id.clone()).or_default();
    entry.open.retain(|o| o.ts != message.ts);
    entry.open.push(Open {
        ts: message.ts,
        thread,
        text,
        status: Status::Waiting,
        marked: true,
        from,
        replies,
        reactions: String::new(),
        thread_at: 0,
    });
    entry.open.sort_by_key(|o| o.ts);
    index.save(host, None)?;
    store::save_now(host, now)?;
    Ok(vec![
        report::live(host)?,
        Effect::Notice {
            text: about(
                [
                    "Жду ответа на {}: он в списке «Кто мне не ответил», если не ответят, напомню.",
                    "Waiting for an answer to {}: it is on the list of «Who hasn't answered me», with a reminder if \
                     none comes.",
                ],
                message,
            ),
        },
    ])
}

/// Where the message is: the thread it is in, whether the user wrote it, and its replies. A message of the
/// chat itself is the first after the moment before it; a reply in a thread is found by its words.
fn place(host: &mut impl Host, chat: &ChatView, message: &MessageView) -> Option<(Option<u64>, bool, u32)> {
    let at = |list: &[MessageView]| list.iter().find(|m| m.ts == message.ts).cloned();
    if let Some(m) = host
        .after(&chat.id, message.ts.saturating_sub(1))
        .ok()
        .and_then(|p| at(&p.messages))
    {
        return Some((None, m.mine, m.replies));
    }
    let words = query(&message.text, 100);
    if words.is_empty() {
        return None;
    }
    let found = host.search(&chat.id, &words).ok()?;
    at(&found.messages).map(|m| (m.thread, m.mine, m.replies))
}

fn stop(host: &mut impl Host, chat: &ChatView, message: &MessageView) -> Result<Vec<Effect>, String> {
    stop_many(host, &[(&chat.id, message.ts)])?;
    Ok(vec![
        report::live(host)?,
        Effect::Notice {
            text: about(
                ["Больше не жду ответа на {}.", "No longer waiting for an answer to {}."],
                message,
            ),
        },
    ])
}

/// Stops waiting for the messages `asks` (chat, time): each found as a question no more, marked or not;
/// not reminded of, nor told answered. Each chat is read and written once.
pub fn stop_many(host: &mut impl Host, asks: &[(&str, u64)]) -> Result<(), String> {
    let mut by_chat: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    for (chat, ts) in asks {
        by_chat.entry(chat).or_default().push(*ts);
    }
    let latest = asks.iter().map(|(_, ts)| *ts).max().unwrap_or(0);
    let now = store::now(host).max(latest);
    for (chat, stopped) in &by_chat {
        let mut state = ChatState::load(host, chat);
        state.marked.retain(|m| !stopped.contains(&m.ts));
        for ts in stopped {
            if !state.dismissed.contains(ts) {
                state.dismissed.push(*ts);
            }
        }
        state.save(host, chat, now)?;
    }
    let mut index = Index::load(host);
    let mut changed = false;
    for (chat, stopped) in &by_chat {
        if let Some(entry) = index.chats.get_mut(*chat) {
            let before = entry.open.len();
            entry.open.retain(|o| !stopped.contains(&o.ts));
            changed |= entry.open.len() != before;
        }
    }
    if changed {
        index.save(host, None)?;
    }
    let mut reminded = store::Reminded::load(host, now);
    let before = reminded.0.len();
    for (chat, ts) in asks {
        reminded.0.remove(&store::asked(chat, *ts));
    }
    if reminded.0.len() != before {
        reminded.save(host)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Fake, chat, said};
    use mostik_plugin_api::{Lang, guest::in_lang};

    fn mine(m: MessageView) -> MessageView {
        MessageView { mine: true, ..m }
    }

    /// The message as a menu item gets it: no thread, no `mine`.
    fn menu(m: &MessageView) -> MessageView {
        MessageView {
            chat: m.chat.clone(),
            ts: m.ts,
            author: m.author.clone(),
            text: m.text.clone(),
            files: m.files.clone(),
            ..MessageView::default()
        }
    }

    /// The notice of a reply, after the list it changes in place.
    fn notice_of(effects: &[Effect]) -> &str {
        match effects {
            [.., Effect::Notice { text }] => text,
            other => panic!("{other:?}"),
        }
    }

    /// The list of the plugin's chat as a reply changes it in place.
    fn list_of(effects: &[Effect]) -> &str {
        match effects {
            [Effect::Post { key: Some(k), text }, Effect::Notice { .. }] if k == report::LIST => text,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_mark_mostik_would_refuse_whole_is_listed_plainer() {
        // Each part passes Mostik's checks, together they have too many emoji selectors.
        let text = format!("{}?", "❤️".repeat(32));
        let ask = mine(said("c1", 60, "Я", &text));
        let mut host = Fake::new(vec![chat("c1", "❤️")], vec![ask.clone()]);
        let out = in_lang(Lang::Ru, || {
            act(&mut host, WAIT, &chat("c1", "❤️"), &menu(&ask)).unwrap()
        });
        let list = list_of(&out);
        assert_eq!(text_problem(list, true), None, "{list}");
        assert!(
            list.contains(&format!("{{link:c1:{}}}", ask.ts)) && list.contains("|не жду}"),
            "{list}"
        );
        let out = in_lang(Lang::Ru, || {
            act(&mut host, STOP, &chat("c1", "❤️"), &menu(&ask)).unwrap()
        });
        assert!(!list_of(&out).contains("{link:"), "{out:?}");
    }

    #[test]
    fn a_message_of_the_chat_is_marked_and_stops_being() {
        let ask = mine(said("c1", 60, "Я", "Посмотришь PR?"));
        let mut host = Fake::new(vec![chat("c1", "dev")], vec![ask.clone()]);
        in_lang(Lang::Ru, || {
            let out = act(&mut host, WAIT, &chat("c1", "dev"), &menu(&ask)).unwrap();
            assert_eq!(
                notice_of(&out),
                "Жду ответа на «Посмотришь PR?»: он в списке «Кто мне не ответил», если не ответят, напомню."
            );
            assert!(
                list_of(&out).contains(&format!(
                    "«Посмотришь PR?» {{link:c1:{0}}} {{do:s:c1:{0}|не жду}}",
                    ask.ts
                )),
                "{out:?}"
            );
            let state = ChatState::load(&mut host, "c1");
            assert_eq!(state.marked.len(), 1);
            assert!(state.marked[0].mine && state.marked[0].thread.is_none());
            let index = Index::load(&mut host);
            assert!(index.chats["c1"].open[0].marked);
            let again = act(&mut host, WAIT, &chat("c1", "dev"), &menu(&ask)).unwrap();
            assert!(notice_of(&again).starts_with("Уже жду"));
            let out = act(&mut host, STOP, &chat("c1", "dev"), &menu(&ask)).unwrap();
            assert_eq!(notice_of(&out), "Больше не жду ответа на «Посмотришь PR?».");
            assert!(!list_of(&out).contains("Посмотришь PR?"), "{out:?}");
            let state = ChatState::load(&mut host, "c1");
            // Its words make it a question: stopped, it is not found as one again.
            assert!(state.marked.is_empty());
            assert_eq!(state.dismissed, [ask.ts]);
            assert!(Index::load(&mut host).chats["c1"].open.is_empty());
            // Marked again, it is waited for again.
            act(&mut host, WAIT, &chat("c1", "dev"), &menu(&ask)).unwrap();
            assert!(ChatState::load(&mut host, "c1").dismissed.is_empty());
        });
        assert_eq!(host.asked, ["after c1", "after c1"]);
    }

    #[test]
    fn a_reply_in_a_thread_is_found_by_its_words() {
        let root = said("c1", 90, "Вера", "Релиз в пятницу");
        let reply = MessageView {
            thread: Some(root.ts),
            ..said("c1", 60, "Вера", "Пришлю логи завтра")
        };
        let mut host = Fake::new(vec![chat("c1", "ops")], vec![root, reply.clone()]);
        act(&mut host, WAIT, &chat("c1", "ops"), &menu(&reply)).unwrap();
        let mark = &ChatState::load(&mut host, "c1").marked[0];
        assert_eq!(
            (mark.thread, mark.mine, mark.author.as_str()),
            (reply.thread, false, "Вера")
        );
        assert_eq!(Index::load(&mut host).chats["c1"].open[0].from.as_deref(), Some("Вера"));
        assert_eq!(host.asked, ["after c1", "search Пришлю логи завтра"]);
    }

    #[test]
    fn a_chat_not_read_is_not_marked() {
        let ask = said("c2", 60, "Я", "Залил?");
        let mut host = Fake::new(vec![chat("c1", "dev")], vec![ask.clone()]);
        let out = in_lang(Lang::En, || {
            act(&mut host, WAIT, &chat("c2", "x"), &menu(&ask)).unwrap()
        });
        assert!(notice_of(&out).starts_with("The plugin does not see this chat yet"));
        assert!(host.storage.is_empty() && host.asked.is_empty());
    }

    #[test]
    fn a_question_found_by_words_is_dismissed() {
        let ask = mine(said("c1", 60, "Я", "Кто владелец таблицы?"));
        let mut host = Fake::new(vec![chat("c1", "dev")], vec![ask.clone()]);
        act(&mut host, STOP, &chat("c1", "dev"), &menu(&ask)).unwrap();
        assert_eq!(ChatState::load(&mut host, "c1").dismissed, [ask.ts]);
    }
}
