//! Os valores de `AgentSecret` de um `Run`, trocados por `***` antes de qualquer texto sair do daemon.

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
        }
        values.sort_by_key(|value| Reverse(value.len()));
        values.dedup();
        Self { secrets: values }
    }

    pub fn text(&self, text: &str) -> String {
        self.secrets
            .iter()
            .fold(text.to_owned(), |text, secret| text.replace(secret.as_str(), MASK))
    }

    /// Quantos bytes do início de `text` já podem sair: o resto pode começar um valor que ainda não chegou inteiro.
    pub fn settled(&self, text: &str) -> usize {
        let longest = self.secrets.first().map_or(0, String::len);
        text.char_indices()
            .map(|(at, _)| at)
            .filter(|&at| text.len() - at < longest)
            .find(|&at| {
                self.secrets
                    .iter()
                    .any(|secret| secret.len() > text.len() - at && secret.starts_with(&text[at..]))
            })
            .unwrap_or(text.len())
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
    fn settled_holds_back_only_a_prefix_of_a_value_that_is_still_arriving() {
        let redaction = one(TOKEN);

        assert_eq!(redaction.settled("ok demo-tok-AM"), 3);
        assert_eq!(redaction.settled("ok"), 2);
        assert_eq!(redaction.settled("ok *** fim"), 10);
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
