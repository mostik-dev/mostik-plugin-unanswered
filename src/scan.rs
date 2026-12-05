//! The list's check: the user's questions nobody answered. A call reads a few chats, those checked longest ago
//! first, and tells of the rest by their last check.
//!
//! A question is the user's message with a `?` or words that ask (a request too, where it is addressed).
//! An answer is told by its place, never by its sense: a reply in the question's thread, a quote of it, in
//! a direct chat anything the other one wrote after it; someone writing soon after it in a group is only
//! a maybe.

use std::collections::{BTreeMap, BTreeSet};

use mostik_plugin_api::guest::Page;
use mostik_plugin_api::{ChatView, MessageView, ReactionView};

use crate::cues::{addressed, closes, question, request};
use crate::host::Host;
use crate::store::{self, ChatState, Entry, Index, KEPT_TEXT, Open, Status};
use crate::text::{snippet, words};
use crate::time::{DAY, DAYS, MINUTE, PERIOD, PERIODS, period_days};

/// Someone writing this soon after a question in a group may be answering it.
const GAP: u64 = 25 * MINUTE;
/// Pages of one chat a call reads at most.
const PAGES: usize = 3;

/// Switches of the plugin's section of Preferences.
pub const REQUESTS: &str = "requests";
pub const REACTIONS: &str = "reactions";

/// What a list or a look asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opts {
    pub days: u64,
    /// Chats with something new before the rest (for a list); without, the longest not read first, so that
    /// busy chats do not keep the rest from being read (for a look).
    pub changed_first: bool,
    /// The requests to Telemost the call may make (Mostik's, `limits::MAX_READS` or `limits::MAX_OWN_READS`).
    pub reads: usize,
}

/// The period the user picked in the plugin's settings ([`PERIOD`]), or [`DAYS`].
pub fn chosen_days(host: &mut impl Host) -> u64 {
    host.choices()
        .get(PERIOD)
        .and_then(|id| period_days(id))
        .unwrap_or(DAYS)
}

/// A question or mark found, with what came of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub chat: String,
    pub open: Open,
    /// Told by a check before this call: when.
    pub checked: Option<u64>,
    /// Seen as it is now: in what was read now (see `Ask::seen`).
    pub seen: bool,
}

/// What a check of the chats found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The newest message time seen.
    pub now: u64,
    pub days: u64,
    pub items: Vec<Item>,
    /// Marked messages answered now, no longer waited for: chat and text.
    pub answered: Vec<(String, String)>,
    /// The questions found answered now, marked or not (not those the user closed): chat and time.
    pub resolved: BTreeSet<(String, u64)>,
    /// Chats in scope, read now (and which), and read only in part (the period not covered).
    pub chats: usize,
    /// Of those read, chats nobody wrote in for the period: checked with no request.
    pub quiet: usize,
    pub read: usize,
    pub fresh: BTreeSet<String>,
    /// Chats not read as far back as the period goes, by ID.
    pub partly: Vec<String>,
    /// Chats Mostik did not let it read.
    pub failed: Vec<String>,
    /// Chats not read now, with when they were last checked (0: never).
    pub stale: Vec<(String, u64)>,
    /// Why reading stopped short, if it did.
    pub stopped: Option<String>,
    /// Titles of chats by ID.
    pub titles: BTreeMap<String, String>,
}

/// What a check of a chat found: its state to keep, what is open (questions whose threads were not read:
/// unread), the texts of marks answered (no longer kept), the questions answered now, and those seen as
/// they are now.
#[derive(Default)]
struct Settled {
    state: ChatState,
    open: Vec<Open>,
    marks_answered: Vec<String>,
    answered_now: BTreeSet<u64>,
    seen: BTreeSet<u64>,
}

/// Whether `c` is the user's chat with themselves, as Mostik titles it in the list of granted chats.
pub fn notes(c: &ChatView) -> bool {
    c.direct && ["Заметки (чат с собой)", "Notes (your chat with yourself)"].contains(&c.title.as_str())
}

