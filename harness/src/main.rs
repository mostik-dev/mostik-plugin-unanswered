//! Runs the module in Mostik's sandbox against a made-up app side: its welcome with the list, the looks of
//! wake-ups by night and by day call after call (the storage is kept between them, as Mostik keeps it), the menu
//! items, the buttons of the plugin's own chat, and the heaviest pages Mostik gives. Each
//! run gets the reads of its place and 64 host calls, as in Mostik; each reply's effects go through the
//! sandbox's checks (and a draft through the app's), and a welcome may only write in its chat.
//!
//! Usage: `cargo run -- <module.wasm>`.

mod app_checks;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mostik_plugin_api::{
    ChatView, Clock, Effect, HostCall, HostReply, Lang, MemberView, MessageView, PluginCall, PluginReply, PostAuthor,
    PostView, QuoteView, ReactionView, START, limits,
};
use mostik_plugin_host::{Host, Plugin, Runtime, checked_effects};

/// 2026-12-01 02:30 Moscow.
const NOW: u64 = 1_796_081_400_000_000;
const MSK: i32 = 180;
const MINUTE: u64 = 60_000_000;
const DAY: u64 = 24 * 60;
const HOST_CALLS: u32 = 64;

/// What the app side keeps between runs.
#[derive(Default)]
struct World {
    chats: Vec<ChatView>,
    messages: Vec<MessageView>,
    storage: BTreeMap<String, String>,
    settings: BTreeMap<String, bool>,
    /// The values of its choices the user picked.
    choices: BTreeMap<String, String>,
    /// The plugin's own chat, and its wake-ups by tag.
    posts: Vec<PostView>,
    wakes: BTreeMap<String, u64>,
}

/// One run's side of the app: the world, and what this run asked.
struct App {
    world: Arc<Mutex<World>>,
    reads: u32,
    /// What Mostik lets the run read: more in its own chat and on a wake-up.
    budget: u32,
    calls: u32,
    asked: Arc<Mutex<Vec<String>>>,
    /// The storage the run changed: kept only once its answer passed, as Mostik keeps it.
    staged: Arc<Mutex<BTreeMap<String, Option<String>>>>,
}

fn page(mut list: Vec<MessageView>, limit: u16) -> HostReply {
    list.sort_by_key(|m| std::cmp::Reverse(m.ts));
    let more = list.len() > usize::from(limit);
    list.truncate(usize::from(limit));
    HostReply::Messages {
        more: list.last().filter(|_| more).map(|m| m.ts),
        messages: list,
    }
}

