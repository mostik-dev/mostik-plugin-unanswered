//! Looks. Mostik wakes the plugin: at its start, when a setting changes, and then when it asks. While Mostik is
//! open the plugin looks at the chats every [`EVERY`] ([`SCANNING`] while some are still to be looked at for the
//! period) and keeps the list of its chat up to date in place. On the working day it also writes there of the
//! questions waiting longer than the user picked ([`DELAY`]), again every [`AGAIN`] while they wait, each with a
//! button that lets it go; and of those answered since it reminded of them, or marked. What it writes notifies,
//! and the list moves below it.

use std::collections::BTreeSet;

use mostik_plugin_api::{ChatView, Clock, Effect, START, limits};

use crate::host::Host;
use crate::lang::{either, tr};
use crate::press::stop_button;
use crate::report::{self, link, shown_text};
use crate::scan::{self, Opts};
use crate::store::{self, Index, Open, Remind, Reminded, Status, asked};
use crate::text::{for_draft, snippet};
use crate::time::{DAY, DELAY, DELAYS, HOUR, MINUTE, age, delay_hours, over};

/// The tag of the wake-up of a look.
pub const CHECK: &str = "check";
/// The switch of reminders.
pub const REMIND: &str = "remind";
/// How long a question waits between reminders after the first one, which comes when the user picked ([`DELAY`]).
const AGAIN: u64 = DAY;
/// How often the chats are looked at, and while some are still to be looked at for the period: Mostik wakes a
/// plugin at most every 5 minutes.
const EVERY: u64 = 10 * MINUTE;
const SCANNING: u64 = 5 * MINUTE;
/// The working day of reminders, in local hours: from `FROM` to `TO`.
const FROM: u64 = 9;
const TO: u64 = 19;
/// How long a chat with questions reminded of goes without a look, when nothing new is written there.
const AGAIN_LOOK: u64 = 2 * HOUR;
/// The most questions one reminder names: each with a link, within those a message may have.
const NAMED: usize = 10;
const _: () = assert!(NAMED <= mostik_plugin_api::limits::MAX_POST_LINKS);

/// What a wake-up of `tag` does: at the start, a look at once.
pub fn wake(host: &mut impl Host, tag: &str) -> Result<Vec<Effect>, String> {
    let clock = host.clock();
    // An older Mostik tells no time: no look of its own.
    if clock.ts == 0 {
        return Ok(vec![Effect::Unwake { tag: CHECK.into() }]);
    }
    match tag {
        START | CHECK => look(host, clock),
        _ => Ok(vec![]),
    }
}

/// The hours a question waits before its first reminder: as the user picked ([`DELAY`]), or the shortest.
pub fn chosen_delay(host: &mut impl Host) -> u64 {
    host.choices()
        .get(DELAY)
        .and_then(|id| delay_hours(id))
        .unwrap_or(DELAYS[0])
}

fn wake_at(at: u64) -> Effect {
    Effect::Wake { tag: CHECK.into(), at }
}

/// `at`, or when the working day after it begins, by the user's clock.
fn next(clock: Clock, at: u64) -> u64 {
    let offset = i64::from(clock.utc_offset_min) * 60 * 1_000_000;
    let local = at as i64 + offset;
    let in_day = local.rem_euclid(DAY as i64) as u64;
    let hour = in_day / HOUR;
    if (FROM..TO).contains(&hour) {
        return at;
    }
    let midnight = local - in_day as i64;
    let day = if hour < FROM { 0 } else { DAY as i64 };
    (midnight + day + (FROM * HOUR) as i64 - offset).max(0) as u64
}

