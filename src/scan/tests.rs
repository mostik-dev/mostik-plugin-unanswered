use super::*;
use crate::fake::{Fake, NOW, chat, said};
use crate::store::Marked;
use crate::time::HOUR;
use mostik_plugin_api::ReactionView;

const H: u64 = 60;
const D: u64 = 24 * H;

fn mine(chat: &str, minutes: u64, text: &str) -> MessageView {
    MessageView {
        mine: true,
        ..said(chat, minutes, "Я", text)
    }
}

/// A reply in the thread under `root`.
fn reply(root: &MessageView, minutes: u64, author: &str, text: &str) -> MessageView {
    MessageView {
        thread: Some(root.ts),
        mine: author == "Я",
        ..said(&root.chat, minutes, author, text)
    }
}

fn with_replies(m: MessageView, n: u32) -> MessageView {
    MessageView { replies: n, ..m }
}

fn direct(id: &str, title: &str) -> ChatView {
    ChatView {
        direct: true,
        ..chat(id, title)
    }
}

/// What a look of `days` asks for.
fn of(days: u64) -> Opts {
    Opts {
        days,
        changed_first: true,
        reads: mostik_plugin_api::limits::MAX_READS as usize,
    }
}

fn opts() -> Opts {
    of(DAYS)
}

fn run(host: &mut Fake, scope: &[ChatView]) -> Report {
    host.next_run();
    let report = check(host, scope, &scope[0].id, &opts());
    assert!(host.reads <= opts().reads, "{:?}", host.asked);
    report
}

/// The open items' texts and statuses.
fn open(report: &Report) -> Vec<(String, Status)> {
    report
        .items
        .iter()
        .map(|i| (i.open.text.clone(), i.open.status))
        .collect()
}

fn waiting(texts: &[&str]) -> Vec<(String, Status)> {
    texts.iter().map(|t| (t.to_string(), Status::Waiting)).collect()
}

#[test]
fn the_period_is_the_one_picked_in_the_settings() {
    let mut host = Fake::default();
    assert_eq!(chosen_days(&mut host), DAYS);
    for (picked, days) in [("d1", 1), ("d14", 14), ("d30", DAYS), ("x", DAYS)] {
        host.choices = [(PERIOD.to_owned(), picked.to_owned())].into();
        assert_eq!(chosen_days(&mut host), days, "{picked}");
    }
}

#[test]
fn in_a_direct_chat_anything_after_answers() {
    let chats = [direct("d1", "Борис")];
    let mut host = Fake::new(
        chats.to_vec(),
        vec![
            mine("d1", 3 * D, "Посмотришь PR про возвраты?"),
            said("d1", 2 * D, "Борис", "Да, вечером"),
            mine("d1", D, "Залил?"),
        ],
    );
    let report = run(&mut host, &chats);
    assert_eq!(open(&report), waiting(&["Залил?"]));
    assert_eq!(report.now, NOW - D * crate::time::MINUTE);
    assert_eq!((report.read, report.chats), (1, 1));
}

#[test]
fn in_a_group_someone_soon_after_is_a_maybe() {
    let chats = [chat("c1", "dev")];
    let mut host = Fake::new(
        chats.to_vec(),
        vec![
            mine("c1", 3 * D, "Кто владелец таблицы payments?"),
            said("c1", 3 * D - 10, "Вера", "Я, а что?"),
            mine("c1", 2 * D, "Где лежат логи релиза?"),
            said("c1", 2 * D - 2 * H, "Вера", "Обед?"),
            // Short ones are talk, not questions to wait on.
            mine("c1", D, "ок?"),
        ],
    );
    let report = run(&mut host, &chats);
    assert_eq!(
        open(&report),
        [
            ("Кто владелец таблицы payments?".into(), Status::Maybe),
            ("Где лежат логи релиза?".into(), Status::Waiting),
        ]
    );
}

