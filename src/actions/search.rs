//! The search of `Message`s (ADR 0010): PostgreSQL full-text over the text and the file names, for a `Member` (ask 7)
//! and for an `Agent` (ask 9), each inside what it reads. One query, two scopes.

use std::collections::HashMap;

use laravel::db;
use laravel::model::Relation as _;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::actions::maestro_reach::MaestroReach;
use crate::actions::mentions::handle_of;
use crate::actions::wiki;
use crate::models::{Agent, Attachment, Channel, Member, Message, Routine};

/// The results of a page.
pub const PAGE: i64 = 50;
/// The last page a search reaches: past it the offset would overflow.
pub const MAX_PAGE: i64 = 10_000;
/// The most letters of the text of a result.
const SNIPPET: usize = 200;
/// How much text comes before the first word found.
const LEAD: usize = 40;

/// What a search asks for: the words and the filters `in:`, `from:`, `after:` and `before:`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub place: Option<Place>,
    pub from: Option<Who>,
    /// `YYYY-MM-DD`, the day itself included.
    pub after: Option<String>,
    /// `YYYY-MM-DD`, the day itself included.
    pub before: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// The name of a `Channel`, lowercase and without `#`.
    Named(String),
    /// The conversation the person is looking at (`in:aqui`, or `in:here` for an `Agent`).
    Here,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    /// The reader itself (`from:me`).
    Me,
    /// The handle of a `Member` or the name of an `Agent`, lowercase.
    Handle(String),
}

impl Query {
    /// Takes `in:`, `from:`, `after:` and `before:` out of `input`; the rest is the text. A filter that repeats keeps
    /// its first value. A filter with no value or a date that does not exist stays in the text.
    pub fn parse(input: &str) -> Self {
        let mut query = Self::default();
        let mut text = Vec::new();
        for token in tokens(input) {
            if !query.take(&token) {
                text.push(token);
            }
        }
        query.text = text.join(" ");

        query
    }

    fn take(&mut self, token: &str) -> bool {
        let Some((key, value)) = token.split_once(':') else {
            return false;
        };
        let name = value.trim_start_matches('#').to_lowercase();
        match key.to_lowercase().as_str() {
            "in" if !name.is_empty() => {
                let place = if matches!(name.as_str(), "aqui" | "here") {
                    Place::Here
                } else {
                    Place::Named(name)
                };
                self.place.get_or_insert(place);
            }
            "from" if !value.is_empty() => {
                let who = match value.trim_start_matches('@').to_lowercase().as_str() {
                    "me" | "eu" => Who::Me,
                    handle => Who::Handle(handle.to_owned()),
                };
                self.from.get_or_insert(who);
            }
            "after" => match date(value) {
                Some(day) => {
                    self.after.get_or_insert(day);
                }
                None => return false,
            },
            "before" => match date(value) {
                Some(day) => {
                    self.before.get_or_insert(day);
                }
                None => return false,
            },
            _ => return false,
        }

        true
    }

    fn filtered(&self) -> bool {
        self.place.is_some() || self.from.is_some() || self.after.is_some() || self.before.is_some()
    }
}

/// The words of `input` apart from spaces, except inside quotes.
fn tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for character in input.chars() {
        match character {
            '"' => {
                quoted = !quoted;
                current.push(character);
            }
            _ if character.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(character),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }

    tokens
}

/// `YYYY-MM-DD` of a day that exists.
pub(crate) fn date(value: &str) -> Option<String> {
    let mut parts = value.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    let (year, month, day): (u32, u32, u32) = (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };

    (1..=last)
        .contains(&day)
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}