/// Checks the chats in `scope` and tells what waits: chat `current` is read first, then those checked
/// longest ago.
pub fn check(host: &mut impl Host, scope: &[ChatView], current: &str, opts: &Opts) -> Report {
    let settings = host.settings();
    let on = |id: &str, default: bool| settings.get(id).copied().unwrap_or(default);
    let rules = Rules {
        requests: on(REQUESTS, true),
        reactions: on(REACTIONS, false),
    };
    let mut index = Index::load(host);
    let mut scope = scope.to_vec();
    // Chat `current` first, then those with something new since they were read (or not read as far
    // back as this period goes), then the longest not read.
    let since = store::now(host).saturating_sub(opts.days * DAY);
    scope.sort_by_key(|c| {
        let entry = index.chats.get(&c.id);
        let at = entry.map_or(0, |e| e.at);
        let new = opts.changed_first && (changed(c, entry) || !entry.is_some_and(|e| e.covers(since)));
        (c.id != current, !new, at, !c.direct, c.title.clone())
    });
    let scope = &scope[..];
    let mut now = store::now(host);
    let wall = host.clock().ts;
    // A chat nobody wrote in since the period began holds none of its questions, and when it showed none before,
    // nothing waits there: it is checked by the time of its last message Mostik tells, with no request. The
    // period is looked at by the earlier of the newest message seen and the user's clock.
    let quiet_before = match (now, wall) {
        (0, at) | (at, 0) => at,
        (seen, wall) => seen.min(wall),
    }
    .saturating_sub(opts.days * DAY);
    let quiet: BTreeMap<String, u64> = scope
        .iter()
        .filter(|c| index.chats.get(&c.id).is_none_or(|e| e.open.is_empty()))
        .filter_map(|c| Some((c.id.clone(), c.last.filter(|at| *at < quiet_before)?)))
        .collect();
    let mut reads = opts.reads;
    let mut report = Report {
        days: opts.days,
        chats: scope.len(),
        quiet: quiet.len(),
        titles: scope.iter().map(|c| (c.id.clone(), c.title.clone())).collect(),
        ..Report::default()
    };
    // One page of as many chats as leaves a read for threads; the first chat always.
    let mut runs: Vec<ChatRun> = Vec::new();
    let mut refused = Vec::new();
    for c in scope.iter().filter(|c| !quiet.contains_key(&c.id)) {
        if reads == 0 || (!runs.is_empty() && reads <= 1 && scope.len() > 1) {
            break;
        }
        reads -= 1;
        match host.history(&c.id, None) {
            Ok(page) => {
                now = now.max(newest(&page));
                runs.push(ChatRun::new(host, c, page));
            }
            Err(e) => {
                if stop(&e) {
                    report.stopped = Some(e);
                    reads = 0;
                } else {
                    report.failed.push(c.title.clone());
                    refused.push(c.id.clone());
                }
            }
        }
    }
    let start = now.saturating_sub(opts.days * DAY);
    // A chat alone is read on to the period's start, before its threads.
    if let [run] = &mut runs[..] {
        while reads > 1 && run.pages < PAGES && run.more.is_some_and(|at| at > start) {
            reads -= 1;
            match host.history(&run.chat.id, run.more) {
                Ok(page) => run.add(page),
                Err(e) => {
                    if stop(&e) {
                        report.stopped = Some(e);
                        reads = 0;
                    }
                    break;
                }
            }
        }
    }
    let cached = |chat: &str| index.chats.get(chat).map(|e| e.open.clone()).unwrap_or_default();
    for run in &mut runs {
        run.judge(start, &rules, &cached(&run.chat.id));
    }
    // Threads: marked messages first, then those read least lately (one never read, first), the oldest
    // first: each is read in its turn, however few reads a check has.
    let mut jobs: Vec<(bool, u64, u64, usize, u64)> = Vec::new();
    for (r, run) in runs.iter().enumerate() {
        for ask in run.asks.iter().filter(|a| a.job) {
            jobs.push((!ask.marked, ask.thread_at, ask.ts, r, ask.thread.unwrap_or(ask.ts)));
        }
    }
    jobs.sort();
    let mut seen = BTreeSet::new();
    jobs.retain(|j| seen.insert((j.3, j.4)));
    for (_, _, _, r, root) in jobs {
        if reads == 0 {
            break;
        }
        reads -= 1;
        match host.thread(&runs[r].chat.id, root) {
            Ok(page) => runs[r].thread(root, page, (start, now), &rules),
            Err(e) if stop(&e) => {
                report.stopped = Some(e);
                reads = 0;
            }
            Err(_) => {}
        }
    }
    let mut read: BTreeSet<String> = runs.iter().map(|r| r.chat.id.clone()).collect();
    for run in runs {
        let chat = run.chat.id.clone();
        let newest = run.list.iter().map(|m| m.ts).max().unwrap_or(0);
        if run.more.is_some_and(|at| at > start) {
            report.partly.push(chat.clone());
        }
        let Settled {
            state,
            open,
            marks_answered,
            answered_now,
            seen,
        } = run.finish();
        report
            .answered
            .extend(marks_answered.into_iter().map(|t| (chat.clone(), t)));
        report
            .resolved
            .extend(answered_now.into_iter().map(|ts| (chat.clone(), ts)));
        report.items.extend(open.iter().map(|o| Item {
            chat: chat.clone(),
            open: o.clone(),
            checked: None,
            seen: seen.contains(&o.ts),
        }));
        // By the user's clock too: a message's time may run ahead of it, and the period is looked at by it.
        let since = match wall {
            0 => start,
            wall => start.min(wall.saturating_sub(opts.days * DAY)),
        };
        let entry = with_older(
            index.chats.get(&chat),
            Entry {
                at: now,
                newest,
                read_at: wall,
                since,
                open,
            },
            &answered_now_of(&report, &chat),
        );
        index.chats.insert(chat.clone(), entry);
        // A write refused leaves the next call to find it again.
        let _ = state.save(host, &chat, now);
    }
    for (chat, last) in quiet {
        let entry = index.chats.entry(chat.clone()).or_default();
        *entry = Entry {
            at: now,
            newest: last.max(entry.newest),
            read_at: wall,
            since: quiet_before,
            open: Vec::new(),
        };
        read.insert(chat);
    }
    // A chat Mostik refused goes to the end of the turn, with what it showed before.
    for chat in refused {
        let entry = index.chats.entry(chat).or_default();
        (entry.at, entry.read_at) = (now, wall);
    }
    for c in scope.iter().filter(|c| !read.contains(&c.id)) {
        let entry = index.chats.get(&c.id);
        report.stale.push((c.title.clone(), entry.map_or(0, |e| e.at)));
        for o in entry.map(|e| e.open.as_slice()).unwrap_or_default() {
            if o.marked || o.ts >= start {
                report.items.push(Item {
                    chat: c.id.clone(),
                    open: o.clone(),
                    checked: entry.map(|e| e.at),
                    seen: false,
                });
            }
        }
    }
    report.read = read.len();
    report.fresh = read;
    report.now = now;
    let _ = store::save_now(host, now);
    // The chats granted now, so that the index forgets those no longer granted.
    if let Ok(granted) = host.chats() {
        let keep: BTreeSet<&str> = granted.iter().map(|c| c.id.as_str()).collect();
        let _ = index.save(host, Some(&keep));
        store::forget_gone(host, &keep);
    }
    report
}