#[test]
fn a_quote_answers_and_words_take_a_question_back() {
    let chats = [chat("c1", "dev")];
    let mut host = Fake::new(
        chats.to_vec(),
        vec![
            mine("c1", 3 * D, "Кто владелец таблицы payments?"),
            MessageView {
                quote: Some(mostik_plugin_api::QuoteView {
                    author: "Я".into(),
                    text: "владелец таблицы…".into(),
                }),
                ..said("c1", 2 * D, "Вера", "Команда биллинга")
            },
            mine("c1", D, "Какой порт у стенда?"),
            mine("c1", D - 2 * H, "Разобрался, спасибо"),
        ],
    );
    assert!(open(&run(&mut host, &chats)).is_empty());
}

#[test]
fn reactions_are_their_own_unless_they_answer() {
    let chats = [chat("c1", "release")];
    let asked = MessageView {
        reactions: vec![ReactionView {
            emoji: "👍".into(),
            count: 2,
        }],
        ..mine("c1", D, "Можно выкатывать 1.4 в пятницу?")
    };
    let mut host = Fake::new(chats.to_vec(), vec![asked]);
    let report = run(&mut host, &chats);
    assert_eq!(report.items[0].open.status, Status::Reacted);
    assert_eq!(report.items[0].open.reactions, "👍2");
    host.settings.insert(REACTIONS.into(), true);
    assert!(run(&mut host, &chats).items.is_empty());
}

#[test]
fn requests_count_where_they_are_addressed() {
    let chats = [chat("c1", "dev"), direct("d1", "Борис")];
    let mut host = Fake::new(
        chats.to_vec(),
        vec![
            mine("c1", 3 * D, "Посмотри PR, пожалуйста"),
            mine("c1", 2 * D, "@Вера посмотри PR, пожалуйста"),
            mine("d1", D, "Пришли логи"),
        ],
    );
    let report = run(&mut host, &chats);
    assert_eq!(
        open(&report),
        waiting(&["@Вера посмотри PR, пожалуйста", "Пришли логи"])
    );
    host.settings.insert(REQUESTS.into(), false);
    assert!(run(&mut host, &chats).items.is_empty());
}

#[test]
fn a_thread_answered_by_someone_else_is_read_once() {
    let chats = [chat("c1", "dev")];
    let root = with_replies(mine("c1", 3 * D, "Кто владелец таблицы payments?"), 2);
    let mut host = Fake::new(
        chats.to_vec(),
        vec![
            root.clone(),
            reply(&root, 3 * D - 30, "Я", "Нашёл схему, но не владельца"),
            reply(&root, 2 * D, "Вера", "Команда биллинга"),
        ],
    );
    assert!(run(&mut host, &chats).items.is_empty());
    assert_eq!(host.asked, ["history c1", "thread c1"]);
    assert_eq!(ChatState::load(&mut host, "c1").answered, [root.ts]);
    assert!(run(&mut host, &chats).items.is_empty());
    assert_eq!(host.asked, ["history c1"]);
}

#[test]
fn a_thread_of_the_users_own_replies_waits_and_its_questions_count() {
    let chats = [chat("c1", "dev")];
    let root = with_replies(mine("c1", 3 * D, "Релиз 1.4: что осталось?"), 2);
    let mut host = Fake::new(
        chats.to_vec(),
        vec![
            root.clone(),
            reply(&root, 3 * D - 30, "Я", "Добавил список задач"),
            reply(&root, 2 * D, "Я", "Кто берёт миграцию?"),
        ],
    );
    let report = run(&mut host, &chats);
    assert_eq!(
        open(&report),
        waiting(&["Релиз 1.4: что осталось?", "Кто берёт миграцию?"])
    );
    assert_eq!(report.items[1].open.thread, Some(root.ts));
}

#[test]
fn a_thread_not_read_is_unread() {
    // Four chats leave one read: for the older question's thread.
    let chats: Vec<ChatView> = (1..=4).map(|i| chat(&format!("c{i}"), &format!("chat {i}"))).collect();
    let mut messages: Vec<MessageView> = (2..=4).map(|i| said(&format!("c{i}"), D, "Вера", "Привет")).collect();
    let older = with_replies(mine("c1", 2 * D, "Какой порт у стенда?"), 1);
    messages.push(reply(&older, 2 * D - 5, "Я", "Нужен для тестов"));
    messages.push(older);
    messages.push(with_replies(mine("c1", D, "Кто владелец таблицы?"), 3));
    let mut host = Fake::new(chats.clone(), messages);
    let report = run(&mut host, &chats);
    assert_eq!(
        open(&report),
        [
            ("Какой порт у стенда?".into(), Status::Waiting),
            ("Кто владелец таблицы?".into(), Status::Unread)
        ]
    );
    assert_eq!(report.items[1].open.replies, 3);
    assert_eq!(host.asked.len(), 5);
    assert_eq!(host.asked[4], "thread c1");
}