impl Host for App {
    fn call(&mut self, call: HostCall) -> HostReply {
        self.calls += 1;
        assert!(self.calls <= HOST_CALLS, "more than {HOST_CALLS} host calls in a run");
        let denied = |reason: &str| HostReply::Denied { reason: reason.into() };
        let w = self.world.lock().unwrap();
        let reading = matches!(
            call,
            HostCall::ReadHistory { .. } | HostCall::ReadThread { .. } | HostCall::Search { .. }
        );
        if reading {
            self.reads += 1;
            self.asked
                .lock()
                .unwrap()
                .push(format!("{call:?}").chars().take(60).collect());
            if self.reads > self.budget {
                return denied("too many reads in one run");
            }
        }
        let of = |w: &World, chat: &str, thread: Option<u64>| -> Vec<MessageView> {
            w.messages
                .iter()
                .filter(|m| m.chat == chat && m.thread == thread)
                .cloned()
                .collect()
        };
        match call {
            // With each chat's newest message, as Mostik tells it.
            HostCall::Chats => HostReply::Chats {
                chats: w
                    .chats
                    .iter()
                    .map(|c| ChatView {
                        last: w
                            .messages
                            .iter()
                            .filter(|m| m.chat == c.id && m.thread.is_none())
                            .map(|m| m.ts)
                            .max()
                            .filter(|_| c.read),
                        ..c.clone()
                    })
                    .collect(),
            },
            HostCall::Members { chat } => HostReply::Members {
                members: match chat.as_str() {
                    "notes" => vec![member("Я", true)],
                    _ => vec![member("Я", true), member("Вера", false)],
                },
                more: false,
            },
            HostCall::ReadHistory {
                chat,
                before,
                after,
                limit,
            } => {
                let mut list = of(&w, &chat, None);
                list.retain(|m| before.is_none_or(|b| m.ts < b) && after.is_none_or(|a| m.ts > a));
                if after.is_some() {
                    list.sort_by_key(|m| m.ts);
                    list.truncate(usize::from(limit));
                }
                page(list, limit)
            }
            HostCall::ReadThread {
                chat,
                thread,
                before,
                limit,
            } => {
                let mut list = of(&w, &chat, Some(thread));
                list.retain(|m| before.is_none_or(|b| m.ts < b));
                page(list, limit)
            }
            HostCall::Search { chats, query, limit } => {
                let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_owned).collect();
                let mut messages: Vec<MessageView> = w
                    .messages
                    .iter()
                    .filter(|m| chats.contains(&m.chat) && words.iter().all(|q| m.text.to_lowercase().contains(q)))
                    .cloned()
                    .collect();
                messages.truncate(usize::from(limit));
                HostReply::Found {
                    messages,
                    failed: Vec::new(),
                    partial: false,
                }
            }
            HostCall::StorageGet { key } => {
                let staged = self.staged.lock().unwrap();
                HostReply::Value {
                    value: match staged.get(&key) {
                        Some(changed) => changed.clone(),
                        None => w.storage.get(&key).cloned(),
                    },
                }
            }
            HostCall::StorageSet { key, value } => {
                self.staged.lock().unwrap().insert(key, value);
                HostReply::Done
            }
            HostCall::StorageKeys => {
                let staged = self.staged.lock().unwrap();
                let mut keys: Vec<String> = w.storage.keys().filter(|k| !staged.contains_key(*k)).cloned().collect();
                keys.extend(staged.iter().filter(|(_, v)| v.is_some()).map(|(k, _)| k.clone()));
                keys.sort();
                HostReply::Keys { keys }
            }
            HostCall::Settings => HostReply::Settings {
                values: w.settings.clone(),
                choices: w.choices.clone(),
            },
            HostCall::Log { .. } => HostReply::Done,
            HostCall::OwnChat { before, limit } => {
                let mut posts: Vec<PostView> = w
                    .posts
                    .iter()
                    .rev()
                    .filter(|p| before.is_none_or(|b| p.n < b))
                    .cloned()
                    .collect();
                posts.truncate(usize::from(limit));
                HostReply::Posts { posts, more: None }
            }
            other => denied(&format!("not in this harness: {other:?}")),
        }
    }
}

fn member(name: &str, me: bool) -> MemberView {
    MemberView {
        name: name.into(),
        admin: false,
        me,
    }
}

fn chat(id: &str, title: &str, direct: bool) -> ChatView {
    ChatView {
        id: id.into(),
        title: title.into(),
        read: true,
        direct,
        ..ChatView::default()
    }
}

fn said(chat: &str, minutes: u64, author: &str, text: &str) -> MessageView {
    MessageView {
        chat: chat.into(),
        ts: NOW - minutes * MINUTE,
        author: author.into(),
        text: text.into(),
        mine: author == "Я",
        ..MessageView::default()
    }
}

fn reply(root: &MessageView, minutes: u64, author: &str, text: &str) -> MessageView {
    MessageView {
        thread: Some(root.ts),
        ..said(&root.chat, minutes, author, text)
    }
}

