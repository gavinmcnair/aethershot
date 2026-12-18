//! A desktop notification, for those who switch them on, that can be answered: the notification
//! server tells the program that raised it which action was chosen.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::Value;

const PATH: &str = "/org/freedesktop/Notifications";
const NAME: &str = "org.freedesktop.Notifications";

/// What became of a notification
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// The key of the action that was chosen. A click on the notification itself is `default`.
    Action(String),
    /// It went away unanswered
    Closed,
}

/// Shows a notification and waits for it to be answered or to go away, but no longer than
/// `patience`. `actions` are pairs of a key and the label of a button; a key of `default` is
/// what a click on the notification does.
pub fn ask(summary: &str, body: &str, actions: &[(&str, &str)], patience: Duration) -> Result<Answer, String> {
    let connection = Connection::session().map_err(|e| e.to_string())?;
    // listen before sending, so that a quick answer cannot be missed
    let signals = MessageIterator::for_match_rule(
        zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(NAME).map_err(|e| e.to_string())?.build(),
        &connection,
        Some(16),
    )
    .map_err(|e| e.to_string())?;

    let flat: Vec<&str> = actions.iter().flat_map(|(key, label)| [*key, *label]).collect();
    // the hint lets a notification server replace the last one of ours instead of piling them up
    let hints: HashMap<&str, Value> = HashMap::from([("x-canonical-private-synchronous", Value::from("aethershot"))]);
    let reply = connection
        .call_method(Some(NAME), PATH, Some(NAME), "Notify", &("Aethershot", 0u32, "", summary, body, flat, hints, 5000i32))
        .map_err(|e| e.to_string())?;
    let id: u32 = reply.body().deserialize().map_err(|e| e.to_string())?;
    if actions.is_empty() {
        return Ok(Answer::Closed);
    }

    // the waiting is done on another thread, so that it can give up
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for signal in signals.flatten() {
            let header = signal.header();
            let member = header.member().map(|m| m.as_str().to_string());
            let body = signal.body();
            match member.as_deref() {
                Some("ActionInvoked") => {
                    if let Ok((got, key)) = body.deserialize::<(u32, String)>() {
                        if got == id && send.send(Answer::Action(key)).is_ok() {
                            return;
                        }
                    }
                }
                Some("NotificationClosed") => {
                    if let Ok((got, _)) = body.deserialize::<(u32, u32)>() {
                        if got == id {
                            let _ = send.send(Answer::Closed);
                            return;
                        }
                    }
                }
                _ => {}
            }
        }
    });
    let end = Instant::now() + patience;
    Ok(receive.recv_timeout(end.saturating_duration_since(Instant::now())).unwrap_or(Answer::Closed))
}