/// A look: the chats that may have changed, or a busy one read deeper; in the working day, what waits longer than
/// the user picked ([`DELAY`]); what was answered; the list; the next look.
fn look(host: &mut impl Host, clock: Clock) -> Result<Vec<Effect>, String> {
    let now = clock.ts;
    let reminding = host.settings().get(REMIND).copied().unwrap_or(true) && next(clock, now) == now;
    // Only what may have changed: what Mostik tells has something new, what was not looked at for the period yet,
    // what is due, and what was reminded of and not looked at for a while; the day's limit of requests is shared
    // by all plugins. Of the period the user picked.
    let days = scan::chosen_days(host);
    let hours = chosen_delay(host);
    let first = hours * HOUR;
    let mut index = Index::load(host);
    let reminded = Reminded::load(host, now);
    let chats: Vec<ChatView> = host
        .chats()?
        .into_iter()
        .filter(|c| c.read && !scan::notes(c))
        .collect();
    // A busy chat whose first page did not reach the period's start is read deeper, alone, in a look of its own.
    let deeper = index.deeper.first().cloned();
    let scope: Vec<ChatView> = match &deeper {
        Some(id) => {
            index.deeper.remove(0);
            index.clone().save(host, None)?;
            chats.into_iter().filter(|c| c.id == *id).collect()
        }
        None => chats
            .into_iter()
            .filter(|c| to_look(c, &index, &reminded, (now, days, reminding.then_some(first))))
            .collect(),
    };
    let mut effects = vec![];
    if !scope.is_empty() {
        let opts = Opts {
            days,
            changed_first: false,
            reads: limits::MAX_OWN_READS as usize,
        };
        let report = scan::check(host, &scope, deeper.as_deref().unwrap_or(""), &opts);
        if deeper.is_none() && !report.partly.is_empty() {
            let mut index = Index::load(host);
            for chat in &report.partly {
                if !index.deeper.contains(chat) {
                    index.deeper.push(chat.clone());
                }
            }
            index.save(host, None)?;
        }
        let since = report.now.saturating_sub(days * DAY);
        let title = |chat: &str| {
            let t = report.titles.get(chat).map_or("", String::as_str);
            for_draft(t, 40).unwrap_or_else(|| either("чат", "a chat").into())
        };
        // Read before: the look does not change it.
        let mut reminded = reminded;
        let mut size = reminded.size();
        let mut due: Vec<(u64, String)> = vec![];
        // Only what was seen as it is now: one told of by an earlier check may have been answered since.
        for i in report
            .items
            .iter()
            .filter(|i| reminding && i.open.status == Status::Waiting && i.seen)
        {
            let key = asked(&i.chat, i.open.ts);
            let last = reminded.0.get(&key).map(|r| r.at);
            if now.saturating_sub(i.open.ts) < first || last.is_some_and(|l| now.saturating_sub(l) < AGAIN) {
                continue;
            }
            let r = Remind {
                at: now,
                thread: i.open.thread,
                text: snippet(&i.open.text, store::REMIND_TEXT),
            };
            // One with no room is reminded of when there is.
            if reminded.add(&mut size, key, r) {
                let mut line = format!(
                    "• {} · {}: «{}» {}",
                    age(now, i.open.ts),
                    title(&i.chat),
                    shown_text(&i.open.text),
                    link(&i.chat, i.open.ts, i.open.thread)
                );
                if let Some(stop) = stop_button(&i.chat, i.open.ts) {
                    line = format!("{line} {stop}");
                }
                due.push((i.open.ts, line));
            }
        }
        // Answered since a reminder: found answered now. Those of a chat read now that are no longer open
        // otherwise (the user closed them, or they left what is kept) are let go without a word.
        let open: BTreeSet<String> = report.items.iter().map(|i| asked(&i.chat, i.open.ts)).collect();
        let gone: Vec<(String, String, u64)> = reminded
            .0
            .keys()
            .filter(|k| !open.contains(*k))
            .filter_map(|k| {
                let (chat, ts) = k.rsplit_once(' ')?;
                Some((k.clone(), chat.to_owned(), ts.parse::<u64>().ok()?))
            })
            // One older than the period now was not looked at: it goes once it would be reminded of again anyway,
            // and is not reminded of sooner meanwhile (should the period grow back).
            .filter(|(key, chat, ts)| {
                let cooled = reminded.0.get(key).is_some_and(|r| now.saturating_sub(r.at) >= AGAIN);
                report.resolved.contains(&(chat.clone(), *ts))
                    || (report.fresh.contains(chat) && (*ts >= since || cooled))
            })
            .collect();
        let mut answered: Vec<String> = vec![];
        let mut told: BTreeSet<(String, String)> = BTreeSet::new();
        for (key, chat, ts) in gone {
            let Some(r) = reminded.0.remove(&key) else { continue };
            if report.resolved.contains(&(chat.clone(), ts)) {
                told.insert((chat.clone(), snippet(&r.text, store::REMIND_TEXT)));
                answered.push(format!(
                    "• {}: «{}» {}",
                    title(&chat),
                    shown_text(&r.text),
                    link(&chat, ts, r.thread)
                ));
            }
        }
        // Marks answered, told by the look itself, but not twice.
        answered.extend(
            report
                .answered
                .iter()
                .filter(|(chat, text)| !told.contains(&(chat.clone(), snippet(text, store::REMIND_TEXT))))
                .map(|(chat, text)| format!("• {}: «{}»", title(chat), shown_text(text))),
        );
        // The oldest first, as in the list.
        due.sort();
        let due: Vec<String> = due.into_iter().map(|(_, line)| line).collect();
        if reminding && !due.is_empty() {
            effects.push(post(
                tr!(
                    "Ждут ответа больше {}: {}",
                    "Waiting over {} for an answer: {}",
                    over(hours),
                    due.len()
                ),
                due,
                // Its own, so that its buttons change it in place.
                Some(format!("remind:{now}")),
            ));
        }
        if !answered.is_empty() {
            effects.push(post(either("Ответили:", "Answered:").into(), answered, None));
        }
        reminded.save(host)?;
        store::save_now(host, now)?;
    }
    // The list in place, or below what was written now; the next look sooner while some chats wait for theirs.
    let view = report::view(host)?;
    match effects.is_empty() {
        true => effects.push(report::post(&view)),
        false => effects.extend(report::moved(&view)),
    }
    let busy = view.looking() || !Index::load(host).deeper.is_empty();
    effects.push(wake_at(now + if busy { SCANNING } else { EVERY }));
    Ok(effects)
}

