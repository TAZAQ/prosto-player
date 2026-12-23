//! Plugin contract v1, see docs/plugins-v1.md. Only plain data crosses the boundary.
// No plugin is registered yet, so only the tests use every message.
#![allow(dead_code)]

use std::sync::mpsc::{Receiver, Sender};

/// Runs on its own thread. A closed `Receiver` means exit: clean up and return.
pub type Run = fn(Receiver<Message>, Sender<Event>);

/// From the player to a plugin.
pub enum Message {
    /// `en` or `ru`. Always comes first, then after every change.
    Language { code: String },
    /// The text of an `Input` was confirmed.
    Submit { id: String, text: String },
    /// A `Button` was pressed.
    Click { id: String },
    /// A `Check` was toggled.
    Check { id: String, on: bool },
    /// The item has left the playlist or was rejected. Sent once per item.
    Removed { id: String },
}

/// From a plugin to the player.
pub enum Event {
    /// Replaces the controls of this plugin in the playlist panel.
    View { elements: Vec<Element> },
    /// Appends to the playlist. One bad source rejects the whole list.
    Add { items: Vec<Media> },
    /// Shows a short message.
    Error { text: String },
}

pub enum Element {
    Text {
        text: String,
    },
    /// A text field with its own button.
    Input {
        id: String,
        hint: String,
        button: String,
    },
    Button {
        id: String,
        text: String,
    },
    Check {
        id: String,
        text: String,
        on: bool,
    },
    /// From 0 to 1.
    Progress {
        value: f32,
    },
}

pub struct Media {
    /// Never reused by this plugin.
    pub id: String,
    pub title: String,
    pub source: Source,
}

pub enum Source {
    /// `http://` or `https://`
    Stream { url: String },
    /// An absolute path to a finished media file. The player never deletes it.
    File { path: String },
}