#[test]
fn chats_are_read_in_turn_and_the_rest_told_by_their_last_check() {
    let chats: Vec<ChatView> = (1..=7).map(|i| chat(&format!("c{i}"), &format!("chat {i}"))).collect();
    let messages: Vec<MessageView> = (1..=7)
        .map(|i| mine(&format!("c{i}"), i * H, &format!("Вопрос номер {i}?")))
        .collect();
    let mut host = Fake::new(chats.clone(), messages);
    let first = run(&mut host, &chats);
    assert_eq!(host.asked, ["history c1", "history c2", "history c3", "history c4"]);
    assert_eq!(first.items.len(), 4);
    assert_eq!(first.stale.iter().map(|s| s.1).collect::<Vec<_>>(), [0, 0, 0]);
    let second = run(&mut host, &chats);
    // The one typed in first, then those never checked.
    assert_eq!(host.asked, ["history c1", "history c5", "history c6", "history c7"]);
    assert_eq!(second.items.len(), 7);
    assert_eq!(second.read, 4);
    let told: Vec<&Item> = second.items.iter().filter(|i| i.checked.is_some()).collect();
    assert_eq!(told.len(), 3);
}

#[test]
fn the_period_and_dismissals_leave_questions_out() {
    let chats = [chat("c1", "dev")];
    let old = mine("c1", 10 * D, "Старый вопрос без ответа?");
    let dismissed = mine("c1", 2 * D, "Уже не важный вопрос?");
    let mut host = Fake::new(
        chats.to_vec(),
        vec![old, dismissed.clone(), mine("c1", D, "Свежий вопрос?")],
    );
    ChatState {
        dismissed: vec![dismissed.ts],
        ..ChatState::default()
    }
    .save(&mut host, "c1", NOW)
    .unwrap();
    assert_eq!(open(&run(&mut host, &chats)), waiting(&["Свежий вопрос?"]));
    host.next_run();
    let wide = check(&mut host, &chats, "c1", &of(14));
    assert_eq!(open(&wide), waiting(&["Старый вопрос без ответа?", "Свежий вопрос?"]));
}

#[test]
fn a_chat_alone_is_read_back_to_the_period() {
    let chats = [chat("c1", "dev")];
    let mut messages = vec![mine("c1", 5 * D, "Самый старый вопрос?")];
    messages.extend((0..120).map(|i| said("c1", 4 * D - i * 30, "Вера", "Болтовня")));
    let mut host = Fake::new(chats.to_vec(), messages);
    let report = run(&mut host, &chats);
    assert_eq!(open(&report), waiting(&["Самый старый вопрос?"]));
    assert_eq!(host.asked, ["history c1", "history c1", "history c1"]);
    assert!(report.partly.is_empty());
}

#[test]
fn a_mark_in_a_thread_waits_for_its_author() {
    let chats = [chat("c1", "ops")];
    let root = with_replies(said("c1", 3 * D, "Вера", "Релиз в пятницу"), 2);
    let promise = reply(&root, 3 * D - 10, "Вера", "Пришлю логи завтра");
    let mut host = Fake::new(
        chats.to_vec(),
        vec![root.clone(), promise.clone(), reply(&root, 2 * D, "Борис", "Жду тоже")],
    );
    let mark = Marked {
        ts: promise.ts,
        thread: Some(root.ts),
        author: "Вера".into(),
        mine: false,
        text: promise.text.clone(),
    };
    ChatState {
        marked: vec![mark],
        ..ChatState::default()
    }
    .save(&mut host, "c1", NOW)
    .unwrap();
    let report = run(&mut host, &chats);
    assert_eq!(open(&report), waiting(&["Пришлю логи завтра"]));
    assert_eq!(report.items[0].open.from.as_deref(), Some("Вера"));
    // Her answer ends the waiting, and the mark goes.
    host.messages.push(reply(&root, D, "Вера", "Логи в папке релиза"));
    let report = run(&mut host, &chats);
    assert!(report.items.is_empty());
    assert_eq!(report.answered, [("c1".into(), "Пришлю логи завтра".into())]);
    assert!(ChatState::load(&mut host, "c1").marked.is_empty());
}

