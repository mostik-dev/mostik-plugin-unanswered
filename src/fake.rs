//! In-memory Mostik for tests: chats, messages, storage and switches; records every request and stops
//! reading after as many as Mostik allows a run.

use std::collections::BTreeMap;

use mostik_plugin_api::guest::{Found, Page};
use mostik_plugin_api::{ChatView, Clock, MessageView, PostView};

use crate::host::{Host, PAGE};
use crate::text::fold;
use crate::time::MINUTE;

/// 2026-12-01 02:30 Moscow.
pub const NOW: u64 = 1_796_081_400_000_000;

/// A readable chat.
pub fn chat(id: &str, title: &str) -> ChatView {
    ChatView {
        id: id.into(),
        title: title.into(),
        read: true,
        ..ChatView::default()
    }
}

/// A message in `chat`, `minutes` before [`NOW`].
pub fn said(chat: &str, minutes: u64, author: &str, text: &str) -> MessageView {
    MessageView {
        chat: chat.into(),
        ts: NOW - minutes * MINUTE,
        author: author.into(),
        text: text.into(),
        ..MessageView::default()
    }
}

#[derive(Default)]
pub struct Fake {
    pub chats: Vec<ChatView>,
    pub messages: Vec<MessageView>,
    pub storage: BTreeMap<String, String>,
    pub settings: BTreeMap<String, bool>,
    pub choices: BTreeMap<String, String>,
    /// Requests made: `history <chat>`, `thread <chat>`, `search <query>`.
    pub asked: Vec<String>,
    /// Reads made in this run, and how many Mostik lets it make: a command's by default.
    pub reads: usize,
    pub budget: Option<usize>,
    /// The time of the calls: none by default, as from an older Mostik.
    pub clock: Clock,
    /// It tells each chat's newest message ([`ChatView::last`]), as Mostik does: off by default, as an older one.
    pub tells_last: bool,
    /// Its own chat.
    pub posts: Vec<PostView>,
}

impl Fake {
    pub fn new(chats: Vec<ChatView>, messages: Vec<MessageView>) -> Self {
        Fake {
            chats,
            messages,
            ..Fake::default()
        }
    }

    /// Starts another run: Mostik counts reads by run.
    pub fn next_run(&mut self) {
        self.reads = 0;
        self.asked.clear();
    }

    fn read(&mut self, what: String, chat: &str) -> Result<(), String> {
        if self.reads >= self.budget.unwrap_or(mostik_plugin_api::limits::MAX_READS as usize) {
            return Err("too many reads in one run".into());
        }
        self.reads += 1;
        self.asked.push(what);
        match self.chats.iter().any(|c| c.id == chat && c.read) {
            true => Ok(()),
            false => Err("the chat is not granted".into()),
        }
    }

    /// Of `chat` and `thread`, newest first.
    fn of(&self, chat: &str, thread: Option<u64>) -> Vec<MessageView> {
        let mut list: Vec<MessageView> = self
            .messages
            .iter()
            .filter(|m| m.chat == chat && m.thread == thread)
            .cloned()
            .collect();
        list.sort_by_key(|m| std::cmp::Reverse(m.ts));
        list
    }
}

/// The newest [`PAGE`] of `list` (newest first) and the cursor if there is more.
fn page(list: Vec<MessageView>) -> Page {
    let more = list.len() > usize::from(PAGE);
    let messages: Vec<MessageView> = list.into_iter().take(usize::from(PAGE)).collect();
    Page {
        more: messages.last().filter(|_| more).map(|m| m.ts),
        messages,
    }
}

impl Host for Fake {
    fn chats(&mut self) -> Result<Vec<ChatView>, String> {
        let mut chats = self.chats.clone();
        if self.tells_last {
            for c in chats.iter_mut().filter(|c| c.read) {
                c.last = self
                    .messages
                    .iter()
                    .filter(|m| m.chat == c.id && m.thread.is_none())
                    .map(|m| m.ts)
                    .max();
            }
        }
        Ok(chats)
    }

    fn history(&mut self, chat: &str, before: Option<u64>) -> Result<Page, String> {
        self.read(format!("history {chat}"), chat)?;
        let mut list = self.of(chat, None);
        list.retain(|m| before.is_none_or(|b| m.ts < b));
        Ok(page(list))
    }

    fn after(&mut self, chat: &str, after: u64) -> Result<Page, String> {
        self.read(format!("after {chat}"), chat)?;
        let mut list = self.of(chat, None);
        list.retain(|m| m.ts > after);
        // The first ones after it, newest first.
        list.reverse();
        list.truncate(usize::from(PAGE));
        list.reverse();
        Ok(Page {
            messages: list,
            more: None,
        })
    }

    fn thread(&mut self, chat: &str, thread: u64) -> Result<Page, String> {
        self.read(format!("thread {chat}"), chat)?;
        Ok(page(self.of(chat, Some(thread))))
    }

    fn search(&mut self, chat: &str, query: &str) -> Result<Found, String> {
        self.read(format!("search {query}"), chat)?;
        let words: Vec<String> = fold(query).split_whitespace().map(str::to_owned).collect();
        let mut messages: Vec<MessageView> = self
            .messages
            .iter()
            .filter(|m| m.chat == chat && words.iter().all(|w| fold(&m.text).contains(w.as_str())))
            .cloned()
            .collect();
        messages.sort_by_key(|m| std::cmp::Reverse(m.ts));
        Ok(Found {
            messages,
            ..Found::default()
        })
    }

    fn get(&mut self, key: &str) -> Option<String> {
        self.storage.get(key).cloned()
    }

    fn set(&mut self, key: &str, value: Option<&str>) -> Result<(), String> {
        match value {
            Some(v) => self.storage.insert(key.into(), v.into()),
            None => self.storage.remove(key),
        };
        Ok(())
    }

    fn keys(&mut self) -> Vec<String> {
        self.storage.keys().cloned().collect()
    }

    fn settings(&mut self) -> BTreeMap<String, bool> {
        self.settings.clone()
    }

    fn choices(&mut self) -> BTreeMap<String, String> {
        self.choices.clone()
    }

    fn clock(&mut self) -> Clock {
        self.clock
    }

    fn own_post(&mut self, n: u64) -> Option<PostView> {
        self.posts.iter().find(|p| p.n == n).cloned()
    }
}
