# Плагины, контракт v1

Плагин добавляет в плейлист потоки, которые готовит сам: например, качает торрент и отдаёт файл через локальный HTTP-сервер. Плеер и плагин обмениваются сообщениями из простых данных. Плагин не видит окна, egui и внутренних структур плеера, а в ядре нет условий под конкретный плагин.

Сейчас плагины входят в сборку плеера, и ни один не зарегистрирован. **Внешний запуск в v1 не реализован**: папки с плагинами, поиска, запуска процессов и JSON пока нет. Сообщения подобраны так, чтобы позже передавать их между процессами [без изменения смысла](#соответствие-json). «v1» обозначает модуль [src/plugins/v1.rs](../src/plugins/v1.rs) и этот документ, согласования версий нет.

## Контракт

```rust
use every message.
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
    /// The stream has left the playlist or was rejected. Sent once per stream.
    Removed { id: String },
}

/// From a plugin to the player.
pub enum Event {
    /// Replaces the controls of this plugin in the playlist panel.
    View { elements: Vec<Element> },
    /// Appends to the playlist. One bad URL rejects the whole list.
    Add { streams: Vec<Stream> },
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

pub struct Stream {
    /// Never reused by this plugin.
    pub id: String,
    pub title: String,
    /// `http://` or `https://`
    pub url: String,
}
```

## Жизненный цикл

1. **Запуск.** При открытии окна плеер вызывает `run` в отдельном потоке. Первым приходит `Language`.
2. **Работа.** Плагин читает сообщения и отправляет события, когда захочет. Панель плейлиста при этом может быть закрыта.
3. **Остановка.** При выходе плеер останавливает mpv и закрывает канал сообщений. Останови свою работу, освободи ресурсы и вернись из `run`. Плеер ждёт до двух секунд, затем завершается без плагина. При аварийном завершении плеера ожидания нет.

Если `run` вернулась раньше, плеер уберёт элементы плагина из панели и покажет сообщение. Уже добавленные потоки останутся в плейлисте, но играть они будут, только пока жив их сервер. Перезапуска нет.

## Сообщения плеера

| Сообщение | Когда приходит |
| --- | --- |
| `Language` | Первым и после каждой смены языка. `code` равен `en` или `ru`. Тексты элементов и ошибок переводит плагин |
| `Submit` | Пользователь подтвердил поле `Input` кнопкой или клавишей Enter |
| `Click` | Нажата кнопка `Button` |
| `Check` | Переключён флажок `Check`, `on` содержит новое состояние |
| `Removed` | Поток больше не нужен плееру |

## События плагина

- `View` целиком заменяет элементы плагина в панели плейлиста. Пустой список убирает их. Для прогресса достаточно нескольких обновлений в секунду.
- `Add` добавляет потоки в конец плейлиста в переданном порядке. Воспроизведение начнётся, если до этого ничего не играло или плейлист закончился. Пустой список не отправляй.
- `Error` показывает сообщение на три секунды. Новое сообщение заменяет предыдущее. Не включай в него секреты и длинные адреса.

## Элементы

Элементы идут сверху вниз. Рисует их плеер. Если они не помещаются в половину панели, появится прокрутка.

- `Text` показывает текст, `Progress` — полосу от 0 до 1.
- `Input` содержит поле с подсказкой и кнопку. Набранный текст хранит плеер и сохраняет его, пока не изменится `id`. Чтобы очистить поле, пришли его с новым `id`. Пока курсор в поле, горячие клавиши плеера отключены.
- `Button` — отдельная кнопка.
- `Check` — флажок. Несколько флажков подряд образуют список с выбором. Плеер переключает флажок сразу, но следующий `View` важнее, поэтому запоминай состояние из сообщений `Check`.

`id` элементов уникальны внутри одного `View` и не меняются, пока это тот же элемент. Действие относится к элементу, который видел пользователь. К моменту получения плагин мог уже прислать другой `View`, поэтому неизвестный `id` пропускай.

## Порядок и ожидание

Обмен асинхронный. Плеер не ждёт ответа, поэтому медленный плагин не задерживает окно. Сообщения приходят по порядку. Окно будит плеер, отдельного вызова для этого нет.

Пока плагин занят долгим запросом, его сообщения ждут в очереди. Если нужно в это время отвечать на действия или быстро завершиться, вынеси запрос в свой поток. `Sender<Event>` можно клонировать, но верни или закрой все клоны до выхода: по закрытию последнего плеер узнаёт, что плагин завершился.

## Потоки и освобождение ресурсов

`id` потока выбирает плагин. Не используй его повторно, даже для того же файла. На каждый поток из `Add` придёт ровно одно сообщение `Removed`, если он удалён из плейлиста или список отклонён. При выходе вместо этих сообщений закрывается канал.

Файлы одной раздачи получают разные `id`. Плагин помнит, какие из них ещё в плейлисте, и останавливает раздачу после `Removed` для последнего. Окончание воспроизведения поток не освобождает: пользователь может включить его снова.

Перед отправкой `Removed` плеер командует mpv остановить чтение. Команда асинхронная, поэтому сервер должен спокойно переживать обрыв соединения.

## Адреса

Разрешены только `http://` и `https://`, схема строчными буквами. `file://`, пути, `magnet:` и внутренние протоколы mpv отклоняются. Если неверен хотя бы один адрес, плеер отклонит весь список и покажет ошибку. Локальному серверу хватит `http://127.0.0.1:порт/...`. Другие программы на компьютере тоже могут к нему обратиться, поэтому слушай только `127.0.0.1` и добавляй в адрес случайный ключ. В интерфейсе виден `title`, адрес там не показывается.

