use super::*;
use crate::fake::{Fake, NOW, chat, said};
use crate::scan::Item;
use crate::store::{Entry, Open};
use crate::time::{DAY, HOUR};
use mostik_plugin_api::{Lang, guest::in_lang};

/// 2026-12-01 02:30 Moscow, a Tuesday.
const MSK: Clock = Clock {
    ts: NOW,
    utc_offset_min: 180,
};

fn item(chat: &str, ago: u64, text: &str, status: Status) -> Item {
    Item {
        chat: chat.into(),
        open: Open {
            ts: NOW - ago,
            thread: None,
            text: text.into(),
            status,
            marked: false,
            from: None,
            replies: 0,
            reactions: String::new(),
            thread_at: 0,
        },
        checked: None,
        seen: true,
    }
}

/// A view of `items` in two chats, both looked at.
fn shown(items: Vec<Item>) -> View {
    View {
        days: 7,
        clock: MSK,
        titles: [("c1", "dev"), ("c2", "Борис")]
            .map(|(id, t)| (id.to_owned(), t.to_owned()))
            .into(),
        items,
        chats: 2,
        covered: 2,
    }
}

/// The list of `v`, as it goes in place of the one in the plugin's chat.
fn listed(v: &View) -> String {
    match post(v) {
        Effect::Post { key: Some(k), text } if k == LIST => text,
        other => panic!("{other:?}"),
    }
}

/// The «не жду» buttons of a list.
fn stops(list: &str) -> usize {
    list.matches("|не жду}").count()
}

fn sample() -> View {
    let mut thread = item("c1", 5 * DAY, "Кто владелец таблицы payments_v2?", Status::Waiting);
    thread.open.thread = Some(1);
    let mut reacted = item("c1", DAY + HOUR, "Можно выкатывать 1.4 в пятницу?", Status::Reacted);
    reacted.open.reactions = "👍2".into();
    let mut unread = item("c1", 3 * DAY, "Где брать токен?", Status::Unread);
    unread.open.replies = 4;
    let mut promise = item("c2", 2 * HOUR, "Пришлю логи завтра", Status::Waiting);
    promise.open.from = Some("Борис".into());
    promise.open.marked = true;
    shown(vec![
        thread,
        item("c2", 2 * DAY, "Посмотришь PR про возвраты?", Status::Waiting),
        reacted,
        unread,
        promise,
        item("c1", DAY, "Какой порт?", Status::Maybe),
    ])
}

#[test]
fn the_list_has_every_chat_with_when_links_and_buttons_and_nothing_to_press_below() {
    let list = in_lang(Lang::Ru, || listed(&sample()));
    let at = |ago: u64| NOW - ago;
    assert_eq!(
        list,
        format!(
            "Без ответа за 7 дней: 5
• dev · в треде, чт 2:30: «Кто владелец таблицы payments_v2?» {{link:c1:{0}:1}} {{do:s:c1:{0}|не жду}}
• dev, сб 2:30: «Где брать токен?» · в треде 4 ответа {{link:c1:{1}}} {{do:s:c1:{1}|не жду}}
• Борис, вс 2:30: «Посмотришь PR про возвраты?» {{link:c2:{2}}} {{do:s:c2:{2}|не жду}}
• dev, вчера 1:30: «Можно выкатывать 1.4 в пятницу?» 👍2 {{link:c1:{3}}} {{do:s:c1:{3}|не жду}}
• Борис · жду от: Борис, сегодня 0:30: «Пришлю логи завтра» {{link:c2:{4}}} {{do:s:c2:{4}|не жду}}
Возможно, уже ответили: 1
• dev, вчера 2:30: «Какой порт?» {{link:c1:{5}}} {{do:s:c1:{5}|не жду}}",
            at(5 * DAY),
            at(3 * DAY),
            at(2 * DAY),
            at(DAY + HOUR),
            at(2 * HOUR),
            at(DAY)
        )
    );
    assert!(!list.contains("{do:list"), "{list}");
    // The same an hour later: a list that changes by itself would make its buttons go stale.
    let mut later = sample();
    later.clock.ts += HOUR;
    assert_eq!(in_lang(Lang::Ru, || listed(&later)), list);
    let english = in_lang(Lang::En, || listed(&sample()));
    assert!(
        english.starts_with("Without an answer in 7 days: 5\n• dev · in a thread, Thu 2:30:"),
        "{english}"
    );
}

#[test]
fn nothing_found_is_said_plainly_and_so_is_a_look_going_on() {
    let mut none = shown(Vec::new());
    assert_eq!(
        in_lang(Lang::Ru, || listed(&none)),
        "Вопросов без ответа за 7 дней нет."
    );
    none.chats = 123;
    none.covered = 60;
    assert_eq!(
        in_lang(Lang::Ru, || listed(&none)),
        "Пока вопросов без ответа не нашёл.\nПросматриваю чаты: 60 из 123, список дополнится сам."
    );
    let mut some = sample();
    some.chats = 3;
    let list = in_lang(Lang::Ru, || listed(&some));
    assert!(
        list.ends_with("\nПросматриваю чаты: 2 из 3, список дополнится сам."),
        "{list}"
    );
}

#[test]
fn texts_that_mostik_would_refuse_are_not_shown() {
    let odd = [
        "см. https://x.ru/a?b=1 тут",
        "**срочно** нужен `код`",
        "смешанное слово PАY",
    ];
    assert_eq!(in_lang(Lang::Ru, || shown_text(odd[2])), "(текст не показан)");
    let v = shown(odd.iter().map(|t| item("c1", DAY, t, Status::Waiting)).collect());
    let list = in_lang(Lang::Ru, || listed(&v));
    assert_eq!(mostik_plugin_host_free_check(&list), None);
    assert!(!list.contains("](") && !list.contains("  "));
}