#[test]
fn an_old_mark_in_a_direct_chat_is_answered_by_anything_after() {
    let chats = [direct("d1", "Борис")];
    let asked = mine("d1", 20 * D, "Посмотришь договор?");
    let mut messages = vec![asked.clone()];
    messages.extend((0..60).map(|i| mine("d1", 10 * D - i, "заметка себе")));
    let mut host = Fake::new(chats.to_vec(), messages);
    ChatState {
        marked: vec![Marked {
            ts: asked.ts,
            thread: None,
            author: "Я".into(),
            mine: true,
            text: asked.text.clone(),
        }],
        ..ChatState::default()
    }
    .save(&mut host, "d1", NOW)
    .unwrap();
    // A mark is older than the period and than what is read, and still waits.
    let report = run(&mut host, &chats);
    assert_eq!(open(&report), waiting(&["Посмотришь договор?"]));
    host.messages.push(said("d1", H, "Борис", "Посмотрел, всё ок"));
    let report = run(&mut host, &chats);
    assert!(report.items.is_empty(), "{report:?}");
    assert_eq!(report.answered.len(), 1);
}

#[test]
fn a_mark_of_a_deleted_message_goes() {
    let chats = [chat("c1", "dev")];
    let mut host = Fake::new(chats.to_vec(), vec![said("c1", H, "Вера", "Привет")]);
    ChatState {
        marked: vec![Marked {
            ts: NOW - 2 * HOUR,
            thread: None,
            author: "Я".into(),
            mine: true,
            text: "Удалённое?".into(),
        }],
        ..ChatState::default()
    }
    .save(&mut host, "c1", NOW)
    .unwrap();
    assert!(run(&mut host, &chats).items.is_empty());
    assert!(ChatState::load(&mut host, "c1").marked.is_empty());
}

#[test]
fn a_chat_mostik_refuses_goes_to_the_end_of_the_turn() {
    let chats: Vec<ChatView> = (1..=6).map(|i| chat(&format!("c{i}"), &format!("chat {i}"))).collect();
    let mut host = Fake::new(chats.clone(), vec![mine("c3", H, "Вопрос?")]);
    // c2 is listed but not readable.
    host.chats[1].read = false;
    let first = run(&mut host, &chats);
    assert_eq!(first.failed, ["chat 2"]);
    run(&mut host, &chats);
    assert_eq!(host.asked, ["history c1", "history c5", "history c6", "history c2"]);
}

#[test]
fn a_limit_of_mostik_stops_reading() {
    let chats: Vec<ChatView> = (1..=3).map(|i| chat(&format!("c{i}"), &format!("chat {i}"))).collect();
    let mut host = Fake::new(chats.clone(), vec![mine("c3", H, "Вопрос?")]);
    host.reads = opts().reads - 1;
    host.asked.clear();
    let report = check(&mut host, &chats, "c1", &opts());
    assert_eq!(report.read, 1);
    assert!(report.stopped.as_deref().is_some_and(|s| s.contains("too many reads")));
    assert_eq!(report.stale.len(), 2);
}

#[test]
fn a_mark_taken_back_goes_without_being_told_answered() {
    let chats = [chat("c1", "dev")];
    let ask = mine("c1", 3 * D, "Какой порт у стенда?");
    let mut host = Fake::new(
        chats.to_vec(),
        vec![ask.clone(), mine("c1", 3 * D - 2 * H, "Разобрался, спасибо")],
    );
    let mark = Marked {
        ts: ask.ts,
        thread: None,
        author: "Я".into(),
        mine: true,
        text: ask.text.clone(),
    };
    ChatState {
        marked: vec![mark],
        ..ChatState::default()
    }
    .save(&mut host, "c1", NOW)
    .unwrap();
    let report = run(&mut host, &chats);
    assert!(report.items.is_empty());
    assert!(report.answered.is_empty());
    assert!(ChatState::load(&mut host, "c1").marked.is_empty());
}

