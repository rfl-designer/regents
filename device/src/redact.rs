//! Os valores de `AgentSecret` de um `Run`, trocados por `***` antes de qualquer texto sair do daemon.

use crate::adapter::MESSAGE_LIMIT;
use crate::claude::{CUT_END, CUT_START};
use regents_protocol::run::RunEvent;
use serde_json::Value;
use std::cmp::Reverse;

/// Um valor mais curto casaria com texto comum: ele fica sem troca, e o aviso leva só o nome.
const MIN_CHARS: usize = 8;
const MASK: &str = "***";

#[derive(Clone, Default)]
pub struct Redaction {
    /// Do maior para o menor, para que um valor que contém outro saia inteiro.
    secrets: Vec<String>,
}

impl Redaction {
    pub fn new<'a>(secrets: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut values = Vec::new();
        for (name, value) in secrets {
            if value.chars().count() < MIN_CHARS {
                tracing::warn!("o AgentSecret `{name}` tem menos de {MIN_CHARS} caracteres: o valor não é trocado");
                continue;
            }
            values.push(value.to_owned());
            // O `stderr` chega linha a linha, e uma CLI pode mostrar só uma linha da chave.
            let lines = value.lines().map(str::trim);
            values.extend(
                lines
                    .filter(|line| line.chars().count() >= MIN_CHARS)
                    .map(str::to_owned),
            );
        }
        values.sort_by_key(|value| (Reverse(value.len()), value.clone()));
        values.dedup();
        Self { secrets: values }
    }

    pub fn text(&self, text: &str) -> String {
        let masked = self
            .secrets
            .iter()
            .fold(text.to_owned(), |text, secret| text.replace(secret.as_str(), MASK));
        if text.chars().count() == MESSAGE_LIMIT {
            return self.before_cut(&masked);
        }
        let Some((head, rest)) = masked.split_once(CUT_START) else {
            return masked;
        };
        let Some((bytes, tail)) = rest.split_once(CUT_END) else {
            return masked;
        };
        format!(
            "{}{CUT_START}{bytes}{CUT_END}{}",
            self.before_cut(head),
            self.after_cut(tail)
        )
    }

    /// O que já pode sair de `text`, trocado, e o começo de um valor que ainda não chegou inteiro.
    pub fn stream<'a>(&self, text: &'a str) -> (String, &'a str) {
        let mut ready = String::new();
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            if self
                .secrets
                .iter()
                .any(|secret| secret.len() > rest.len() && secret.starts_with(rest))
            {
                break;
            }
            let secret = self.secrets.iter().find(|secret| rest.starts_with(secret.as_str()));
            match secret {
                Some(_) => ready.push_str(MASK),
                None => ready.push(first),
            }
            rest = &rest[secret.map_or(first.len_utf8(), String::len)..];
        }
        (ready, rest)
    }

    /// Um corte no meio de um valor deixa só o começo dele no fim de `text`. Menos de 8 caracteres ficam.
    pub fn before_cut(&self, text: &str) -> String {
        text.char_indices()
            .map(|(at, _)| at)
            .take_while(|&at| text[at..].chars().nth(MIN_CHARS - 1).is_some())
            .find(|&at| self.secrets.iter().any(|secret| secret.starts_with(&text[at..])))
            .map_or_else(|| text.to_owned(), |at| format!("{}{MASK}", &text[..at]))
    }

    /// Um corte no meio de um valor deixa só o fim dele no começo de `text`.
    fn after_cut(&self, text: &str) -> String {
        let longest = self.secrets.first().map_or(0, String::len);
        text.char_indices()
            .map(|(at, _)| at)
            .skip(MIN_CHARS)
            .take_while(|&at| at < longest)
            .filter(|&at| self.secrets.iter().any(|secret| secret.ends_with(&text[..at])))
            .last()
            .map_or_else(|| text.to_owned(), |at| format!("{MASK}{}", &text[at..]))
    }

    pub fn event(&self, event: RunEvent) -> RunEvent {
        if self.secrets.is_empty() {
            return event;
        }
        let mut value = serde_json::to_value(&event).expect("um evento do protocolo vira JSON");
        self.mask(&mut value);
        serde_json::from_value(value).expect("o evento trocado continua sendo um evento")
    }

    pub fn value(&self, mut value: Value) -> Value {
        self.mask(&mut value);
        value
    }

    fn mask(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.text(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.mask(item)),
            Value::Object(fields) => fields.values_mut().for_each(|field| self.mask(field)),
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Redaction;
    use crate::adapter::cut_message;
    use crate::claude::{OUTPUT_LIMIT, cut_output};
    use regents_protocol::run::{FinishResult, RunEvent, Tokens};

    const TOKEN: &str = "demo-tok-AMORA-93";

    fn one(value: &str) -> Redaction {
        Redaction::new([("VAULT_TOKEN", value)])
    }

    #[test]
    fn every_occurrence_is_masked_and_a_longer_value_goes_first() {
        let redaction = Redaction::new([("A", "token-AAAA-1"), ("B", "token-AAAA-12345")]);

        assert_eq!(
            redaction.text("x token-AAAA-12345 y token-AAAA-1 z token-AAAA-12345"),
            "x *** y *** z ***"
        );
    }

    #[test]
    fn a_value_shorter_than_8_characters_is_not_masked() {
        assert_eq!(one("1234").text("pin 1234 recusado"), "pin 1234 recusado");
    }

    #[test]
    fn a_stream_holds_back_only_the_start_of_a_value_that_is_still_arriving() {
        let redaction = one(TOKEN);

        assert_eq!(redaction.stream("ok demo-tok-AM"), ("ok ".to_owned(), "demo-tok-AM"));
        assert_eq!(redaction.stream("ok"), ("ok".to_owned(), ""));
        assert_eq!(
            redaction.stream("ok demo-tok-AMORA-93 fim"),
            ("ok *** fim".to_owned(), "")
        );
    }

    #[test]
    fn a_stream_waits_for_the_longer_value_when_a_shorter_one_starts_it() {
        let redaction = Redaction::new([("A", "token-AAAA-1"), ("B", "token-AAAA-12345")]);

        assert_eq!(redaction.stream("x token-AAAA-1"), ("x ".to_owned(), "token-AAAA-1"));
        assert_eq!(redaction.stream("token-AAAA-1 y"), ("*** y".to_owned(), ""));
    }

    #[test]
    fn the_piece_of_a_value_that_never_arrived_whole_is_masked_from_8_characters() {
        let redaction = one(TOKEN);

        assert_eq!(redaction.before_cut("demo-tok-AM"), "***");
        assert_eq!(redaction.before_cut("demo"), "demo");
    }

    #[test]
    fn each_line_of_a_value_with_many_lines_is_masked() {
        let redaction = one("-----BEGIN KEY-----\nAMORA93AMORA93\n-----END KEY-----\n");

        assert_eq!(redaction.text("chave AMORA93AMORA93 recusada"), "chave *** recusada");
        assert_eq!(
            redaction.text("a -----BEGIN KEY-----\nAMORA93AMORA93\n-----END KEY-----"),
            "a ***\n***\n***"
        );
        assert_eq!(one("demo-tok-AMORA-93\n").text(TOKEN), "***");
    }

    #[test]
    fn a_value_broken_by_the_cut_of_an_error_is_masked() {
        let error = cut_message(&format!("{}{TOKEN}", "x".repeat(489)));

        assert!(error.ends_with("demo-tok-AM"));
        assert_eq!(one(TOKEN).text(&error), format!("{}***", "x".repeat(489)));
    }

    #[test]
    fn a_value_broken_by_the_cut_of_a_tool_output_is_masked_on_both_sides() {
        let half = OUTPUT_LIMIT / 2;
        let output = cut_output(&format!(
            "{}{TOKEN}{}{TOKEN}{}",
            "a".repeat(half - 10),
            "b".repeat(500),
            "c".repeat(half - 10)
        ));
        assert!(output.contains("demo-tok-A\n[…") && output.contains("…]\nk-AMORA-93"));

        let masked = one(TOKEN).text(&output);
        assert!(
            masked.contains("a***\n[…") && masked.contains("…]\n***c"),
            "{}",
            &masked[half - 20..half + 60]
        );
    }

    #[test]
    fn an_event_masks_every_text_field_and_keeps_the_rest() {
        let event = RunEvent::Finished {
            result: FinishResult::Failed,
            exit_code: Some(1),
            error: Some(format!("token {TOKEN} vencido")),
            tokens: Tokens {
                input: 1,
                cache_write: 2,
                cache_read: 3,
                output: 4,
            },
            stderr: Some(format!("apiKeyHelper: {TOKEN}")),
        };

        let RunEvent::Finished {
            error,
            stderr,
            exit_code,
            tokens,
            ..
        } = one(TOKEN).event(event)
        else {
            panic!("esperava finished")
        };
        assert_eq!(error.as_deref(), Some("token *** vencido"));
        assert_eq!(stderr.as_deref(), Some("apiKeyHelper: ***"));
        assert_eq!(exit_code, Some(1));
        assert_eq!(tokens.output, 4);
    }
}