/// What Mostik checks of a message of the plugin's chat (`mostik_plugin_host::checked_post`).
fn mostik_plugin_host_free_check(text: &str) -> Option<String> {
    text_problem(text, true)
}

#[test]
fn a_long_list_is_cut_to_a_message() {
    let long = "Очень длинный вопрос про то, как устроена схема данных платежей и кто её меняет?";
    let v = shown((0..100).map(|i| item("c1", i * HOUR, long, Status::Waiting)).collect());
    let list = in_lang(Lang::Ru, || listed(&v));
    assert!(list.chars().count() <= MAX_POST);
    let lines: Vec<&str> = list.lines().collect();
    assert!(lines[lines.len() - 1].starts_with("… и ещё строк: "), "{list}");
}

#[test]
fn a_list_mostik_would_refuse_is_made_plainer_and_links_and_buttons_stop_at_their_limits() {
    // Each question has two emoji joiners: together they pass Mostik's limit of a message.
    // The last ones write a link and a button of their own: they are not taken for one.
    let items = (1..=26)
        .map(|i| match i {
            25 => item("c1", i * HOUR, "{link:c1:17} это что?", Status::Waiting),
            26 => item("c1", i * HOUR, "{do:list|Жми} что?", Status::Waiting),
            _ => item("c1", i * HOUR, &format!("👨‍👩‍👧 Вопрос {i}?"), Status::Waiting),
        })
        .collect();
    let list = in_lang(Lang::Ru, || listed(&shown(items)));
    assert_eq!(text_problem(&list, true), None, "{list}");
    assert!(list.contains("(текст не показан)"), "{list}");
    assert!(
        list.contains("«(link:c1:17} это что?»") && list.contains("«(do:list|Жми} что?»"),
        "{list}"
    );
    assert_eq!(list.matches("{link:").count(), MAX_POST_LINKS, "{list}");
    // Nothing below the list: all the buttons a message may have are the questions'.
    assert_eq!(stops(&list), MAX_POST_ACTIONS, "{list}");
    assert_eq!(list.matches("{do:").count(), MAX_POST_ACTIONS, "{list}");
    let bare = list
        .lines()
        .filter(|l| l.starts_with("• ") && !l.contains("{link:"))
        .count();
    assert_eq!(bare, 26 - MAX_POST_LINKS, "{list}");
}

#[test]
fn the_view_is_what_the_looks_left_with_no_request() {
    let mut old = said("c2", 20 * 24 * 60, "Вера", "Привет");
    old.mine = false;
    let mut host = Fake::new(
        vec![
            chat("c1", "dev"),
            chat("c2", "архив"),
            chat("c3", "ops"),
            chat("c4", "релиз"),
        ],
        vec![
            old,
            said("c1", 60, "Вера", "Ок"),
            said("c3", 60, "Вера", "Ок"),
            said("c4", 60, "Вера", "Ок"),
        ],
    );
    host.tells_last = true;
    host.clock = MSK;
    let looked = |open: Vec<Open>| Entry {
        at: NOW,
        newest: NOW,
        read_at: NOW,
        since: NOW - 7 * DAY,
        open,
    };
    let mut index = Index::load(&mut host);
    let mut stale = item("c1", 9 * DAY, "Старый вопрос?", Status::Waiting).open;
    let mut mark = stale.clone();
    (mark.ts, mark.text, mark.marked) = (NOW - 20 * DAY, "Пришлю отчёт".into(), true);
    let fresh = item("c1", 2 * HOUR, "Кто владелец?", Status::Waiting).open;
    stale.marked = false;
    index.chats.insert("c1".into(), looked(vec![mark, stale, fresh]));
    index.chats.insert("c4".into(), looked(Vec::new()));
    // Chat 4 waits to be read deeper.
    index.deeper.push("c4".into());
    index.save(&mut host, None).unwrap();
    let v = in_lang(Lang::Ru, || super::view(&mut host)).unwrap();
    // Chat 1 is looked at, chat 2 is quiet; chat 3 is not looked at yet, chat 4 not through.
    assert_eq!((v.chats, v.covered, v.looking()), (4, 2, true));
    let texts: Vec<&str> = v.items.iter().map(|i| i.open.text.as_str()).collect();
    // What is older than the period goes, but a mark.
    assert_eq!(texts, ["Пришлю отчёт", "Кто владелец?"]);
    assert!(host.asked.is_empty(), "{:?}", host.asked);
    // In place, or moved below what was written.
    let live = in_lang(Lang::Ru, || live(&mut host)).unwrap();
    assert!(matches!(&live, Effect::Post { key: Some(k), text } if k == LIST && text.contains("Кто владелец?")));
    assert!(matches!(&moved(&v), [Effect::Unpost { key }, Effect::Post { .. }] if key == LIST));
}

#[test]
fn joined_leaves_out_what_mostik_would_refuse() {
    let heavy = "👨‍👩‍👧".repeat(10);
    let lines = ["• один", heavy.as_str(), heavy.as_str(), "• два"].map(str::to_owned);
    let (text, shown) = joined("Ждут:".into(), lines.into_iter());
    assert_eq!(text_problem(&text, true), None);
    assert_eq!(shown, 3);
    assert_eq!(text, format!("Ждут:\n• один\n{heavy}\n• два"));
}