/// Whether a look at `now` of a period of `days` is to read chat `c`: something new was written there since it
/// was read (or Mostik does not tell), it was not read as far back as the period goes, a question of the period
/// there waits for a reminder when one is to be written (`reminding`: after how long), or one waiting or reminded
/// of was not looked at for [`AGAIN_LOOK`] (an answer in its thread changes nothing Mostik tells).
fn to_look(c: &ChatView, index: &Index, reminded: &Reminded, (now, days, reminding): (u64, u64, Option<u64>)) -> bool {
    let Some(entry) = index.chats.get(&c.id) else {
        return true;
    };
    let since = now.saturating_sub(days * DAY);
    if scan::changed(c, Some(entry)) || !entry.covers(since) {
        return true;
    }
    let last_reminded = |ts| reminded.0.get(&asked(&c.id, ts)).map(|r| r.at);
    // Waiting, or with replies in its thread not read yet: those may be waiting too.
    let waiting = |o: &Open| (o.marked || o.ts >= since) && matches!(o.status, Status::Waiting | Status::Unread);
    let due = reminding.is_some_and(|first| {
        entry.open.iter().filter(|o| waiting(o)).any(|o| {
            now.saturating_sub(o.ts) >= first && last_reminded(o.ts).is_none_or(|at| now.saturating_sub(at) >= AGAIN)
        })
    });
    // Its questions are known by the chat and a space ([`asked`]).
    // Any it reminded of: a mark is waited for whatever its age, and one older than the period goes at that
    // look, once it would be reminded of again anyway.
    let prefix = format!("{} ", c.id);
    let told = reminded.0.keys().any(|k| k.starts_with(&prefix)) || entry.open.iter().any(waiting);
    // By the user's clock: a message's time may run ahead of it.
    let read_at = match entry.read_at {
        0 => entry.at,
        at => at,
    };
    due || (told && now.saturating_sub(read_at) >= AGAIN_LOOK)
}