#[test]
fn threads_are_read_in_turn_however_few_reads_a_check_has() {
    // Six questions, each with a reply of the user's own, then a page of newer notes: a check reads two chats
    // and three threads.
    let chats = [chat("c1", "dev"), chat("c2", "ops")];
    let mut messages = vec![said("c2", 30, "Вера", "Привет")];
    for i in 1..=6 {
        let ask = with_replies(mine("c1", (10 - i) * H, &format!("Вопрос номер {i}?")), 1);
        messages.push(reply(&ask, (10 - i) * H - 5, "Я", "Уточню позже"));
        messages.push(ask);
    }
    let mut host = Fake::new(chats.to_vec(), messages);
    let seen = |report: &Report| -> Vec<String> {
        let mut out: Vec<String> = report
            .items
            .iter()
            .filter(|i| i.seen)
            .map(|i| i.open.text.clone())
            .collect();
        out.sort();
        out
    };
    let look = |host: &mut Fake, minutes: u64| {
        host.clock.ts = NOW + minutes * 60 * 1_000_000;
        host.next_run();
        check(host, &chats, "", &opts())
    };
    assert_eq!(seen(&look(&mut host, 0)).len(), 6);
    for m in 1..=60 {
        host.messages.push(mine("c1", 60 - m, "Заметка"));
    }
    let second = look(&mut host, 20);
    assert_eq!(seen(&second).len(), 3, "{:?}", host.asked);
    // Those not read the time before go first.
    let third = look(&mut host, 40);
    let mut all = seen(&second);
    all.extend(seen(&third));
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 6, "{:?} {:?}", seen(&second), seen(&third));
}

#[test]
fn threads_of_questions_in_the_page_are_read_in_turn_too() {
    // Six questions in the page read, each with a reply of the user's own: a check reads three threads.
    let chats = [chat("c1", "dev"), chat("c2", "ops")];
    let mut messages = vec![said("c2", 30, "Вера", "Привет")];
    for i in 1..=6 {
        let ask = with_replies(mine("c1", (10 - i) * H, &format!("Вопрос номер {i}?")), 1);
        messages.push(reply(&ask, (10 - i) * H - 5, "Я", "Уточню позже"));
        messages.push(ask);
    }
    let mut host = Fake::new(chats.to_vec(), messages);
    let unread = |report: &Report| -> BTreeSet<String> {
        report
            .items
            .iter()
            .filter(|i| i.open.status == Status::Unread)
            .map(|i| i.open.text.clone())
            .collect()
    };
    let look = |host: &mut Fake, minutes: u64| {
        host.clock.ts = NOW + minutes * 60 * 1_000_000;
        host.next_run();
        check(host, &chats, "", &opts())
    };
    let first = unread(&look(&mut host, 0));
    assert_eq!(first.len(), 3, "{:?}", host.asked);
    // The next check reads the three it did not.
    let second = unread(&look(&mut host, 20));
    assert_eq!(second.len(), 3);
    assert!(first.is_disjoint(&second), "{first:?} {second:?}");
}

#[test]
fn chats_with_something_new_are_read_first() {
    let chats: Vec<ChatView> = (1..=7).map(|i| chat(&format!("c{i}"), &format!("chat {i}"))).collect();
    let messages: Vec<MessageView> = (1..=7)
        .map(|i| mine(&format!("c{i}"), i * H, &format!("Вопрос номер {i}?")))
        .collect();
    let mut host = Fake::new(chats.clone(), messages);
    host.tells_last = true;
    let look = |host: &mut Fake| {
        host.next_run();
        let scope = host.chats().unwrap();
        check(host, &scope, "", &opts());
    };
    look(&mut host);
    look(&mut host);
    assert_eq!(host.asked, ["history c5", "history c6", "history c7", "history c1"]);
    // Something new in chat 3: it is read before those not read for longest.
    host.messages.push(said("c3", 0, "Вера", "Привет"));
    look(&mut host);
    assert_eq!(host.asked[0], "history c3", "{:?}", host.asked);
}