/// Who searches, and with it what the search reads.
#[derive(Clone, Copy)]
pub enum Reader<'a> {
    /// The public `Channel`s of the `Workspace`, the private ones the `Member` is in and its `DirectMessage`s, with all
    /// their `Thread`s.
    Member(&'a Member),
    /// Only the conversations where the `Agent` is (ADR 0008).
    Agent(&'a Agent),
    /// The `read` conversations of a `Run` of the `Maestro` (Spec 4.3).
    Reach(&'a MaestroReach),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// The root conversation `in:aqui` means.
    pub here: Option<i64>,
    pub relevance: bool,
    /// From 1.
    pub page: i64,
}

/// A piece of text, with whether a word of the search is in it. The page shows a `hit` in `<mark>`: it never reads the
/// text as HTML.
#[derive(Clone, Debug, Serialize)]
pub struct Part {
    pub text: String,
    pub hit: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Snippet {
    pub parts: Vec<Part>,
    /// The text goes on before the first part.
    pub before: bool,
    /// The text goes on after the last part.
    pub after: bool,
}

impl Snippet {
    pub fn plain(&self) -> String {
        let text: String = self.parts.iter().map(|part| part.text.as_str()).collect();

        format!(
            "{}{text}{}",
            if self.before { "…" } else { "" },
            if self.after { "…" } else { "" }
        )
    }
}

pub struct File {
    pub attachment: Attachment,
    pub name: Vec<Part>,
}

pub struct Hit {
    pub message: Message,
    pub conversation: Channel,
    pub root: Channel,
    pub snippet: Snippet,
    pub files: Vec<File>,
}

pub struct Found {
    pub hits: Vec<Hit>,
    pub has_more: bool,
}

pub async fn search(reader: Reader<'_>, query: &Query, options: Options) -> laravel::Result<Found> {
    let nothing = || Found {
        hits: Vec::new(),
        has_more: false,
    };
    let (workspace_id, member_id, agent_id, me) = match reader {
        Reader::Member(member) => (member.workspace_id, member.id, 0, 0),
        Reader::Agent(agent) => (agent.workspace_id, 0, agent.id, agent.id),
        Reader::Reach(reach) => (reach.workspace_id, 0, 0, reach.agent_id),
    };
    // Each list has a 0, so it is never empty.
    let (reach, mut reach_ids) = match reader {
        Reader::Reach(reach) => (1_i64, reach.read.clone()),
        _ => (0, Vec::new()),
    };
    reach_ids.push(0);
    let text = query.text.replace('\0', "");
    let (words, terms) = match text.trim().is_empty() {
        true => (String::new(), Vec::new()),
        false => {
            let parsed = parse(&text).await?;
            let mut words = wiki::search_query(&parsed, false);
            if words.is_empty() {
                return Ok(nothing());
            }
            let mut terms = lexemes(&parsed);
            // The parser reads "print-2026" as "print" and "-2026": the name also matches by its pieces.
            let pieces = name_pieces(&text);
            if pieces != text {
                let parsed = parse(&pieces).await?;
                let split = wiki::search_query(&parsed, false);
                if !split.is_empty() {
                    words = format!("({words}) | ({split})");
                    terms.extend(lexemes(&parsed));
                }
            }

            (words, terms)
        }
    };
    if words.is_empty() && !query.filtered() {
        return Ok(nothing());
    }

    let (in_name, in_id) = match &query.place {
        None => (String::new(), 0),
        Some(Place::Named(name)) => (name.clone(), 0),
        Some(Place::Here) => match options.here {
            Some(id) => (String::new(), id),
            None => return Ok(nothing()),
        },
    };
    let from_any = i64::from(query.from.is_some());
    let (from_members, from_agents) = authors(workspace_id, member_id, me, query.from.as_ref()).await?;
    let (after, before) = (
        query.after.clone().unwrap_or_default(),
        query.before.clone().unwrap_or_default(),
    );
    let relevance = i64::from(options.relevance);
    let limit = PAGE + 1;
    let offset = (options.page.clamp(1, MAX_PAGE) - 1) * PAGE;

    let mut ids: Vec<i64> = db::query!(
        "SELECT m.id
         FROM messages m
         JOIN channels c ON c.id = m.channel_id
         JOIN channels r ON r.id = coalesce(c.root_channel_id, c.id)
         JOIN workspaces ws ON ws.id = r.workspace_id,
              (SELECT CAST({words} AS tsquery) AS q) w
         WHERE r.workspace_id = {workspace_id}
           AND m.deleted_at IS NULL
           AND (({member_id} <> 0 AND ((r.kind = 'channel' AND r.visibility = 'public')
                                       OR EXISTS (SELECT 1 FROM channel_participants p
                                                  WHERE p.channel_id = r.id AND p.member_id = {member_id})))
                OR ({agent_id} <> 0 AND (r.direct_agent_id = {agent_id}
                                         OR EXISTS (SELECT 1 FROM agent_channel_participants a
                                                    WHERE a.channel_id = r.id AND a.agent_id = {agent_id})))
                OR ({reach} = 1 AND r.id IN ({...reach_ids})))
           AND ({words} = '' OR m.search @@ w.q)
           AND ({in_name} = '' OR (r.kind = 'channel' AND lower(r.name) = {in_name}))
           AND ({in_id} = 0 OR r.id = {in_id})
           AND ({from_any} = 0 OR m.member_id IN ({...from_members}) OR m.agent_id IN ({...from_agents}))
           AND ({after} = '' OR CAST(m.created_at AT TIME ZONE 'UTC' AT TIME ZONE ws.timezone AS date) >= CAST({after} AS date))
           AND ({before} = '' OR CAST(m.created_at AT TIME ZONE 'UTC' AT TIME ZONE ws.timezone AS date) <= CAST({before} AS date))
         ORDER BY CASE WHEN {relevance} = 1 AND {words} <> '' THEN ts_rank(m.search, w.q) END DESC NULLS LAST,
                  m.created_at DESC, m.id DESC
         LIMIT {limit} OFFSET {offset}"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(id,)| id)
    .collect();
    let has_more = ids.len() as i64 > PAGE;
    ids.truncate(PAGE as usize);

    Ok(Found {
        hits: hits(&ids, &terms).await?,
        has_more,
    })
}

async fn parse(text: &str) -> laravel::Result<String> {
    Ok(
        db::query!("SELECT websearch_to_tsquery('simple', regents_unaccent({text}))::text")
            .scalar::<String>()
            .await?
            .unwrap_or_default(),
    )
}

/// `text` with the `-`, `_` and `.` between two letters or digits turned into spaces, as the search column splits a
/// file name.
fn name_pieces(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let joins = matches!(c, '-' | '_' | '.')
                && i > 0
                && chars[i - 1].is_alphanumeric()
                && chars.get(i + 1).is_some_and(|next| next.is_alphanumeric());
            if joins { ' ' } else { c }
        })
        .collect()
}

/// The `Member`s and `Agent`s of the `Workspace` that `from` names, each list with a 0 so it is never empty.
async fn authors(
    workspace_id: i64,
    member_id: i64,
    agent_id: i64,
    from: Option<&Who>,
) -> laravel::Result<(Vec<i64>, Vec<i64>)> {
    let (mut members, mut agents) = (Vec::new(), Vec::new());
    match from {
        None => {}
        Some(Who::Me) => {
            members.push(member_id);
            agents.push(agent_id);
        }
        Some(Who::Handle(handle)) => {
            let people = db::query!(
                "SELECT members.id, users.name, users.email FROM members
                 JOIN users ON users.id = members.user_id
                 WHERE members.workspace_id = {workspace_id}"
            )
            .select_as::<(i64, String, String)>()
            .await?;
            members.extend(
                people
                    .into_iter()
                    .filter(|(id, name, email)| {
                        // "ana" finds "ana-demo": the first name is how people say who wrote it.
                        let full = handle_of(name, email, *id);
                        full == *handle || full.starts_with(&format!("{handle}-"))
                    })
                    .map(|(id, ..)| id),
            );
            agents = db::query!("SELECT id FROM agents WHERE workspace_id = {workspace_id} AND lower(name) = {handle}")
                .select_as::<(i64,)>()
                .await?
                .into_iter()
                .map(|(id,)| id)
                .collect();
        }
    }
    members.push(0);
    agents.push(0);

    Ok((members, agents))
}

/// The `Message`s of `ids` with their conversations, files and snippet, in the order of `ids`.
async fn hits(ids: &[i64], terms: &[String]) -> laravel::Result<Vec<Hit>> {
    let mut messages: HashMap<i64, Message> = Message::query()
        .with((
            Message::member.with(Member::user),
            Message::agent,
            Message::routine.with(Routine::creator.with(Member::user)),
        ))
        .filter(Message::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|message| (message.id, message))
        .collect();
    let mut conversation_ids: Vec<i64> = messages.values().map(|message| message.channel_id).collect();
    let conversations: HashMap<i64, Channel> = Channel::query()
        .filter(Channel::id.is_in(&conversation_ids))
        .get()
        .await?
        .into_iter()
        .map(|channel| (channel.id, channel))
        .collect();
    conversation_ids = conversations
        .values()
        .filter_map(|channel| channel.root_channel_id)
        .collect();
    let roots: HashMap<i64, Channel> = Channel::query()
        .filter(Channel::id.is_in(&conversation_ids))
        .get()
        .await?
        .into_iter()
        .map(|channel| (channel.id, channel))
        .collect();
    let mut files: HashMap<i64, Vec<Attachment>> = HashMap::new();
    for attachment in Attachment::query()
        .filter(Attachment::message_id.is_in(ids))
        .order_by(Attachment::id)
        .get()
        .await?
    {
        files
            .entry(attachment.message_id.unwrap_or_default())
            .or_default()
            .push(attachment);
    }

    let mut hits = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(message) = messages.remove(id) else {
            continue;
        };
        let Some(conversation) = conversations.get(&message.channel_id) else {
            continue;
        };
        let root = conversation
            .root_channel_id
            .and_then(|root_id| roots.get(&root_id))
            .unwrap_or(conversation);
        hits.push(Hit {
            snippet: snippet(&message.body, terms),
            files: files
                .remove(id)
                .unwrap_or_default()
                .into_iter()
                .map(|attachment| File {
                    name: marked(&attachment.name, terms),
                    attachment,
                })
                .collect(),
            conversation: conversation.clone(),
            root: root.clone(),
            message,
        });
    }

    Ok(hits)
}

/// The words of a `tsquery` text (`'sem' & 'acento' & !'fora'`) that the text must hold.
fn lexemes(parsed: &str) -> Vec<String> {
    let mut lexemes = Vec::new();
    let mut chars = parsed.chars().peekable();
    let mut negated = false;
    while let Some(character) = chars.next() {
        match character {
            '!' => negated = true,
            '\'' => {
                let mut word = String::new();
                while let Some(next) = chars.next() {
                    if next == '\'' && chars.peek() != Some(&'\'') {
                        break;
                    }
                    if next == '\'' {
                        chars.next();
                    }
                    word.push(next);
                }
                if !negated {
                    lexemes.push(word);
                }
                negated = false;
            }
            _ => {}
        }
    }

    lexemes
}

/// Lowercase and without accents, as the index sees a word.
fn fold(word: &str) -> String {
    word.to_lowercase()
        .nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .collect()
}

/// Whether each letter of `text` is in a word that the search found. A word of 4 letters or more is found by its
/// beginning, as the index does.
fn found(text: &[char], terms: &[String]) -> Vec<bool> {
    let stems: Vec<(String, bool)> = terms
        .iter()
        .map(|term| match term.chars().count() < 4 {
            true => (term.clone(), true),
            false => (wiki::stem(term), false),
        })
        .collect();
    let mut flags = vec![false; text.len()];
    let mut start = 0;
    while start < text.len() {
        if !text[start].is_alphanumeric() {
            start += 1;
            continue;
        }
        let end = text[start..]
            .iter()
            .position(|letter| !letter.is_alphanumeric())
            .map_or(text.len(), |length| start + length);
        let word = fold(&text[start..end].iter().collect::<String>());
        if stems
            .iter()
            .any(|(stem, exact)| if *exact { word == *stem } else { word.starts_with(stem) })
        {
            flags[start..end].fill(true);
        }
        start = end;
    }

    flags
}

fn parts(text: &[char], flags: &[bool]) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for (letter, hit) in text.iter().zip(flags) {
        match parts.last_mut() {
            Some(last) if last.hit == *hit => last.text.push(*letter),
            _ => parts.push(Part {
                text: letter.to_string(),
                hit: *hit,
            }),
        }
    }

    parts
}