Адреса принимаются только от плагинов. Командная строка, перетаскивание, плейлисты и передача путей между процессами работают только с локальными файлами.

## Ошибки воспроизведения

Если поток не открылся или оборвался, плеер покажет ошибку и останется на этом элементе. Кнопка воспроизведения откроет поток сначала, щелчок по шкале продолжит с выбранного места. Нормально закончившийся поток переключает на следующий элемент. Непригодный локальный файл плеер по-прежнему пропускает.

При обрыве mpv сообщает обычный конец файла. Плеер считает его обрывом, если до конца известной длительности осталось больше 5 секунд.

## Как подключить

1. Создай `src/plugins/имя.rs` и добавь `mod имя;` в [src/plugins.rs](../src/plugins.rs).
2. Добавь функцию в реестр, например `PLUGINS: &[Run] = &[имя::run]`.
3. Убери `#![allow(dead_code)]` из `src/plugins/v1.rs`. Если линтер укажет на неиспользуемые части контракта, верни атрибут. Пересобери плеер.

Импортируй из плеера только `super::v1`, иначе плагин не получится вынести в отдельную программу.

## Пример

Плагин находит три файла по ссылке, даёт выбрать нужные и следит, какие ещё в плейлисте. Это код из [src/plugins/example.rs](../src/plugins/example.rs). Он компилируется только для тестов, и тест сверяет его с документом.

```rust
use super::v1::{Element, Event, Message, Stream};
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
    files: Vec<(Stream, bool)>,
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
                let file = |i| Stream {
                    id: format!("{}-{i}", self.searches),
                    title: format!("Серия {i}"),
                    url: format!("{text}/{i}"),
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
                let streams: Vec<_> = files.filter(|f| f.1).map(|f| f.0).collect();
                if !streams.is_empty() {
                    let ids = streams.iter().map(|s| s.id.clone()).collect();
                    self.sessions.push(Session { ids });
                    return Some(Event::Add { streams });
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
```

## Как контракт покрывает потоковый торрент

| Шаг | Что используется |
| --- | --- |
| Ввод magnet-ссылки | `Input`, `Submit` |
| Метаданные при закрытой панели | поток плагина, `View` с `Text` и `Progress` |
| Выбор файлов | `Check`, `Button`, `Click` |
| Несколько элементов одной раздачи | `Add` с разными `id` |
| Ошибка | `Error` |
| Удалён последний элемент | `Removed` |
| Язык подписей и ошибок | `Language` |
| Выход из плеера | закрытие канала и возврат из `run` |

## Соответствие JSON

В v1 этот формат не реализован. Он показывает, как сообщения лягут на stdin и stdout отдельной программы: один объект JSON в строке, UTF-8. Поле `type` содержит имя варианта строчными буквами, остальные поля называются так же, как в Rust. Списки становятся массивами, `Stream` — объектом без `type`.

```json
{"type":"language","code":"ru"}
{"type":"submit","id":"link-0","text":"magnet:?xt=..."}
{"type":"click","id":"add"}
{"type":"check","id":"1-2","on":false}
{"type":"removed","id":"1-1"}
```

```json
{"type":"view","elements":[{"type":"text","text":"Поиск"},{"type":"progress","value":0.5}]}
{"type":"add","streams":[{"id":"1-1","title":"Серия 1","url":"http://127.0.0.1:8080/1"}]}
{"type":"error","text":"Раздача не найдена"}
```

Закрытие канала сообщений соответствует концу stdin, закрытие канала событий — концу stdout, возврат из `run` — завершению процесса.

## Ограничения v1

- Плагин добавляет только потоки. Локальные файлы он передать не может.
- Плагин не управляет воспроизведением и не узнаёт о паузе, перемотке, текущем элементе и ошибках mpv.
- Нет HTTP-заголовков, внешних субтитров, обложек и отдельных звуковых дорожек.
- Обрыв потока без известной длительности или в последние 5 секунд неотличим от конца. Если сервер завышает длительность больше чем на 5 секунд, плеер примет обычный конец за обрыв.
- После обрыва плейлист считается завершённым, поэтому новый добавленный элемент начнёт играть сразу.
- Размер и частота сообщений не ограничены.
- Плагин работает внутри процесса плеера с его правами. Паника останавливает только поток плагина, но аварийное завершение в нём закроет весь плеер.