#[test]
fn a_shorter_period_keeps_what_a_longer_one_found_before_it() {
    let chats = [chat("c1", "dev")];
    let mut host = Fake::new(
        chats.to_vec(),
        vec![
            mine("c1", 5 * D, "Кто владелец таблицы?"),
            mine("c1", 2 * H, "Залил логи?"),
        ],
    );
    host.clock = mostik_plugin_api::Clock {
        ts: NOW,
        utc_offset_min: 180,
    };
    let at = |days| of(days);
    host.next_run();
    check(&mut host, &chats, "c1", &at(14));
    // A day: only what is of a day in the list, the older question kept.
    host.next_run();
    let day = check(&mut host, &chats, "c1", &at(1));
    assert_eq!(open(&day), waiting(&["Залил логи?"]));
    let entry = &Index::load(&mut host).chats["c1"];
    assert_eq!(entry.open.len(), 2, "{entry:?}");
    // Read back as far as fourteen days, by the two reads that met.
    assert!(entry.covers(NOW - 14 * DAY));
    // A list of a week of the chat unread now still has it.
    let stale = check(
        &mut Fake {
            budget: Some(0),
            ..host_like(&host)
        },
        &chats,
        "c1",
        &at(7),
    );
    assert!(
        open(&stale).iter().any(|(t, _)| t == "Кто владелец таблицы?"),
        "{:?}",
        open(&stale)
    );
}

#[test]
fn a_chat_not_read_as_far_back_as_the_period_is_read_first() {
    let chats = [chat("c1", "dev"), chat("c2", "ops")];
    let mut host = Fake::new(
        chats.to_vec(),
        vec![mine("c1", 5 * D, "Кто владелец?"), mine("c2", H, "Где логи?")],
    );
    host.tells_last = true;
    host.clock = mostik_plugin_api::Clock {
        ts: NOW,
        utc_offset_min: 180,
    };
    host.next_run();
    check(&mut host, &chats, "", &of(1));
    // Nothing new in either: of a period of 14 days, both were read back only a day.
    let index = Index::load(&mut host);
    let told = host.chats().unwrap();
    assert!(!changed(&told[0], index.chats.get("c1")));
    assert!(
        !index.chats["c1"].covers(NOW - 14 * DAY),
        "{:?} {}",
        index.chats["c1"],
        NOW
    );
    host.next_run();
    let wide = check(&mut host, &chats, "", &of(14));
    assert!(
        open(&wide).iter().any(|(t, _)| t == "Кто владелец?"),
        "{:?}",
        open(&wide)
    );
}

/// A host with the storage, chats and clock of `host`, nothing read yet.
fn host_like(host: &Fake) -> Fake {
    Fake {
        chats: host.chats.clone(),
        messages: host.messages.clone(),
        storage: host.storage.clone(),
        clock: host.clock,
        ..Fake::default()
    }
}

#[test]
fn a_question_answered_past_the_page_read_does_not_come_back() {
    let chats = [direct("d1", "Борис"), chat("c2", "ops")];
    let mut host = Fake::new(chats.to_vec(), vec![mine("d1", 3 * D, "Пришлёшь акт?")]);
    host.clock = mostik_plugin_api::Clock {
        ts: NOW,
        utc_offset_min: 180,
    };
    run(&mut host, &chats);
    assert_eq!(Index::load(&mut host).chats["d1"].open.len(), 1);
    // Boris answers, and then writes so much that a page of all chats does not reach the question.
    for i in 0..60 {
        host.messages.push(said("d1", 2 * D - i, "Борис", "Держи"));
    }
    run(&mut host, &chats);
    assert!(
        Index::load(&mut host).chats["d1"].open.is_empty(),
        "{:?}",
        Index::load(&mut host).chats["d1"]
    );
}