/// A team's week: questions answered and not, in threads and not, marks to make.
fn world() -> World {
    let mut chats = vec![
        chat("notes", "Заметки (чат с собой)", true),
        chat("dev", "dev", false),
        chat("ops", "ops", false),
        chat("boris", "Борис", true),
    ];
    chats.extend((1..=6).map(|i| chat(&format!("c{i}"), &format!("чат {i}"), false)));
    let owner = MessageView {
        replies: 1,
        ..said(
            "dev",
            5 * DAY,
            "Я",
            "Кто владелец таблицы payments_v2? Нужно поменять схему",
        )
    };
    let release = MessageView {
        replies: 2,
        ..said("ops", 3 * DAY, "Вера", "Релиз 1.4 в пятницу")
    };
    let mut messages = vec![
        owner.clone(),
        reply(&owner, 5 * DAY - 30, "Я", "Нашёл схему, но не владельца"),
        said(
            "dev",
            4 * DAY,
            "Вера",
            "**Срочно**: см. https://wiki.example.com/x и пример.com",
        ),
        said("dev", 2 * DAY, "Я", "Можно выкатывать 1.4 в пятницу?"),
        MessageView {
            quote: Some(QuoteView {
                author: "Я".into(),
                text: "Какой порт у стенда…".into(),
            }),
            ..said("dev", DAY, "Борис", "8443")
        },
        said("dev", DAY + 30, "Я", "Какой порт у стенда? Не могу подключиться"),
        said("dev", 60, "Вера", "Доброе утро"),
        release.clone(),
        reply(&release, 3 * DAY - 10, "Вера", "Пришлю логи завтра"),
        reply(&release, 2 * DAY, "Я", "@Вера, где логи? Жду"),
        said("boris", 2 * DAY, "Я", "Посмотришь PR про возвраты?"),
        said("boris", DAY, "Я", "Залил?"),
        said("notes", 30, "Я", "Купить молоко?"),
    ];
    messages[3].reactions = vec![ReactionView {
        emoji: "👍".into(),
        count: 2,
    }];
    for i in 1..=6 {
        messages.push(said(
            &format!("c{i}"),
            i * 300,
            "Я",
            &format!("Вопрос в чат {i}: кто берёт задачу?"),
        ));
        messages.push(said(&format!("c{i}"), i * 200, "Вера", "Привет"));
    }
    World {
        chats,
        messages,
        ..World::default()
    }
}

/// The heaviest chats: pages of 50 messages of 2000 characters, the user's questions among them.
fn heavy() -> World {
    let chats: Vec<ChatView> = (0..10)
        .map(|i| chat(&format!("h{i}"), &format!("тяжёлый {i}"), false))
        .collect();
    let mut messages = Vec::new();
    for c in &chats {
        for i in 0..200u64 {
            let author = if i % 7 == 0 { "Я" } else { "Вера" };
            let text = format!("{}? ", "Длинное сообщение про возвраты платежей ".repeat(50));
            let mut m = said(&c.id, i * 13, author, &text);
            m.replies = (i % 5 == 0) as u32 * 3;
            messages.push(m);
        }
    }
    World {
        chats,
        messages,
        ..World::default()
    }
}

struct Bench {
    plugin: Plugin,
    world: Arc<Mutex<World>>,
    failed: usize,
    /// The time of the calls.
    now: u64,
}

impl Bench {
    /// That the newest message of the plugin's chat of a key starting with `key` has `text` (or has it not).
    fn expect(&mut self, key: &str, text: &str) {
        self.expect_as(key, text, true);
    }

    fn refute(&mut self, key: &str, text: &str) {
        self.expect_as(key, text, false);
    }

    fn expect_as(&mut self, key: &str, text: &str, has: bool) {
        let w = self.world.lock().unwrap();
        let post = w
            .posts
            .iter()
            .rev()
            .find(|p| p.key.as_deref().is_some_and(|k| k.starts_with(key)));
        if post.is_some_and(|p| p.text.contains(text)) != has {
            self.failed += 1;
            let what = if has { "EXPECTED" } else { "NOT EXPECTED" };
            println!("  {what} «{text}» IN THE MESSAGE {key}: {:?}", post.map(|p| &p.text));
        }
    }

