use super::v1::{Element, Event, Media, Message, Source};
use std::sync::mpsc::{Receiver, Sender};

// One download shared by several playlist items.
struct Session {
    ids: Vec<String>,
}

impl Drop for Session {
    fn drop(&mut self) {
        // Stop the download and its local HTTP server here.
    }
}

#[derive(Default)]
struct Example {
    russian: bool,
    searches: usize,
    files: Vec<(Media, bool)>,
    sessions: Vec<Session>,
}

pub fn run(messages: Receiver<Message>, events: Sender<Event>) {
    let mut plugin = Example::default();
    for message in messages {
        let event = plugin.handle(message);
        let view = Event::View {
            elements: plugin.view(),
        };
        for event in event.into_iter().chain([view]) {
            if events.send(event).is_err() {
                return;
            }
        }
    }
    // The player is closing. Dropping `plugin` stops all sessions.
}

impl Example {
    fn handle(&mut self, message: Message) -> Option<Event> {
        match message {
            Message::Language { code } => self.russian = code == "ru",
            Message::Submit { text, .. } => {
                // A slow request may wait right here: the window does not wait for it.
                if !text.starts_with("http://") {
                    let text = self.tr("Unsupported link", "Ссылка не поддерживается");
                    return Some(Event::Error { text });
                }
                self.searches += 1;
                let file = |i| Media {
                    id: format!("{}-{i}", self.searches),
                    title: format!("Серия {i}"),
                    source: Source::Stream {
                        url: format!("{text}/{i}"),
                    },
                };
                self.files = (1..=3).map(|i| (file(i), true)).collect();
            }
            Message::Check { id, on } => {
                for (file, chosen) in &mut self.files {
                    if file.id == id {
                        *chosen = on;
                    }
                }
            }
            Message::Click { .. } => {
                let files = std::mem::take(&mut self.files).into_iter();
                let items: Vec<_> = files.filter(|f| f.1).map(|f| f.0).collect();
                if !items.is_empty() {
                    let ids = items.iter().map(|s| s.id.clone()).collect();
                    self.sessions.push(Session { ids });
                    return Some(Event::Add { items });
                }
            }
            Message::Removed { id } => {
                for session in &mut self.sessions {
                    session.ids.retain(|other| *other != id);
                }
                self.sessions.retain(|session| !session.ids.is_empty());
            }
        }
        None
    }

    fn view(&self) -> Vec<Element> {
        let mut view = vec![Element::Input {
            // A new id gives an empty field after a successful search.
            id: format!("link-{}", self.searches),
            hint: self.tr("Link", "Ссылка"),
            button: self.tr("Find", "Найти"),
        }];
        for (file, on) in &self.files {
            view.push(Element::Check {
                id: file.id.clone(),
                text: file.title.clone(),
                on: *on,
            });
        }
        if !self.files.is_empty() {
            view.push(Element::Button {
                id: "add".into(),
                text: self.tr("Add", "Добавить"),
            });
        }
        for session in &self.sessions {
            let label = self.tr("Files in use", "Файлов в работе");
            view.push(Element::Text {
                text: format!("{label}: {}", session.ids.len()),
            });
            view.push(Element::Progress { value: 1. });
        }
        view
    }

    fn tr(&self, en: &str, ru: &str) -> String {
        if self.russian { ru } else { en }.into()
    }
}