#[test]
fn what_is_kept_of_before_is_older_unmarked_and_unanswered() {
    let at = |ts: u64, marked: bool| Open {
        ts,
        thread: None,
        text: format!("Вопрос {ts}?"),
        status: Status::Waiting,
        marked,
        from: None,
        replies: 0,
        reactions: String::new(),
        thread_at: 0,
    };
    let now = 100 * DAY;
    let before = Entry {
        at: now - DAY,
        since: now - 14 * DAY,
        open: vec![
            at(now - 20 * DAY, false),
            at(now - 5 * DAY, false),
            at(now - 4 * DAY, true),
            at(now - 3 * DAY, false),
        ],
        ..Entry::default()
    };
    let read = Entry {
        at: now,
        since: now - DAY,
        open: vec![at(now - HOUR, false)],
        ..Entry::default()
    };
    let kept = with_older(Some(&before), read, &BTreeSet::from([now - 3 * DAY]));
    let ts: Vec<u64> = kept.open.iter().map(|o| o.ts).collect();
    // Not one older than the longest period, a mark (the check carries every mark), one answered now.
    assert_eq!(ts, [now - 5 * DAY, now - HOUR]);
    // The reads met: as long a period as the one before.
    assert_eq!(kept.since, now - 14 * DAY);
    // They did not: this one's.
    let gap = Entry {
        at: now - 3 * DAY,
        ..before.clone()
    };
    let read = Entry {
        at: now,
        since: now - DAY,
        ..Entry::default()
    };
    assert_eq!(with_older(Some(&gap), read, &BTreeSet::new()).since, now - DAY);
}

#[test]
fn the_period_read_is_by_the_users_clock_when_a_message_runs_ahead_of_it() {
    let chats = [chat("c1", "dev")];
    // A message from the future: the clock of its sender ran ahead.
    let mut ahead = said("c1", 0, "Вера", "Привет");
    ahead.ts = NOW + 6 * HOUR;
    let mut host = Fake::new(chats.to_vec(), vec![ahead]);
    host.clock = mostik_plugin_api::Clock {
        ts: NOW,
        utc_offset_min: 180,
    };
    host.next_run();
    check(&mut host, &chats, "c1", &of(1));
    assert!(Index::load(&mut host).chats["c1"].covers(NOW - DAY));
}

#[test]
fn a_chat_nobody_wrote_in_for_the_period_is_checked_with_no_request() {
    let chats = [
        chat("c1", "dev"),
        chat("c2", "архив"),
        chat("c3", "ops"),
        chat("c4", "пустой"),
    ];
    let mut host = Fake::new(
        chats.to_vec(),
        vec![
            mine("c1", H, "Кто владелец таблицы?"),
            mine("c2", 20 * D, "Старый вопрос?"),
            mine("c3", 10 * D, "Где логи?"),
        ],
    );
    host.tells_last = true;
    host.clock = mostik_plugin_api::Clock {
        ts: NOW,
        utc_offset_min: 180,
    };
    let look = |host: &mut Fake| {
        host.next_run();
        let scope = host.chats().unwrap();
        check(host, &scope, "", &opts())
    };
    let first = look(&mut host);
    // Of a week: chats 2 and 3 are quiet, chat 4 Mostik tells nothing of, so it is read.
    assert_eq!(host.asked, ["history c1", "history c4"], "{:?}", host.asked);
    assert_eq!((first.read, first.quiet, first.chats), (4, 2, 4));
    assert!(first.stale.is_empty() && open(&first) == waiting(&["Кто владелец таблицы?"]));
    // What a quiet chat showed before is not let go unread.
    let mut index = Index::load(&mut host);
    let kept = index.chats["c1"].open[0].clone();
    index.chats.get_mut("c3").unwrap().open.push(Open {
        ts: NOW - 10 * D * MINUTE,
        ..kept
    });
    index.save(&mut host, None).unwrap();
    // Something new in chat 2: it is read again.
    host.messages.push(said("c2", 5, "Вера", "Привет"));
    let second = look(&mut host);
    assert!(
        host.asked.contains(&"history c2".to_owned()) && host.asked.contains(&"history c3".to_owned()),
        "{:?}",
        host.asked
    );
    assert_eq!(second.quiet, 0);
}