/// Mostik refused for the run or the minute, not for this chat: reading on is no use.
fn stop(reason: &str) -> bool {
    ["too many reads", "out of time", "request limit"]
        .iter()
        .any(|w| reason.contains(w))
}

/// Whether chat `c` has something new since it was read, by what Mostik tells of it; one it tells nothing of,
/// or not read yet, may.
/// `entry`, a chat read now for a period from `entry.since`, with the questions its check `before` found older
/// than that, of the longest period of the settings (what is of the period the check itself carried and judged
/// again, and so it does every mark): a shorter period tells nothing of those, and a longer list later finds
/// them still. Not those answered now (`answered`). Read for as long a period as that one, when the two met.
fn with_older(before: Option<&Entry>, mut entry: Entry, answered: &BTreeSet<u64>) -> Entry {
    let Some(before) = before else { return entry };
    let longest = PERIODS.iter().max().copied().unwrap_or(DAYS);
    let kept_since = entry.at.saturating_sub(longest * DAY);
    let older: Vec<Open> = before
        .open
        .iter()
        .filter(|o| !o.marked && o.ts < entry.since && o.ts >= kept_since && !answered.contains(&o.ts))
        .filter(|o| !entry.open.iter().any(|n| n.ts == o.ts))
        .cloned()
        .collect();
    entry.open.extend(older);
    entry.open.sort_by_key(|o| o.ts);
    if before.since != 0 && before.at >= entry.since {
        entry.since = entry.since.min(before.since);
    }
    entry
}

/// The questions of `chat` the check of `report` found answered now.
fn answered_now_of(report: &Report, chat: &str) -> BTreeSet<u64> {
    report
        .resolved
        .iter()
        .filter(|(c, _)| c == chat)
        .map(|(_, ts)| *ts)
        .collect()
}

