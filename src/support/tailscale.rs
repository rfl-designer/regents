//! The identity that `tailscale serve` puts on a request. `serve` removes these headers from what the client sent, so they
//! are only true when nothing but `serve` reaches the server: the compose file says so with `TAILSCALE_SERVE=true`.

use laravel::http::Request;

use crate::config::services::Tailscale;

/// The Tailscale login that the person connected with; `None` outside `serve`, and for a node with tags.
pub fn login_of(request: &Request) -> Option<String> {
    if !laravel::config().section::<Tailscale>().serve {
        return None;
    }

    request
        .header("tailscale-user-login")
        .map(decoded)
        .filter(|login| !login.is_empty())
}

/// The request came from the public internet through Funnel: `serve` adds this header, and the client can neither forge
/// nor remove it.
pub fn via_funnel(request: &Request) -> bool {
    request.headers().contains_key("tailscale-funnel-request")
}

/// Go writes a value outside ASCII as RFC 2047 "Q" words in UTF-8, one or more, with spaces between them.
fn decoded(value: &str) -> String {
    let mut bytes = Vec::new();
    for word in value.split(' ') {
        let encoded = word
            .strip_prefix("=?")
            .and_then(|word| word.strip_suffix("?="))
            .and_then(|word| word.split_once('?'))
            .filter(|(charset, _)| charset.eq_ignore_ascii_case("utf-8"))
            .and_then(|(_, word)| word.strip_prefix("q?").or_else(|| word.strip_prefix("Q?")));
        let Some(encoded) = encoded else {
            return value.trim().to_owned();
        };
        let mut rest = encoded.as_bytes();
        while let [first, tail @ ..] = rest {
            let hex = match (first, tail) {
                (b'=', [high, low, ..]) => std::str::from_utf8(&[*high, *low])
                    .ok()
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok()),
                _ => None,
            };
            rest = match hex {
                Some(_) => &tail[2..],
                None => tail,
            };
            bytes.push(hex.unwrap_or(if *first == b'_' { b' ' } else { *first }));
        }
    }

    String::from_utf8_lossy(&bytes).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::decoded;

    #[test]
    fn a_login_outside_ascii_is_read_from_its_encoded_words() {
        assert_eq!(decoded("ana@example.com"), "ana@example.com");
        assert_eq!(decoded("=?utf-8?q?jo=C3=A3o@example.com?="), "joão@example.com");
        assert_eq!(decoded("=?utf-8?q?Jo=C3=A3o_?= =?utf-8?q?Silva?="), "João Silva");
        assert_eq!(decoded("=?utf-8?q?ana=?="), "ana=");
    }
}