    /// That the list is the last message of the plugin's chat.
    fn list_last(&mut self) {
        let w = self.world.lock().unwrap();
        if w.posts.last().and_then(|p| p.key.as_deref()) != Some("list") {
            self.failed += 1;
            println!("  THE LIST IS NOT THE LAST MESSAGE: {:?}", w.posts.last().map(|p| &p.key));
        }
    }

    fn run(&mut self, label: &str, mut call: PluginCall) {
        let clock = Clock {
            ts: self.now,
            utc_offset_min: MSK,
        };
        match &mut call {
            PluginCall::MessageAction { now, .. }
            | PluginCall::Message { now, .. }
            | PluginCall::Wake { now, .. }
            | PluginCall::Press { now, .. }
            | PluginCall::Hello { now, .. } => *now = clock,
            _ => {}
        }
        let asked = Arc::new(Mutex::new(Vec::new()));
        let hello = matches!(call, PluginCall::Hello { .. });
        // A button the user pressed is to do what it says: an error of it is a failure.
        let pressed = matches!(call, PluginCall::Press { .. });
        let budget = match call {
            PluginCall::Message { .. } | PluginCall::Wake { .. } | PluginCall::Press { .. } => limits::MAX_OWN_READS,
            PluginCall::Hello { .. } => 0,
            _ => limits::MAX_READS,
        };
        let staged = Arc::new(Mutex::new(BTreeMap::new()));
        let app = App {
            world: self.world.clone(),
            reads: 0,
            budget,
            calls: 0,
            asked: asked.clone(),
            staged: staged.clone(),
        };
        let start = Instant::now();
        let reply = self.plugin.call(&call, Box::new(app));
        let ms = start.elapsed().as_millis();
        let asked = asked.lock().unwrap().len();
        println!("── {label}: {ms} ms, {asked} reads");
        match reply {
            Ok(PluginReply::Effects { effects })
                if hello && effects.iter().any(|e| !matches!(e, Effect::Post { .. } | Effect::Unpost { .. })) =>
            {
                self.failed += 1;
                println!("  A WELCOME DOES MORE THAN WRITE IN ITS CHAT: {effects:?}");
            }
            Ok(PluginReply::Effects { effects }) => match checked_effects(&self.plugin.manifest, effects) {
                Ok(effects) => {
                    let mut w = self.world.lock().unwrap();
                    for (key, value) in std::mem::take(&mut *staged.lock().unwrap()) {
                        match value {
                            Some(v) => w.storage.insert(key, v),
                            None => w.storage.remove(&key),
                        };
                    }
                    for e in effects {
                        match e {
                            Effect::Notice { text } => println!("  notice: {text}"),
                            Effect::Post { key, text } => {
                                println!(
                                    "  in its chat{}:\n    {}",
                                    key.as_deref().map(|k| format!(" ({k})")).unwrap_or_default(),
                                    text.replace('\n', "\n    ")
                                );
                                let n = w.posts.last().map_or(1, |p| p.n + 1);
                                match w.posts.iter_mut().find(|p| key.is_some() && p.key == key) {
                                    Some(p) => p.text = text,
                                    None => w.posts.push(PostView {
                                        n,
                                        ts: NOW,
                                        edited: None,
                                        author: PostAuthor::Plugin,
                                        key,
                                        text,
                                    }),
                                }
                            }
                            Effect::Unpost { key } => w.posts.retain(|p| p.key.as_deref() != Some(key.as_str())),
                            Effect::Wake { tag, at } => {
                                println!("  wake {tag:?} in {} min", at.saturating_sub(self.now) / MINUTE);
                                w.wakes.insert(tag, at);
                            }
                            Effect::Unwake { tag } => {
                                println!("  no wake {tag:?}");
                                w.wakes.remove(&tag);
                            }
                            Effect::Draft { text } => {
                                if let Some(problem) = app_checks::own_words_problem(&text) {
                                    self.failed += 1;
                                    println!("  DRAFT REFUSED BY THE APP: {problem}");
                                }
                                println!("  draft:\n    {}", text.replace('\n', "\n    "));
                            }
                            other => println!("  {other:?}"),
                        }
                    }
                }
                Err(e) => {
                    self.failed += 1;
                    println!("  EFFECTS REFUSED: {e}");
                }
            },
            Ok(PluginReply::Error { message }) => {
                let fits = !message.contains('\n') && message.chars().count() <= 300;
                if !fits || pressed {
                    self.failed += 1;
                }
                println!("  error{}: {message}", if fits { "" } else { " THE APP CANNOT SHOW" });
            }
            other => {
                self.failed += 1;
                println!("  FAILED: {other:?}");
            }
        }
    }
}

