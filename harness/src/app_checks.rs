//! The app's checks of a draft's text beyond the sandbox's (`checked_effects`), copied from Mostik's
//! `app/src-tauri/src/backend/plugins.rs` at `b8075d2` (lines 5877-6055): a draft that fails them fails the command.

#![allow(dead_code)]

/// Why `text` is not to go out as the user's own words, beyond what the sandbox's crate checks
/// (`mostik_plugin_host::checked_effects`).
pub fn own_words_problem(text: &str) -> Option<String> {
    if hidden_markup(text) {
        return Some("markup that shows the same as other markup or nothing".into());
    }
    // `@<id>` shows as hex in the field and as a person's name in the feed, notifying them:
    // a plugin never learns IDs, so it has none to write.
    if !mostik_core::markup::mentioned_ids(text).is_empty() {
        return Some("a mention by ID".into());
    }
    if let Some(problem) = draft_links_problem(text) {
        return Some(format!("a link: {problem}"));
    }
    hidden_spacing(text).then(|| {
        "spaces that show next to nothing (two in a row, a tab, a space at a line's start) outside code".into()
    })
}

/// Whether a draft has markup that shows the same as other markup or none: its markers are hidden
/// in the field and the feed, so which of the ways is written could carry bits unseen. Bold,
/// italic, struck or underlined text of spaces only or with a space at its edge; two such pieces of
/// one kind next to each other (`**a****b**`), or bold or italic ones apart by spaces only
/// (`**a** **b**`, shown as `**a b**`); a code block not written as "```", a line break, the code,
/// a line break, "```" and a line break (or the end), at the start of a line.
fn hidden_markup(text: &str) -> bool {
    use mostik_core::markup::{EditSpan, Mark};
    let styled = |k: &Mark| matches!(k, Mark::Bold | Mark::Italic | Mark::Strike | Mark::Underline);
    let spans = mostik_core::markup::edit_spans(text);
    let mut at = 0;
    for (i, span) in spans.iter().enumerate() {
        let (len, hides) = match span {
            EditSpan::Plain(p) => {
                // Spaces only between two bold or two italic pieces.
                let between = matches!(
                    (i.checked_sub(1).map(|j| &spans[j]), spans.get(i + 1)),
                    (Some(EditSpan::Marked { kind: a, .. }), Some(EditSpan::Marked { kind: b, .. }))
                        if a == b && matches!(a, Mark::Bold | Mark::Italic)
                );
                (p.len(), between && p.chars().all(|c| c == ' ' || c == '\t'))
            }
            EditSpan::Marked {
                kind,
                open,
                inner,
                close,
            } => {
                let len = open.len() + inner.len() + close.len();
                let hides = if styled(kind) {
                    let next_same = matches!(spans.get(i + 1), Some(EditSpan::Marked { kind: k, .. }) if k == kind);
                    inner.trim().is_empty() || inner.trim() != *inner || next_same
                } else if *kind == Mark::CodeBlock {
                    let line_start = at == 0 || text[..at].ends_with('\n');
                    let end = at + len == text.len();
                    // Blank lines around a block go in the feed: how many there were could carry bits.
                    let blank_around = text[..at].ends_with("\n\n") || text[at + len..].starts_with('\n');
                    !line_start
                        || blank_around
                        || *open != "```\n"
                        || !(*close == "\n```\n" || (end && *close == "\n```"))
                } else {
                    false
                };
                (len, hides)
            }
        };
        if hides {
            return true;
        }
        at += len;
    }
    false
}

/// Whether a draft has, outside code, spacing that shows next to nothing: two spaces in a row, a
/// tab, a space at the start of a line. One space or two between words is a few pixels apart: the
/// choice could carry bits unseen. In code (monospaced) they show and stay.
fn hidden_spacing(text: &str) -> bool {
    let outside = outside_code(text);
    outside.contains("  ") || outside.contains('\t') || outside.lines().any(|l| l.starts_with(' '))
}