/// A message of `head` and the first [`NAMED`] of `lines`, those Mostik would take, with the key `key`; how many
/// more there are, which the list below it has.
fn post(head: String, lines: Vec<String>, key: Option<String>) -> Effect {
    let total = lines.len();
    let (mut text, shown) = report::joined(head, lines.into_iter().take(NAMED));
    let more = total - shown;
    if more > 0 {
        text += &tr!("\nИ ещё в списке: {}", "\nAnd {} more on the list", more);
    }
    Effect::Post { key, text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Fake, NOW, chat, said};
    use crate::report;
    use mostik_plugin_api::{Lang, MessageView, guest::in_lang};

    /// 2026-12-01 02:30 Moscow is 23:30 UTC the day before.
    const MSK: i32 = 180;

    fn clock(ts: u64) -> Clock {
        Clock {
            ts,
            utc_offset_min: MSK,
        }
    }

    #[test]
    fn the_working_day_is_the_users() {
        // 02:30 Moscow: the day begins at 09:00 Moscow.
        assert_eq!(next(clock(NOW), NOW), NOW + 6 * HOUR + 30 * MINUTE);
        let noon = NOW + 9 * HOUR + 30 * MINUTE;
        assert_eq!(next(clock(noon), noon), noon);
        // 19:10 Moscow: tomorrow at 09:00.
        let evening = NOW + 16 * HOUR + 40 * MINUTE;
        assert_eq!(next(clock(evening), evening), evening + 13 * HOUR + 50 * MINUTE);
    }

    fn team(now: u64) -> Fake {
        let mut host = Fake::new(
            vec![chat("c1", "dev"), chat("c2", "ops")],
            vec![
                MessageView {
                    mine: true,
                    ..said("c1", 300, "Я", "Кто владелец таблицы payments?")
                },
                MessageView {
                    mine: true,
                    ..said("c2", 60, "Я", "Логи уже залили?")
                },
            ],
        );
        for c in &mut host.chats {
            c.direct = false;
        }
        host.clock = clock(now);
        host
    }

    /// What a look wrote in the plugin's chat but the list: what notifies.
    fn posts(effects: &[Effect]) -> Vec<&str> {
        effects
            .iter()
            .filter_map(|e| match e {
                Effect::Post { key, text } if key.as_deref() != Some(report::LIST) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// The list a look leaves, in place or moved below what it wrote.
    fn list_of(effects: &[Effect]) -> &str {
        let moved = effects
            .iter()
            .any(|e| matches!(e, Effect::Unpost { key } if key == report::LIST));
        let list = effects.iter().find_map(|e| match e {
            Effect::Post { key: Some(k), text } if k == report::LIST => Some(text.as_str()),
            _ => None,
        });
        assert_eq!(moved, !posts(effects).is_empty(), "{effects:?}");
        list.unwrap_or_else(|| panic!("no list: {effects:?}"))
    }

    #[test]
    fn a_look_reminds_of_what_waits_over_four_hours_once_a_day() {
        // Noon in Moscow: the first message is 5 hours old, the second one 1.
        let noon = NOW;
        let mut host = team(noon);
        host.clock.utc_offset_min = 0;
        // 23:30 UTC is out of the day: shown as noon by a zone where it is.
        host.clock.utc_offset_min = 12 * 60 + 30;
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        let texts = posts(&out);
        assert_eq!(texts.len(), 1, "{out:?}");
        assert!(
            texts[0]
                .starts_with("Ждут ответа больше 4 часов: 1\n• 5 ч · dev: «Кто владелец таблицы payments?» {link:c1:"),
            "{}",
            texts[0]
        );
        // With a button that lets it go, in a message of its own that the button changes.
        assert!(texts[0].ends_with("|не жду}"), "{}", texts[0]);
        assert!(matches!(&out[0], Effect::Post { key: Some(k), .. } if *k == format!("remind:{noon}")));
        assert!(matches!(out.last(), Some(Effect::Wake { tag, at }) if tag == CHECK && *at == noon + EVERY));
        // Not again the same day.
        host.next_run();
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(posts(&out).is_empty(), "{out:?}");
    }

    #[test]
    fn a_longer_wait_picked_reminds_later() {
        // Noon in a zone where it is: the first question waits 5 hours, over 4 but not 8.
        let mut host = team(NOW);
        host.clock.utc_offset_min = 12 * 60 + 30;
        host.choices = [(DELAY.to_owned(), crate::time::delay_id(8))].into();
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(posts(&out).is_empty(), "{out:?}");
        // At 16:00 there it waits 9 hours, and the second one 5: only the first is reminded of.
        host.clock.ts = NOW + 4 * HOUR;
        host.next_run();
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        let texts = posts(&out);
        assert_eq!(texts.len(), 1, "{out:?}");
        assert!(
            texts[0].starts_with("Ждут ответа больше 8 часов: 1\n• 9 ч · dev: «Кто владелец таблицы payments?»"),
            "{}",
            texts[0]
        );
    }

    /// `host` with the period of `days` picked.
    fn period(host: &mut Fake, days: u64) {
        let id = crate::time::period_id(days);
        host.choices = [(crate::time::PERIOD.to_owned(), id)].into();
    }

    #[test]
    fn a_longer_period_looks_at_quiet_chats_again_and_a_shorter_one_keeps_what_was_told() {
        // Noon in a zone where it is: a question of two days in a chat where nothing is new.
        let mut host = team(NOW);
        host.clock.utc_offset_min = 12 * 60 + 30;
        host.tells_last = true;
        host.messages.push(MessageView {
            mine: true,
            ..said("c2", 2 * 24 * 60, "Я", "Кто подпишет акт?")
        });
        period(&mut host, 1);
        in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        let reminded = |host: &mut Fake| Reminded::load(host, NOW).0.len();
        assert_eq!(reminded(&mut host), 1, "the question of a day only");
        // Nothing new: of a day, it is not looked at again; of 14 days, it is, and the older one is told of.
        let quiet = |host: &mut Fake, days| {
            let chats = host.chats().unwrap();
            let (index, told) = (Index::load(host), Reminded::load(host, NOW));
            to_look(&chats[1], &index, &told, (NOW, days, Some(4 * HOUR)))
        };
        assert!(!quiet(&mut host, 1));
        assert!(quiet(&mut host, 14));
        period(&mut host, 14);
        host.next_run();
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(posts(&out).iter().any(|p| p.contains("Кто подпишет акт?")), "{out:?}");
        assert_eq!(reminded(&mut host), 2);
        // Back to a day: the one of two days is out of sight, not answered: not let go, so not told again today.
        period(&mut host, 1);
        host.messages.push(said("c2", 1, "Вера", "Привет"));
        host.next_run();
        in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert_eq!(reminded(&mut host), 2);
        // A day later it would be reminded of again anyway: then it goes, and leaves room for others.
        host.clock.ts = NOW + AGAIN;
        host.messages.push(said("c2", 0, "Вера", "Ещё"));
        host.next_run();
        in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        let left = Reminded::load(&mut host, NOW + AGAIN);
        assert!(!left.0.keys().any(|k| k.starts_with("c2 ")), "{:?}", left.0.keys());
        // The list of the reminder's period, at the time it was written.
        let mut many = team(NOW);
        many.clock.utc_offset_min = 12 * 60 + 30;
        period(&mut many, 14);
        for i in 0..NAMED + 2 {
            many.messages.push(MessageView {
                mine: true,
                ..said("c1", 300 + i as u64, "Я", &format!("Вопрос номер {i}?"))
            });
        }
        let out = in_lang(Lang::Ru, || wake(&mut many, CHECK).unwrap());
        assert!(posts(&out)[0].contains("\nИ ещё в списке: "), "{out:?}");
        assert!(list_of(&out).contains("Вопрос номер 1?"), "{out:?}");
    }

    #[test]
    fn an_answer_after_a_reminder_is_told() {
        let mut host = team(NOW);
        host.clock.utc_offset_min = 12 * 60 + 30;
        in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        let mut answer = said("c1", 10, "Вера", "Таблица моя");
        answer.thread = Some(host.messages[0].ts);
        host.messages[0].replies = 1;
        host.messages.push(answer);
        host.next_run();
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        let texts = posts(&out);
        assert!(
            texts
                .iter()
                .any(|t| t.starts_with("Ответили:\n• dev: «Кто владелец таблицы payments?»")),
            "{out:?}"
        );
    }

    #[test]
    fn a_look_reads_only_what_may_have_changed() {
        let mut host = team(NOW);
        host.clock.utc_offset_min = 12 * 60 + 30;
        host.tells_last = true;
        host.budget = Some(limits::MAX_OWN_READS as usize);
        // A third chat, quiet: what is there was answered.
        host.chats.push(ChatView {
            direct: false,
            ..chat("c3", "quiet")
        });
        host.messages.push(said("c3", 600, "Вера", "Всем привет"));
        in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(host.asked.iter().any(|a| a == "history c3"), "{:?}", host.asked);
        // Twenty minutes on: dev was reminded of, ops waits only an hour and some, quiet has nothing new.
        host.next_run();
        host.clock.ts = NOW + EVERY;
        in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(host.asked.is_empty(), "{:?}", host.asked);
        // Something new in the quiet chat: only it is read.
        host.messages.push(said("c3", 0, "Вера", "Есть новости?"));
        host.next_run();
        host.clock.ts = NOW + 2 * EVERY;
        in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert_eq!(host.asked, ["history c3"]);
        // Hours on, ops waits over four: its chat is read for it, the others are not.
        host.next_run();
        host.clock.ts = NOW + 3 * HOUR + 30 * MINUTE;
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(host.asked.contains(&"history c2".to_owned()), "{:?}", host.asked);
        assert!(!host.asked.contains(&"history c3".to_owned()), "{:?}", host.asked);
        assert!(posts(&out).iter().any(|t| t.contains("Логи уже залили?")), "{out:?}");
    }

    #[test]
    fn busy_chats_do_not_keep_a_quiet_one_from_its_reminder() {
        // The quiet chat is read at the first look, its question three hours old: due an hour later.
        let busy: Vec<String> = (1..=12).map(|i| format!("b{i:02}")).collect();
        let mut chats: Vec<ChatView> = vec![chat("a-quiet", "a-quiet")];
        chats.extend(busy.iter().map(|id| chat(id, id)));
        for c in &mut chats {
            c.direct = false;
        }
        let mut host = Fake::new(
            chats,
            vec![MessageView {
                mine: true,
                ..said("a-quiet", 180, "Я", "Кто владелец таблицы payments?")
            }],
        );
        host.clock = clock(NOW);
        host.clock.utc_offset_min = 12 * 60 + 30;
        host.tells_last = true;
        host.budget = Some(limits::MAX_OWN_READS as usize);
        let mut reminded = false;
        for look in 0..7 {
            // Something new in every busy chat before each look: they all have something to read.
            for id in &busy {
                let mut news = said(id, 0, "Вера", "Новости");
                news.ts = NOW + look * EVERY;
                host.messages.push(news);
            }
            host.next_run();
            host.clock.ts = NOW + look * EVERY;
            let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
            if look == 0 {
                assert!(host.asked.iter().any(|a| a == "history a-quiet"), "{:?}", host.asked);
            }
            reminded |= posts(&out).iter().any(|t| t.contains("payments"));
        }
        assert!(reminded, "the quiet chat's question was never reminded of");
    }

    #[test]
    fn an_answer_in_a_thread_is_told_within_two_hours() {
        let mut host = team(NOW);
        host.clock.utc_offset_min = 12 * 60 + 30;
        host.tells_last = true;
        host.budget = Some(limits::MAX_OWN_READS as usize);
        in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        // The answer comes in its thread: the chat's newest message stays as it was.
        let mut answer = said("c1", 10, "Вера", "Таблица моя");
        answer.thread = Some(host.messages[0].ts);
        host.messages[0].replies = 1;
        host.messages.push(answer);
        host.next_run();
        host.clock.ts = NOW + EVERY;
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(!host.asked.iter().any(|a| a == "history c1"), "{:?}", host.asked);
        assert!(posts(&out).is_empty(), "{out:?}");
        host.next_run();
        host.clock.ts = NOW + 2 * HOUR + EVERY;
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(
            posts(&out)
                .iter()
                .any(|t| t.starts_with("Ответили:\n• dev: «Кто владелец таблицы payments?»")),
            "{out:?} {:?}",
            host.asked
        );
    }

    #[test]
    fn at_night_and_switched_off_it_looks_and_keeps_the_list_but_does_not_remind() {
        // 02:30 in Moscow: the question of five hours is looked at, but not reminded of.
        let mut host = team(NOW);
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(posts(&out).is_empty() && !host.asked.is_empty(), "{out:?}");
        assert!(list_of(&out).contains("Кто владелец таблицы payments?"), "{out:?}");
        assert!(matches!(out.last(), Some(Effect::Wake { tag, at }) if tag == CHECK && *at == NOW + EVERY));
        // In the morning it is.
        host.next_run();
        host.clock.ts = NOW + 7 * HOUR;
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(
            posts(&out).iter().any(|t| t.starts_with("Ждут ответа больше 4 часов")),
            "{out:?}"
        );
        // Reminders off: the list is kept, nothing is reminded of.
        let mut off = team(NOW);
        off.clock.utc_offset_min = 12 * 60 + 30;
        off.settings.insert(REMIND.into(), false);
        let out = in_lang(Lang::Ru, || wake(&mut off, CHECK).unwrap());
        assert!(posts(&out).is_empty(), "{out:?}");
        assert!(list_of(&out).contains("Кто владелец таблицы payments?"), "{out:?}");
        // Without a clock (an older Mostik) there are no looks of its own.
        host.clock = Clock::default();
        assert_eq!(
            wake(&mut host, START).unwrap(),
            vec![Effect::Unwake { tag: CHECK.into() }]
        );
    }

    #[test]
    fn the_start_looks_at_once() {
        let mut host = team(NOW);
        let out = in_lang(Lang::Ru, || wake(&mut host, START).unwrap());
        assert!(host.asked.contains(&"history c1".to_owned()), "{:?}", host.asked);
        assert!(list_of(&out).starts_with("Без ответа за 7 дней: 2"), "{out:?}");
    }

    #[test]
    fn a_busy_chat_is_read_deeper_by_a_look_of_its_own() {
        let mut host = team(NOW);
        host.clock.utc_offset_min = 12 * 60 + 30;
        host.tells_last = true;
        host.budget = Some(limits::MAX_OWN_READS as usize);
        // A question three days old under 120 messages of others.
        host.messages.push(MessageView {
            mine: true,
            ..said("c2", 3 * 24 * 60, "Я", "Кто подпишет акт?")
        });
        for i in 0..120 {
            host.messages.push(said("c2", 2 * 24 * 60 - i * 10, "Вера", "Новости"));
        }
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(!list_of(&out).contains("Кто подпишет акт?"), "{out:?}");
        assert!(list_of(&out).contains("Просматриваю чаты: 1 из 2"), "{out:?}");
        assert_eq!(Index::load(&mut host).deeper, ["c2"]);
        assert!(matches!(out.last(), Some(Effect::Wake { at, .. }) if *at == NOW + SCANNING));
        // The next look reads it alone, back to the period's start.
        host.next_run();
        host.clock.ts = NOW + SCANNING;
        let out = in_lang(Lang::Ru, || wake(&mut host, CHECK).unwrap());
        assert!(host.asked.iter().all(|a| a.ends_with("c2")), "{:?}", host.asked);
        assert!(list_of(&out).contains("Кто подпишет акт?"), "{out:?}");
        assert!(!list_of(&out).contains("Просматриваю"), "{out:?}");
        assert!(Index::load(&mut host).deeper.is_empty());
        assert!(matches!(out.last(), Some(Effect::Wake { at, .. }) if *at == NOW + SCANNING + EVERY));
    }
}