/// A press of the first button that says `label` of the plugin's chat, newest message first, of a message whose
/// key starts with `key` when given, as Mostik gives it once it checked the button is there.
fn press(world: &Arc<Mutex<World>>, label: &str, key: Option<&str>, lang: Lang) -> PluginCall {
    let w = world.lock().unwrap();
    let end = format!("|{label}}}");
    let (n, action) = w
        .posts
        .iter()
        .rev()
        .filter(|p| p.author == PostAuthor::Plugin)
        .filter(|p| key.is_none_or(|k| p.key.as_deref().is_some_and(|pk| pk.starts_with(k))))
        .find_map(|p| {
            let to = p.text.find(&end)?;
            let at = p.text[..to].rfind("{do:")? + "{do:".len();
            Some((p.n, p.text[at..to].to_owned()))
        })
        .unwrap_or_else(|| panic!("a button «{label}»"));
    PluginCall::Press {
        n,
        action,
        now: Clock::default(),
        lang,
    }
}

/// A press of `action`, as of a button of an earlier version of the plugin in its chat.
fn press_action(world: &Arc<Mutex<World>>, action: &str, lang: Lang) -> PluginCall {
    let n = world.lock().unwrap().posts.last().map_or(1, |p| p.n);
    PluginCall::Press {
        n,
        action: action.into(),
        now: Clock::default(),
        lang,
    }
}

fn hello(lang: Lang) -> PluginCall {
    PluginCall::Hello {
        now: Clock::default(),
        lang,
    }
}

fn wake(tag: &str, lang: Lang) -> PluginCall {
    PluginCall::Wake {
        tag: tag.into(),
        due: NOW,
        now: Clock::default(),
        lang,
    }
}

