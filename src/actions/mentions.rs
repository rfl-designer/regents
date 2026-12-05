/// The lowercase `Agent` names that `body` mentions with `@name`, in the order of the first mention, once each.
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
