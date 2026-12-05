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
            "Ваши вопросы в чатах, на которые никто не ответил, списком в чате плагина в Мостике. Список \
             обновляется сам, пока Мостик открыт, нажимать ничего не нужно. Без ИИ: вопрос узнаётся по «?» и \
             словам, ответ по месту (тред, цитата, личный чат). Сообщение можно отметить или снять вручную. О \
             вопросах, которые ждут дольше 4 часов (срок можно увеличить в настройках), плагин напоминает днём. В \
             Телемост он ничего не отправляет.",
            "Your questions in chats that nobody answered, listed in the plugin's chat in Mostik. The list keeps \
             itself up to date while Mostik is open, with nothing to press. No AI: a question is told by «?» and \
             words, an answer by its place (thread, quote, direct chat). A message may be marked or dismissed by \
             hand. Of questions waiting over 4 hours (a longer wait may be picked in the settings) the plugin reminds \
             you in the daytime. It sends nothing to Telemost.",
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
        choices: vec![ChoiceDecl {
            id: PERIOD.into(),
            title: either("Период", "Period").into(),
            description: either(
                "За сколько дней искать ваши вопросы без ответа: в списке и в напоминаниях.",
                "How many days back to look for your questions without an answer: in the list and reminders.",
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
                "Сколько вопрос ждёт ответа до первого напоминания, потом напоминания раз в день. Только о вопросах \
                 за период.",
                "How long a question waits for an answer before the first reminder, then reminders once a day. Only \
                 of the questions of the period.",
            )
            .into(),
            values: DELAYS
                .map(|h| ValueDecl {
                    id: delay_id(h),
                    title: delay(h),
                })
                .into(),
            default: Some(delay_id(DELAYS[0])),
        }],
        settings: vec![
            SettingDecl {
                id: REMIND.into(),
                title: either("Напоминания", "Reminders").into(),
                description: either(
                    "С 9 до 19 писать в чате плагина, с уведомлением, о вопросах, которые ждут ответа дольше, чем \
                     выбрано в «Напоминать через» (потом раз в день). Список обновляется и без напоминаний.",
                    "From 9 to 19 write in the plugin's chat, with a notification, of the questions waiting for an \
                     answer longer than picked in «Remind after» (then once a day). The list keeps itself up to date \
                     without them too.",
                )
                .into(),
                default: true,
            },
            SettingDecl {
                id: MENU.into(),
                title: either("Пункты в меню сообщений", "Items in the message menu").into(),
                description: either(
                    "«Жду ответа» и «Больше не жду» в меню каждого сообщения. Без них вопросы снимает кнопка «не жду» \
                     в чате плагина.",
                    "«Wait for an answer» and «Stop waiting» in every message's menu. Without them the «stop waiting» \
                     button in the plugin's chat lets a question go.",
                )
                .into(),
                default: true,
            },
            SettingDecl {
                id: REQUESTS.into(),
                title: either("Учитывать просьбы", "Count requests").into(),
                description: either(
                    "«Посмотри», «пришли», «can you» в личных чатах и с упоминанием, а не только вопросы.",
                    "«Have a look», «send», «can you» in direct chats and with a mention, not only questions.",
                )
                .into(),
                default: true,
            },
            SettingDecl {
                id: REACTIONS.into(),
                title: either("Реакция это ответ", "A reaction is an answer").into(),
                description: either(
                    "Вопрос с реакцией считается отвеченным. Иначе он в списке «Только реакции».",
                    "A question with a reaction counts as answered. Otherwise it is under «Only reactions».",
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
