//! The manifest: what the user sees before installing the plugin and in its section of Preferences.

use mostik_plugin_api::{ActionDecl, ChoiceDecl, Manifest, Permission, SettingDecl, ValueDecl, guest};

use crate::actions::{MENU, STOP, WAIT};
use crate::lang::either;
use crate::remind::REMIND;
use crate::scan::{REACTIONS, REQUESTS};
use crate::time::{DAYS, DELAY, DELAYS, PERIOD, PERIODS, days, delay, delay_id, period_id};

/// The plugin's name: what it shows is who has not answered.
pub fn name() -> &'static str {
    either("Кто мне не ответил", "Who hasn't answered me")
}

pub fn manifest() -> Manifest {
    Manifest {
        id: "chats.unanswered".into(),
        name: name().into(),
        version: env!("CARGO_PKG_VERSION").into(),
        description: either(
            "Ваши вопросы в чатах, на которые никто не ответил. Без ИИ, в Телемост ничего не отправляется.",
            "Your questions in chats that nobody answered. No AI, nothing is sent to Telemost.",
        )
        .into(),
        permissions: vec![
            Permission::MessageActions,
            Permission::Notices,
            Permission::Storage,
            Permission::ReadChats,
            Permission::Chat,
            Permission::Wake,
        ],
        message_actions: vec![
            ActionDecl {
                id: WAIT.into(),
                title: either("Жду ответа", "Wait for an answer").into(),
                when: Some(MENU.into()),
            },
            ActionDecl {
                id: STOP.into(),
                title: either("Больше не жду", "Stop waiting").into(),
                when: Some(MENU.into()),
            },
        ],
        choices: vec![
            ChoiceDecl {
                id: PERIOD.into(),
                title: either("Период", "Period").into(),
                description: either(
                    "За сколько дней искать вопросы",
                    "How many days back to look for questions",
                )
                .into(),
                values: PERIODS
                    .map(|d| ValueDecl {
                        id: period_id(d),
                        title: days(d),
                    })
                    .into(),
                default: Some(period_id(DAYS)),
            },
            ChoiceDecl {
                id: DELAY.into(),
                title: either("Напоминать через", "Remind after").into(),
                description: either(
                    "Через сколько напомнить в первый раз, потом раз в день",
                    "How long until the first reminder, then once a day",
                )
                .into(),
                values: DELAYS
                    .map(|h| ValueDecl {
                        id: delay_id(h),
                        title: delay(h),
                    })
                    .into(),
                default: Some(delay_id(DELAYS[0])),
            },
        ],
        settings: vec![
            SettingDecl {
                id: REMIND.into(),
                title: either("Напоминания", "Reminders").into(),
                description: either("Отправлять уведомления с 9 до 19", "Send notifications from 9 to 19").into(),
                default: true,
            },
            SettingDecl {
                id: MENU.into(),
                title: either(
                    "Пункты в контекстном меню сообщений",
                    "Items in the message context menu",
                )
                .into(),
                description: either(
                    "Показывать «Жду ответа» и «Больше не жду»",
                    "Show «Wait for an answer» and «Stop waiting»",
                )
                .into(),
                default: true,
            },
            SettingDecl {
                id: REQUESTS.into(),
                title: either("Учитывать просьбы", "Count requests").into(),
                description: either(
                    "Считать вопросами «посмотри», «пришли» в личных чатах и с упоминанием",
                    "Count «have a look», «send» as questions in direct chats and with a mention",
                )
                .into(),
                default: true,
            },
            SettingDecl {
                id: REACTIONS.into(),
                title: either("Реакция это ответ", "A reaction is an answer").into(),
                description: either(
                    "Считать вопрос с реакцией отвеченным",
                    "Count a question with a reaction as answered",
                )
                .into(),
                default: false,
            },
        ],
        icon: Some(guest::icon(include_bytes!("../icon.png"))),
        publisher: publisher().map(Into::into),
        ..Manifest::default()
    }
}

/// The publisher's key, the second line of `minisign.pub`: Mostik installs the module only with its signature by
/// this key, `mostik_plugin_unanswered.wasm.minisig`, which CI makes for every release. None in a build with the
/// feature `unsigned`, which installs with no signature.
fn publisher() -> Option<&'static str> {
    if cfg!(feature = "unsigned") {
        return None;
    }
    include_str!("../minisign.pub").lines().nth(1).map(str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mostik_plugin_api::{Lang, guest::in_lang};

    #[test]
    fn the_manifest_is_valid_in_both_languages() {
        for lang in [Lang::Ru, Lang::En] {
            let m = in_lang(lang, manifest);
            assert_eq!(m.validate(), Ok(()), "{lang:?}");
        }
        let [ru, en] = Lang::ALL.map(|lang| in_lang(lang, manifest));
        assert!(ru.same_but_texts(&en) && en.same_but_texts(&ru));
        // validate() takes the publisher only as a minisign key.
        assert_eq!(en.publisher.is_some(), !cfg!(feature = "unsigned"));
    }

    #[test]
    fn reminders_wait_4_hours_until_a_longer_wait_is_picked() {
        let m = in_lang(Lang::Ru, manifest);
        let delay = m.choices.iter().find(|c| c.id == DELAY).expect("the choice");
        assert_eq!(delay.first(), Some("h4"));
        let titles: Vec<&str> = delay.values.iter().map(|v| v.title.as_str()).collect();
        assert_eq!(titles, ["4 часа", "8 часов", "1 день", "2 дня", "3 дня"]);
    }

    #[test]
    fn the_menu_items_go_with_their_switch() {
        let m = in_lang(Lang::Ru, manifest);
        assert!(m.commands.is_empty() && !m.has(Permission::Commands));
        assert!(m.message_actions.iter().all(|a| a.when.as_deref() == Some(MENU)));
        let menu = m.settings.iter().find(|s| s.id == MENU).expect("the switch");
        // On until the user turns it off: the items are there as before.
        assert!(menu.default);
        let on = |set: bool| {
            mostik_plugin_api::switched_on(Some(MENU), &std::collections::BTreeMap::from([(MENU.to_owned(), set)]))
        };
        assert!(on(true) && !on(false));
    }
}
