use laravel::db;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// What a person writes after `@` to mention a `Member`: the name of the `User` in ASCII lowercase, without accents,
/// where every run of spaces and symbols becomes one `-`. "João Silva" → `joao-silva`. A name with no Latin letters
/// takes the local part of the e-mail the same way, and then `member-<id>`, so every `Member` has a handle.
pub fn handle_of(name: &str, email: &str, member_id: i64) -> String {
    let local_part = email.split('@').next().unwrap_or_default();

    [slug(name), slug(local_part)]
        .into_iter()
        .find(|handle| !handle.is_empty())
        .unwrap_or_else(|| format!("member-{member_id}"))
}

fn slug(text: &str) -> String {
    let plain: String = text
        .to_lowercase()
        .nfd()
        .filter(|character| !is_combining_mark(*character))
        .collect();

    plain
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// The lowercase names (of `Agent`s and handles of `Member`s) that `body` mentions with `@name`, in the order of the first mention, once each.
/// Fenced blocks (a line that starts with three backticks or three tildes) and inline code do not mention.
pub fn mentioned_names(body: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut fence: Option<&'static str> = None;

    for line in body.lines() {
        let marker = fence_marker(line);
        match fence {
            Some(open) => {
                if marker == Some(open) {
                    fence = None;
                }
                continue;
            }
            None if marker.is_some() => {
                fence = marker;
                continue;
            }
            None => {}
        }

        for name in outside_inline_code(line).flat_map(mentions_in) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }

    names
}

fn fence_marker(line: &str) -> Option<&'static str> {
    ["```", "~~~"].into_iter().find(|marker| line.starts_with(marker))
}

/// The pieces of the line between backtick pairs. A backtick without its pair is plain text.
fn outside_inline_code(line: &str) -> impl Iterator<Item = &str> {
    let pieces: Vec<&str> = line.split('`').collect();
    let last = pieces.len() - 1;

    pieces
        .into_iter()
        .enumerate()
        .filter(move |(index, _)| index % 2 == 0 || *index == last)
        .map(|(_, piece)| piece)
}

fn mentions_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut previous: Option<char> = None;

    for (start, character) in text.char_indices() {
        let starts_token = character == '@' && previous.is_none_or(|before| !before.is_alphanumeric() && before != '-');
        previous = Some(character);
        if !starts_token {
            continue;
        }

        let name: String = text[start + 1..]
            .chars()
            .take_while(|next| next.is_ascii_alphanumeric() || *next == '-')
            .collect();
        let name = name.trim_end_matches('-');
        if !name.is_empty() {
            found.push(name.to_ascii_lowercase());
        }
    }

    found
}

/// Records who `body` mentions in the `Message`, when it is published. Later edits leave it alone: it says who was told.
pub async fn record(message_id: i64, body: &str) -> laravel::Result<()> {
    let joined = mentioned_names(body).join(" ");
    db::query!("UPDATE messages SET mentions = string_to_array({joined}, ' ') WHERE id = {message_id}")
        .statement()
        .await?;

    Ok(())
}

/// Whether the `Message` mentioned `handle` when it was published.
pub async fn mentioned(message_id: i64, handle: &str) -> laravel::Result<bool> {
    Ok(
        db::query!("SELECT {handle} = ANY(mentions) FROM messages WHERE id = {message_id}")
            .scalar::<bool>()
            .await?
            .unwrap_or(false),
    )
}