/// A menu item on the message of `chat` at `minutes` ago, as Mostik gives it: no thread, no `mine`.
fn action(world: &Arc<Mutex<World>>, action: &str, chat: &str, text: &str, lang: Lang) -> PluginCall {
    let w = world.lock().unwrap();
    let m = w
        .messages
        .iter()
        .find(|m| m.chat == chat && m.text == text)
        .expect("a message");
    PluginCall::MessageAction {
        action: action.into(),
        chat: ChatView {
            id: chat.into(),
            title: chat.into(),
            ..ChatView::default()
        },
        message: MessageView {
            chat: m.chat.clone(),
            ts: m.ts,
            author: m.author.clone(),
            text: m.text.clone(),
            ..MessageView::default()
        },
        now: Clock::default(),
        lang,
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("the module");
    let wasm = std::fs::read(path).expect("reads");
    let plugin = Runtime::default().load(&wasm).expect("loads");
    for lang in Lang::ALL {
        let m = plugin.manifest_in(lang);
        println!(
            "{lang:?}: {} {} ({} KB), {:?}",
            m.name,
            m.version,
            wasm.len() >> 10,
            m.permissions
        );
        assert!(m.commands.is_empty(), "the list is by buttons alone");
        for a in &m.message_actions {
            println!("  menu: {} ({}), while {:?} is on", a.title, a.id, a.when);
        }
        for c in &m.choices {
            let values: Vec<&str> = c.values.iter().map(|v| v.title.as_str()).collect();
            println!("  choice: {} = {:?} of {}", c.title, c.default, values.join(", "));
        }
        for s in &m.settings {
            println!("  switch: {} = {}", s.title, s.default);
        }
    }
    let world = Arc::new(Mutex::new(world()));
    world.lock().unwrap().settings = plugin
        .manifest
        .settings
        .iter()
        .map(|s| (s.id.clone(), s.default))
        .collect();
    let mut bench = Bench {
        plugin,
        world: world.clone(),
        failed: 0,
        now: NOW,
    };
    let ru = Lang::Ru;
    let noon = NOW + 9 * 60 * MINUTE + 30 * MINUTE;
    bench.run("turned on: the welcome, and the list before any look", hello(ru));
    bench.expect("list", "Пока вопросов без ответа не нашёл");
    bench.refute("welcome", "{do:");
    bench.run("a session begins: the same welcome and list, which Mostik keeps as they are", hello(ru));
    // 02:30 in Moscow: looks keep the list, nothing is reminded of.
    bench.run("the start, at night: a look at once", wake(START, ru));
    bench.expect("list", "Без ответа за 7 дней");
    bench.run("a look at night", wake("check", ru));
    bench.refute("list", "Просматриваю чаты");
    bench.run(
        "mark Vera's promise in a thread",
        action(&world, "wait", "ops", "Пришлю логи завтра", ru),
    );
    bench.expect("list", "Пришлю логи завтра");
    bench.run(
        "stop waiting for a question",
        action(&world, "stop-waiting", "boris", "Залил?", ru),
    );
    bench.refute("list", "Залил?");
    bench.run("«не жду» in the list", press(&world, "не жду", Some("list"), ru));
    // Vera answers in the thread: the mark is answered, said so, and the list moves below.
    {
        let mut w = world.lock().unwrap();
        let root = w
            .messages
            .iter()
            .find(|m| m.text == "Релиз 1.4 в пятницу")
            .cloned()
            .unwrap();
        w.messages.push(reply(&root, 30, "Вера", "Логи в папке релиза"));
    }
    // An answer in a thread changes nothing Mostik tells of the chat: a chat with a question waiting is read again
    // every 2 hours, at night too.
    bench.now = NOW + 2 * 60 * MINUTE;
    bench.run("a look two hours after Vera's answer", wake("check", ru));
    bench.refute("list", "Пришлю логи завтра");
    bench.list_last();
    // The period of a day, picked in its settings: Mostik runs the start again.
    world.lock().unwrap().choices = BTreeMap::from([("period".to_owned(), "d1".to_owned())]);
    bench.run("the period of a day: a look at once", wake(START, ru));
    bench.expect("list", "за 1 день");
    world.lock().unwrap().choices.clear();
    bench.run("the period of a week again", wake(START, ru));
    bench.expect("list", "за 7 дней");
    // Noon in Moscow: what waits over 4 hours is reminded of, the list below it.
    bench.now = noon;
    bench.run("a look at noon", wake("check", ru));
    bench.expect("remind:", "Ждут ответа больше 4 часов");
    bench.list_last();
    bench.run("another look at noon", wake("check", ru));
    bench.run("«не жду» in the reminder", press(&world, "не жду", Some("remind:"), ru));
    bench.expect("remind:", "(больше не жду)");
    bench.run("a list's button of an earlier version", press_action(&world, "list:14:all", ru));
    bench.run("the welcome in English", hello(Lang::En));
    bench.expect("welcome", "Here are your questions");
    bench.now = NOW;
    bench.world = Arc::new(Mutex::new(heavy()));
    for lang in Lang::ALL {
        bench.run("the heaviest chats: the welcome", hello(lang));
        bench.run("the heaviest chats: the first look", wake(START, lang));
        // Their first pages do not reach the period's start: each is read deeper by a look of its own.
        for i in 0..3 {
            bench.run(&format!("the heaviest chats: look {}", i + 2), wake("check", lang));
        }
        bench.world.lock().unwrap().posts.clear();
        let mut fresh = heavy();
        fresh.storage.clear();
        bench.world = Arc::new(Mutex::new(fresh));
    }
    assert_eq!(bench.failed, 0, "runs that failed");
    println!("all runs passed");
}
