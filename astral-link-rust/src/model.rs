use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Clone, Debug, Deserialize)]
pub struct App {
    pub label: String,
    pub publish: Option<bool>,
    pub details: Option<String>,
    pub large_image: Option<String>,
    pub small_image: Option<String>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Button {
    pub label: String,
    pub url: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Config {
    pub client_id: String,
    pub details: String,
    pub default_label: String,
    pub large_image: String,
    pub large_text: String,
    pub small_image: String,
    pub small_text: String,
    pub show_elapsed: bool,
    pub poll_seconds: u64,
    pub log_directories: Vec<String>,
    pub process_names: Vec<String>,
    pub apps: HashMap<String, App>,
    pub buttons: Vec<Button>,
}
impl Config {
    pub fn validate(&self) -> Result<(), String> {
        if self.client_id.is_empty() || !self.client_id.bytes().all(|b| b.is_ascii_digit()) {
            return Err("client_id must be the Discord application ID as a string".into());
        }
        if self.process_names.is_empty() {
            return Err("process_names cannot be empty".into());
        }
        if self.buttons.len() > 2 || self.buttons.iter().any(|b| !b.url.starts_with("https://") || b.label.is_empty() || b.label.chars().count() > 32) {
            return Err("Use no more than two buttons, each with a valid HTTPS URL and label of 1–32 characters".into());
        }
        Ok(())
    }
    pub fn allowed(&self, id: &str) -> bool {
        self.apps.get(id).and_then(|a| a.publish).unwrap_or(true)
    }
    pub fn activity(&self, id: &str, since: u64, test: bool) -> Value {
        let specific = self.apps.get(id);
        let label = if test { "JoqStreamPC-Desktop" } else {
            specific.map(|a| a.label.as_str()).unwrap_or(&self.default_label)
        };
        let mut a = json!({
            "type": 0,
            "details": specific.and_then(|a| a.details.as_deref()).unwrap_or(&self.details),
            "state": label,
            "assets": {
                "large_image": specific.and_then(|a| a.large_image.as_deref()).unwrap_or(&self.large_image),
                "large_text": self.large_text,
                "small_image": specific.and_then(|a| a.small_image.as_deref()).unwrap_or(&self.small_image),
                "small_text": self.small_text
            }
        });
        if self.show_elapsed { a["timestamps"] = json!({"start": since}); }
        if !self.buttons.is_empty() {
            a["buttons"] = Value::Array(self.buttons.iter().map(|b| json!({"label":b.label,"url":b.url})).collect());
        }
        a
    }
}

// The client logs the numeric app ID, then starts input streaming, then constructs
// its streaming window. Only the latter, after a launch and input start, publishes.
#[derive(Default, Clone, Debug)]
pub struct Session {
    pending: Option<String>,
    input_started: bool,
    pub active: Option<(String, u64)>,
}
impl Session {
    pub fn feed(&mut self, line: &str, now: u64) {
        if let Some(rest) = line.split_once("Launching app with ID:").map(|(_, r)| r.trim()) {
            let id: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            self.pending = if id.is_empty() { None } else { Some(id) };
            self.active = None;
            self.input_started = false;
        } else if line.contains("Connection terminated:") || line.contains("Quit event received")
            || line.contains("Stopping input stream") || line.contains("Cleaning up input stream")
            || line.contains("Connection failed") || line.contains("Failed to start connection") {
            *self = Self::default();
        } else if line.contains("Starting input stream...") && self.pending.is_some() {
            self.input_started = true;
        } else if self.input_started && self.active.is_none()
            && (line.contains("Recreating renderer for window event:") || line.contains("Setting QuickMenuManager geometry:")) {
            if let Some(id) = &self.pending { self.active = Some((id.clone(), now)); }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const CFG: &str = include_str!("../config.json");
    #[test] fn recorded_session_lifecycle() {
        let mut s = Session::default();
        s.feed("Qt Info: Launching app with ID: 125547773 and UUID: omitted", 100);
        assert!(s.active.is_none());
        s.feed("SDL Info (0): Starting input stream...", 101);
        assert!(s.active.is_none());
        s.feed("SDL Info (0): Setting QuickMenuManager geometry: omitted", 102);
        assert_eq!(s.active, Some(("125547773".to_string(), 102)));
        s.feed("SDL Info (0): Recreating renderer for window event: 1", 103);
        assert_eq!(s.active.as_ref().unwrap().1, 102);
        s.feed("SDL Error (0): Connection terminated: 0", 200);
        assert!(s.active.is_none());
    }
    #[test] fn aborted_launch_and_idle_renderer_do_not_publish() {
        let mut s = Session::default();
        s.feed("Recreating renderer for window event: 1", 0);
        s.feed("Launching app with ID: 7", 1);
        s.feed("Connection failed", 2);
        s.feed("Starting input stream...", 3);
        s.feed("Recreating renderer for window event: 1", 4);
        assert!(s.active.is_none());
    }
    #[test] fn config_and_privacy() {
        let c: Config = serde_json::from_str(CFG).unwrap();
        assert!(c.validate().is_ok());
        assert_eq!(c.activity("125547773", 100, false)["state"], "JoqStreamPC-Desktop");
        let a = c.activity("999", 100, false);
        assert_eq!(a["state"], c.default_label);
        assert!(!a.to_string().contains("999"));
    }
}