pub fn changed(c: &ChatView, entry: Option<&Entry>) -> bool {
    match (c.last, entry) {
        (Some(last), Some(e)) => last > e.newest,
        _ => true,
    }
}

fn newest(page: &Page) -> u64 {
    page.messages.iter().map(|m| m.ts).max().unwrap_or(0)
}

struct Rules {
    requests: bool,
    reactions: bool,
}

/// What came of a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Open(Status),
    Answered,
    /// The user took it back.
    Closed,
}

#[derive(Debug, Clone)]
struct Ask {
    ts: u64,
    thread: Option<u64>,
    text: String,
    /// Who wrote it; of a mark of someone else's message, whose answer is waited for.
    author: String,
    mine: bool,
    marked: bool,
    replies: u32,
    reactions: Vec<ReactionView>,
    verdict: Verdict,
    /// Its thread is to be read.
    job: bool,
    /// Seen as it is now: in a page read now, or its thread read now. One carried from an earlier check is not,
    /// until its thread is read.
    seen: bool,
    /// When its thread was read (see [`Open::thread_at`]).
    thread_at: u64,
}

impl Ask {
    fn of(m: &MessageView, marked: bool) -> Self {
        Ask {
            ts: m.ts,
            thread: m.thread,
            text: m.text.clone(),
            author: m.author.clone(),
            mine: m.mine,
            marked,
            replies: m.replies,
            reactions: m.reactions.clone(),
            verdict: Verdict::Open(Status::Waiting),
            job: false,
            seen: true,
            thread_at: 0,
        }
    }

    fn open(&self) -> Option<Open> {
        let Verdict::Open(status) = self.verdict else {
            return None;
        };
        Some(Open {
            ts: self.ts,
            thread: self.thread,
            text: snippet(&self.text, KEPT_TEXT),
            status,
            marked: self.marked,
            from: (!self.mine).then(|| self.author.clone()),
            replies: self.replies,
            reactions: self
                .reactions
                .iter()
                .map(|r| match r.count {
                    1 => r.emoji.clone(),
                    n => format!("{}{n}", r.emoji),
                })
                .collect::<Vec<_>>()
                .join(" "),
            thread_at: self.thread_at,
        })
    }

    /// The status when nothing answered it: by its reactions.
    fn unanswered(&self, rules: &Rules) -> Verdict {
        match (self.reactions.is_empty(), rules.reactions) {
            (true, _) => Verdict::Open(Status::Waiting),
            (false, true) => Verdict::Answered,
            (false, false) => Verdict::Open(Status::Reacted),
        }
    }

    /// Whether `r` quotes it.
    fn quoted_by(&self, r: &MessageView) -> bool {
        r.quote.as_ref().is_some_and(|q| {
            // A part is cut with …
            let part = q.text.trim().trim_matches('…').trim();
            q.author == self.author && !part.is_empty() && self.text.contains(part)
        })
    }

    /// What `r`, written after it and not by the user, says of it: an answer, a maybe, or nothing.
    fn reply(&self, r: &MessageView, direct: bool, in_thread: bool) -> Option<Verdict> {
        if self.quoted_by(r) {
            return Some(Verdict::Answered);
        }
        // A mark of someone else's message waits for its author.
        let counts = self.mine || r.author == self.author;
        if counts && (direct || in_thread) {
            return Some(Verdict::Answered);
        }
        let soon = r.ts.saturating_sub(self.ts) <= GAP;
        let to_me = r.mentions_me && r.ts.saturating_sub(self.ts) <= DAY;
        (counts && (soon || to_me)).then_some(Verdict::Open(Status::Maybe))
    }

    /// Its verdict by what came after it in its place, oldest first: replies of its thread, or the chat.
    /// `closing` tells which of the user's messages there take a question back.
    fn judge(&mut self, later: &[MessageView], direct: bool, in_thread: bool, rules: &Rules, closing: &mut Closing) {
        let mut maybe = false;
        for r in later
            .iter()
            .filter(|r| r.ts > self.ts && r.kind.as_deref() != Some("system"))
        {
            if r.mine {
                // Taken back soon after, or anywhere in its thread.
                if self.mine && (in_thread || r.ts - self.ts <= DAY) && closing.of(r) {
                    self.verdict = Verdict::Closed;
                    return;
                }
                continue;
            }
            match self.reply(r, direct, in_thread) {
                Some(Verdict::Open(_)) => maybe = true,
                Some(v) => {
                    self.verdict = v;
                    return;
                }
                None => {}
            }
        }
        self.verdict = match maybe {
            true => Verdict::Open(Status::Maybe),
            false => self.unanswered(rules),
        };
    }
}

