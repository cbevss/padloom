//! Signing in to the Ubisoft account that people send a friend request to when they claim a
//! profile. Padloom's maker does that once, on the Admin page.
//!
//! The email, the password and a two-step code go from here straight to Ubisoft and are kept
//! nowhere on this PC. What Ubisoft gives back for them goes to padloom.app, which reads the
//! account's friend requests with it from then on, whether or not this PC is on. Where the maker
//! wants the login saved, padloom.app gets the email and password too, to sign back in by itself
//! (worker/ubisoft.js).

use serde_json::{json, Value};

const SESSIONS: &str = "https://public-ubiservices.ubi.com/v3/profiles/sessions";
/// What Ubisoft gives is only good for the application id it was asked for with, so worker/ubisoft.js has the same.
const APP: &str = "4391c956-8943-48eb-8859-07b0778f47b9";

/// What Ubisoft wants next.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// A two-step code, to go with this ticket.
    Code(String),
    /// Nothing more: this is for padloom.app.
    Done(Value),
}

fn base64(bytes: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let n = part.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - part.len()));
        for i in 0..4 {
            out.push(if i <= part.len() { ALL[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// What an answer of Ubisoft's means. `code` is whether it was a two-step code that was sent.
fn read(status: u16, v: &Value, code: bool) -> Result<Next, &'static str> {
    match status {
        200 => {}
        401 if code => return Err("Ubisoft says that code isn't right, or it is too old. Get a new one and try again."),
        400 | 401 => return Err("Ubisoft says the email or the password is wrong."),
        403 | 409 => return Err("Ubisoft wants to make sure it's you. Sign in at ubisoft.com in your browser once, then try again here."),
        429 => return Err("Ubisoft says that was too many tries. Wait a while, then try again."),
        0 => return Err("Couldn't reach Ubisoft. Check the internet connection."),
        _ => return Err("Ubisoft couldn't sign you in right now. Try again later."),
    }
    let text = |k: &str| v[k].as_str().filter(|t| !t.is_empty());
    match (text("ticket"), text("sessionId"), text("twoFactorAuthenticationTicket")) {
        (Some(ticket), Some(session), _) => Ok(Next::Done(match text("rememberMeTicket") {
            Some(lasting) => json!({ "do": "ubisoft", "remember": lasting }),
            None => json!({ "do": "ubisoft", "ticket": ticket, "session": session }),
        })),
        (None, _, Some(ticket)) => Ok(Next::Code(ticket.into())),
        _ => Err("Ubisoft answered with something Padloom doesn't know."),
    }
}

fn ask(to: &str, authorization: &str, code: Option<&str>) -> Result<Next, &'static str> {
    let Ok(agent) = crate::tracker::site_agent() else { return read(0, &Value::Null, false) };
    let mut request = agent.post(to).set("authorization", authorization).set("ubi-appid", APP).set("ubi-requestedplatformtype", "uplay");
    if let Some(code) = code {
        request = request.set("ubi-2facode", code);
    }
    let (status, r) = match request.send_json(json!({ "rememberMe": true })) {
        Ok(r) | Err(ureq::Error::Status(_, r)) => (r.status(), r.into_json::<Value>().unwrap_or_default()),
        Err(_) => (0, Value::Null),
    };
    read(status, &r, code.is_some())
}

pub fn sign_in(email: &str, password: &str) -> Result<Next, &'static str> {
    sign_in_at(SESSIONS, email, password)
}

fn sign_in_at(to: &str, email: &str, password: &str) -> Result<Next, &'static str> {
    ask(to, &format!("Basic {}", base64(format!("{}:{password}", email.trim()).as_bytes())), None)
}

/// What padloom.app is given, with the login for it to save.
pub fn with_login(mut given: Value, email: &str, password: &str) -> Value {
    given["login"] = json!({ "email": email.trim(), "password": password });
    given
}

/// Goes on with the code Ubisoft sent, or that an app on their phone shows.
pub fn with_code(ticket: &str, code: &str) -> Result<Next, &'static str> {
    with_code_at(SESSIONS, ticket, code)
}

fn with_code_at(to: &str, ticket: &str, code: &str) -> Result<Next, &'static str> {
    let code: String = code.chars().filter(char::is_ascii_alphanumeric).collect();
    ask(to, &format!("ubi_2fa_v1 t={ticket}"), Some(&code))
}

/// For a test: signs in at a pretend Ubisoft on this PC, wrong code first, and gives back what is
/// for padloom.app.
#[cfg(test)]
pub fn sign_in_for_test(site: &str) -> Value {
    let to = format!("{site}/v3/profiles/sessions");
    assert!(site.starts_with("http://127.0.0.1:") && sign_in_at(&to, "claims@example.test", "wrong").is_err());
    let Ok(Next::Code(ticket)) = sign_in_at(&to, " claims@example.test ", "a p\u{e5}ssword: made up") else { panic!("no code was asked for") };
    assert!(with_code_at(&to, &ticket, "654321").is_err());
    match with_code_at(&to, &ticket, "123 456") {
        // As it goes on for an account that wants no code: that one's login can be saved.
        Ok(Next::Done(given)) => with_login(given, "claims@example.test", "a p\u{e5}ssword: made up"),
        other => panic!("{other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_written_the_way_the_web_wants_it() {
        for (text, is) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("me@example.test:p\u{e5}ss", "bWVAZXhhbXBsZS50ZXN0OnDDpXNz")] {
            assert_eq!(base64(text.as_bytes()), is);
        }
    }

    #[test]
    fn the_login_goes_along_only_where_it_is_asked_for() {
        let given = json!({ "do": "ubisoft", "remember": "r" });
        assert_eq!(with_login(given, " me@example.test ", " p "), json!({ "do": "ubisoft", "remember": "r", "login": { "email": "me@example.test", "password": " p " } }));
    }

    #[test]
    fn what_ubisoft_answers_is_understood() {
        let all = json!({ "ticket": "t", "sessionId": "s", "rememberMeTicket": "r", "twoFactorAuthenticationTicket": null });
        assert_eq!(read(200, &all, false), Ok(Next::Done(json!({ "do": "ubisoft", "remember": "r" }))));
        let mut short = all.clone();
        short["rememberMeTicket"] = Value::Null;
        assert_eq!(read(200, &short, true), Ok(Next::Done(json!({ "do": "ubisoft", "ticket": "t", "session": "s" }))));
        assert_eq!(read(200, &json!({ "ticket": null, "twoFactorAuthenticationTicket": "two" }), false), Ok(Next::Code("two".into())));
        assert_ne!(read(401, &Value::Null, true), read(401, &Value::Null, false), "a wrong code isn't a wrong password");
        for status in [0, 400, 401, 403, 409, 429, 500] {
            assert!(read(status, &all, false).is_err());
        }
        assert!(read(200, &Value::Null, false).is_err());
    }
}