/// Why a link a draft shows (a bare `http(s)://` address, outside code) is not to go out: a site's
/// name written to pass for another (`аррӏе.com`), as for a link a plugin opens.
fn draft_links_problem(text: &str) -> Option<String> {
    // The whole word an address starts, outside code: another client or the browser may take it
    // past where this app ends a link (`"`, `<`, `>`), so no `@`, `\` or `%` up to its path.
    let cut = outside_code(text).split_whitespace().any(|word| {
        let lower = word.to_ascii_lowercase();
        ["http://", "https://"].iter().any(|scheme| {
            lower.find(scheme).is_some_and(|at| {
                let rest = &word[at + scheme.len()..];
                rest.split(['/', '?', '#'])
                    .next()
                    .unwrap_or(rest)
                    .contains(['@', '\\', '%'])
            })
        })
    });
    if cut {
        return Some("a link whose site is not the one it starts with".into());
    }
    use mostik_core::markup::{EditSpan, Mark};
    mostik_core::markup::edit_spans(text)
        .iter()
        .find_map(|span| match span {
            EditSpan::Marked {
                kind: Mark::Url, inner, ..
            } => mostik_plugin_host::draft_link_problem(inner),
            EditSpan::Marked {
                kind: Mark::Bold | Mark::Italic | Mark::Strike | Mark::Underline,
                inner,
                ..
            } if inner.len() < text.len() => draft_links_problem(inner),
            // Outside links and code: no `://` the message would not show as a link (another
            // client may), nor a site's name without one written to pass for another.
            EditSpan::Plain(plain) => {
                if plain.contains("://") {
                    return Some("an address the message would not show as a link".into());
                }
                // Each run of what a site's name is made of (letters with their marks, digits, `.`
                // and `-`): what stands around it (`Сайт:`, `,`, a port, the name before an `@`) is
                // no part of it.
                plain
                    .split(|c: char| !(c.is_alphanumeric() || mostik_plugin_api::combining(c) || c == '.' || c == '-'))
                    .find_map(bare_site_problem)
            }
            _ => None,
        })
}

/// Why a word that reads as a site's name with no `http(s)://` (`аррӏе.com/login`) is not to go
/// out: its name passes for another. Only a word with a letter outside ASCII and a Latin top level:
/// Russian text with dots (`т.е.`) is no address.
fn bare_site_problem(name: &str) -> Option<String> {
    let host = name.trim_matches(['.', '-']);
    let top = host.rsplit('.').next().unwrap_or_default();
    let latin_top = top.len() >= 2 && top.chars().all(|c| c.is_ascii_alphabetic());
    if !host.contains('.') || !latin_top || host.is_ascii() {
        return None;
    }
    mostik_plugin_host::draft_link_problem(&format!("https://{host}/"))
}

/// `text` with the code in it (inline, blocks, also inside bold and the like) as `x`: what is shown
/// in the proportional font. A code block shows on lines of its own: what follows it starts a new
/// line (a space there would be dropped, as at any line's start).
fn outside_code(text: &str) -> String {
    without_code(text, "x")
}

/// `text` with `sign` in place of the code in it.
fn without_code(text: &str, sign: &str) -> String {
    use mostik_core::markup::{EditSpan, Mark};
    mostik_core::markup::edit_spans(text)
        .iter()
        .map(|span| match span {
            EditSpan::Marked { kind: Mark::Code, .. } => sign.to_owned(),
            EditSpan::Marked {
                kind: Mark::CodeBlock,
                open,
                close,
                ..
            } => format!("\n{open}{sign}{close}\n"),
            // Styles hold text that may hold code; a link (bare or with a caption) is its own
            // text: read again, it would give the same link, forever. And only something shorter
            // is read again.
            EditSpan::Marked {
                kind: Mark::Bold | Mark::Italic | Mark::Strike | Mark::Underline,
                open,
                inner,
                close,
            } if inner.len() < text.len() => format!("{open}{}{close}", without_code(inner, sign)),
            EditSpan::Marked { open, inner, close, .. } => format!("{open}{inner}{close}"),
            EditSpan::Plain(p) => (*p).to_owned(),
        })
        .collect()
}