/// Which of the user's messages in one list take a question back ([`closes`]), each looked at once: every
/// question before such a message asks it again, and reading a long text costs more than all the rest.
#[derive(Default)]
struct Closing(BTreeMap<u64, bool>);

impl Closing {
    fn of(&mut self, m: &MessageView) -> bool {
        *self.0.entry(m.ts).or_insert_with(|| closes(&m.text))
    }
}

/// Whether the user's message `m` asks something.
fn asks(m: &MessageView, direct: bool, rules: &Rules) -> bool {
    let text = m.text.trim();
    if !m.mine || text.is_empty() || m.kind.is_some() || (!direct && words(text) < 2) {
        return false;
    }
    question(text) || (rules.requests && request(text) && (direct || addressed(text)))
}

/// One chat in a call.
struct ChatRun {
    chat: ChatView,
    state: ChatState,
    /// Its messages read, oldest first.
    list: Vec<MessageView>,
    /// Where to read on from, while there is more.
    more: Option<u64>,
    pages: usize,
    asks: Vec<Ask>,
}

impl ChatRun {
    fn new(host: &mut impl Host, chat: &ChatView, page: Page) -> Self {
        let mut run = ChatRun {
            chat: chat.clone(),
            state: ChatState::load(host, &chat.id),
            list: Vec::new(),
            more: None,
            pages: 0,
            asks: Vec::new(),
        };
        run.add(page);
        run
    }

    fn add(&mut self, page: Page) {
        let mut messages = page.messages;
        messages.retain(|m| m.thread.is_none());
        messages.extend(std::mem::take(&mut self.list));
        messages.sort_by_key(|m| m.ts);
        messages.dedup_by_key(|m| m.ts);
        self.list = messages;
        self.more = page.more;
        self.pages += 1;
    }

    /// The time from which all the chat was read; 0 when read from its start.
    fn from(&self) -> u64 {
        match self.more {
            Some(_) => self.list.first().map_or(u64::MAX, |m| m.ts),
            None => 0,
        }
    }

    /// Finds the questions and marks in what was read and judges them; what the last check left open
    /// before that is judged by what came after it.
    fn judge(&mut self, start: u64, rules: &Rules, cached: &[Open]) {
        let direct = self.chat.direct;
        let from = self.from();
        let mut found = Vec::new();
        let mut closing = Closing::default();
        for (i, m) in self.list.iter().enumerate() {
            let marked = self.state.marked_at(m.ts).cloned();
            let asking = m.ts >= start && !self.state.dismissed.contains(&m.ts) && asks(m, direct, rules);
            if !asking && marked.is_none() {
                continue;
            }
            let mut ask = Ask::of(m, marked.is_some());
            if let Some(mark) = &marked {
                ask.mine = mark.mine;
                ask.author = mark.author.clone();
            }
            ask.judge(&self.list[i + 1..], direct, false, rules, &mut closing);
            ask.thread_at = cached.iter().find(|o| o.ts == m.ts).map_or(0, |o| o.thread_at);
            if m.replies > 0 && matches!(ask.verdict, Verdict::Open(_)) {
                if ask.mine && self.state.answered.contains(&m.ts) {
                    ask.verdict = Verdict::Answered;
                } else {
                    ask.job = true;
                }
            }
            found.push(ask);
        }
        // A mark of a message gone from what was read was of one deleted.
        let list = &self.list;
        self.state
            .marked
            .retain(|mark| mark.thread.is_some() || mark.ts < from || list.iter().any(|m| m.ts == mark.ts));
        // Marks in threads, and marks and questions older than what was read now.
        let carried = self
            .state
            .marked
            .iter()
            .filter(|mark| mark.thread.is_some() || mark.ts < from)
            .map(|mark| {
                let open = cached.iter().find(|o| o.ts == mark.ts);
                (
                    mark.ts,
                    mark.thread,
                    mark.text.clone(),
                    mark.author.clone(),
                    mark.mine,
                    true,
                    open,
                )
            })
            .chain(
                cached
                    .iter()
                    .filter(|o| !o.marked && o.ts >= start && (o.thread.is_some() || o.ts < from))
                    .filter(|o| !self.state.dismissed.contains(&o.ts))
                    .map(|o| (o.ts, o.thread, o.text.clone(), String::new(), true, false, Some(o))),
            )
            .collect::<Vec<_>>();
        let me = self.list.iter().find(|m| m.mine).map(|m| m.author.clone());
        for (ts, thread, text, author, mine, marked, open) in carried {
            if found.iter().any(|a: &Ask| a.ts == ts) {
                continue;
            }
            let mut ask = Ask {
                ts,
                thread,
                text,
                // The user's name, for quotes of their question.
                author: match mine {
                    true => me.clone().unwrap_or(author),
                    false => author,
                },
                mine,
                marked,
                replies: open.map_or(0, |o| o.replies),
                reactions: Vec::new(),
                verdict: Verdict::Open(open.map_or(Status::Waiting, |o| o.status)),
                job: false,
                seen: false,
                thread_at: open.map_or(0, |o| o.thread_at),
            };
            if thread.is_none() {
                // All read now came after it.
                let was = ask.verdict;
                ask.judge(&self.list, direct, false, rules, &mut closing);
                if ask.verdict == Verdict::Open(Status::Waiting) || ask.verdict == Verdict::Open(Status::Maybe) {
                    ask.verdict = was;
                }
            }
            // Its replies as told then: its thread is read, an answer may have come there since.
            ask.job = matches!(ask.verdict, Verdict::Open(_));
            if ask.job && thread.is_none() && mine && self.state.answered.contains(&ts) {
                ask.verdict = Verdict::Answered;
                ask.job = false;
            }
            found.push(ask);
        }
        self.asks = found;
    }

