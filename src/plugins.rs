// Built-in sources render in the playlist and return completed local files.
// Keep long-running work off the UI thread, then call ctx.request_repaint().
use eframe::egui::Ui;
use std::path::PathBuf;

pub type Source = fn(&mut Ui) -> Option<Result<Vec<PathBuf>, String>>;

pub const SOURCES: &[Source] = &[];