/// The whole of `text`, with the words found marked.
fn marked(text: &str, terms: &[String]) -> Vec<Part> {
    let text: Vec<char> = text.chars().collect();

    parts(&text, &found(&text, terms))
}

/// The text as the `Message` shows it: no `**`, `~~` or backticks, a link as its words, no heading `#`, quote `>` or
/// list marker at the start of a line, no rule line (`---`, `***`, `___`). A `#produto` stays.
pub(crate) fn readable(body: &str) -> String {
    let mut text = String::with_capacity(body.len());
    for line in body.lines() {
        let mut line = line.trim_start();
        while let Some(rest) = line.strip_prefix('>') {
            line = rest.trim_start();
        }
        let hashes = line.len() - line.trim_start_matches('#').len();
        if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
            line = line[hashes..].trim_start();
        }
        if is_rule(line) {
            continue;
        }
        if let Some(item) = ["- ", "* ", "+ "].iter().find_map(|marker| line.strip_prefix(marker)) {
            line = item.trim_start();
        }
        text.push_str(line);
        text.push('\n');
    }
    for mark in ["**", "~~", "`"] {
        text = text.replace(mark, "");
    }

    let mut plain = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after
            .find("](")
            .filter(|middle| !after[..*middle].contains(['[', '\n']))
            .and_then(|middle| Some((middle, middle + 2 + after[middle + 2..].find(')')?)));
        match link {
            Some((middle, close)) => {
                plain.push_str(&rest[..open]);
                plain.push_str(&after[..middle]);
                rest = &after[close + 1..];
            }
            None => {
                plain.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    plain.push_str(rest);

    plain
}

/// A line of three or more `-`, `*` or `_` alone, spaces allowed: a rule.
fn is_rule(line: &str) -> bool {
    let mut marks = line.chars().filter(|letter| !letter.is_whitespace());
    let first = marks.next();

    matches!(first, Some('-' | '*' | '_')) && marks.clone().count() >= 2 && marks.all(|letter| Some(letter) == first)
}

/// Up to [`SNIPPET`] letters of `body` around the first word found, with the words found marked.
fn snippet(body: &str, terms: &[String]) -> Snippet {
    let text: Vec<char> = readable(body)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .collect();
    let flags = found(&text, terms);
    let first = flags.iter().position(|hit| *hit).unwrap_or(0);
    let mut start = first.saturating_sub(LEAD);
    while start > 0 && text[start - 1] != ' ' {
        start -= 1;
    }
    let mut end = text.len().min(start + SNIPPET);
    if end < text.len()
        && let Some(space) = text[..end]
            .iter()
            .rposition(|letter| *letter == ' ')
            .filter(|space| *space > first)
    {
        end = space;
    }

    Snippet {
        parts: parts(&text[start..end], &flags[start..end]),
        before: start > 0,
        after: end < text.len(),
    }
}