    /// Judges by the replies of the thread under `root` (newest first), read at `now`, the questions in it, and
    /// finds the user's questions among them.
    fn thread(&mut self, root: u64, page: Page, (start, now): (u64, u64), rules: &Rules) {
        let mut replies = page.messages;
        replies.sort_by_key(|m| m.ts);
        let direct = self.chat.direct;
        let mut closing = Closing::default();
        for ask in self
            .asks
            .iter_mut()
            .filter(|a| a.job && a.thread.unwrap_or(a.ts) == root)
        {
            ask.job = false;
            ask.seen = true;
            ask.thread_at = now;
            if let Some(me) = replies.iter().find(|m| m.ts == ask.ts) {
                ask.reactions = me.reactions.clone();
            }
            // With nothing after it, what was told of it stays.
            if !replies.iter().any(|r| r.ts > ask.ts) {
                continue;
            }
            ask.judge(&replies, direct, true, rules, &mut closing);
            if ask.verdict == Verdict::Answered && ask.thread.is_none() && ask.mine {
                self.state.answered.push(ask.ts);
            }
        }
        for (i, m) in replies.iter().enumerate() {
            let known = self.asks.iter().any(|a| a.ts == m.ts);
            if known || m.ts < start || self.state.dismissed.contains(&m.ts) || !asks(m, direct, rules) {
                continue;
            }
            let mut ask = Ask::of(m, false);
            ask.thread = Some(root);
            ask.thread_at = now;
            ask.judge(&replies[i + 1..], direct, true, rules, &mut closing);
            self.asks.push(ask);
        }
    }

    /// What the check of the chat found (see [`Settled`]).
    fn finish(mut self) -> Settled {
        let mut out = Settled::default();
        for mut ask in self.asks {
            if ask.job && ask.thread.is_none() && ask.replies > 0 && ask.verdict == Verdict::Open(Status::Waiting) {
                ask.verdict = Verdict::Open(Status::Unread);
            }
            if ask.verdict == Verdict::Answered {
                out.answered_now.insert(ask.ts);
            }
            if ask.seen {
                out.seen.insert(ask.ts);
            }
            match ask.verdict {
                // Closed by the user («не надо»): the mark goes without a word.
                Verdict::Answered | Verdict::Closed if ask.marked => {
                    self.state.marked.retain(|m| m.ts != ask.ts);
                    if ask.verdict == Verdict::Answered {
                        out.marks_answered.push(snippet(&ask.text, KEPT_TEXT));
                    }
                }
                _ => out.open.extend(ask.open()),
            }
        }
        out.open.sort_by_key(|o| o.ts);
        out.state = self.state;
        out
    }
}

#[cfg(test)]
mod tests;
