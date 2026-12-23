use crate::{
    plugins::v1::{Media, Source},
    tr,
};
use std::cmp::Ordering;
use std::fs;
use std::io::{self, Read};
use std::path::{self, Path, PathBuf};

const MEDIA: &[&str] = &[
    "3g2", "3gp", "asf", "avi", "divx", "flv", "m2ts", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg",
    "mts", "ogv", "ts", "vob", "webm", "wmv", "aac", "ac3", "aiff", "alac", "ape", "dts", "flac",
    "m4a", "m4b", "mka", "mp2", "mp3", "oga", "ogg", "opus", "wav", "weba", "wma", "wv",
];
const PLAYLISTS: &[&str] = &["m3u", "m3u8", "pls"];

pub enum Item {
    Local(PathBuf),
    Plugin { plugin: usize, media: Media },
}

impl Item {
    pub fn title(&self) -> String {
        match self {
            Self::Local(path) => path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            Self::Plugin { media, .. } => media.title.clone(),
        }
    }

    pub fn is_stream(&self) -> bool {
        matches!(self, Self::Plugin { media, .. } if matches!(media.source, Source::Stream { .. }))
    }
}

#[derive(Default)]
pub struct Queue {
    pub items: Vec<Item>,
    pub current: Option<usize>,
}

impl Queue {
    pub fn add(&mut self, paths: Vec<PathBuf>) -> Result<usize, String> {
        let first = self.items.len();
        let mut error = None;
        for path in paths {
            if let Err(e) = self.append(&path) {
                error = Some(format!(
                    "{} «{}»: {e}",
                    tr("Could not open", "Не удалось открыть"),
                    path.display()
                ));
            }
        }
        if self.items.len() == first {
            return Err(error.unwrap_or_else(|| {
                tr(
                    "No playable audio or video files found",
                    "Нет доступных аудио- или видеофайлов",
                )
                .into()
            }));
        }
        Ok(first)
    }

    fn append(&mut self, path: &Path) -> io::Result<()> {
        let path = path::absolute(path)?;
        if !local(&path) {
            return Ok(());
        }
        let meta = path.metadata()?;
        if meta.is_dir() {
            let mut files = Vec::new();
            for entry in fs::read_dir(path)?.flatten() {
                let file = entry.path();
                if matches_extension(&file, MEDIA) && file.is_file() {
                    files.push(file);
                }
            }
            files.sort_unstable_by(|a, b| natural_order(a, b));
            self.items.extend(files.into_iter().map(Item::Local));
        } else if meta.is_file() && matches_extension(&path, PLAYLISTS) {
            self.append_playlist(&path)?;
        } else if meta.is_file() {
            self.items.push(Item::Local(path));
        }
        Ok(())
    }

    fn append_playlist(&mut self, path: &Path) -> io::Result<()> {
        const MAX_BYTES: u64 = 8 * 1024 * 1024;
        let mut text = String::new();
        fs::File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_string(&mut text)?;
        if text.len() as u64 > MAX_BYTES {
            return Err(io::Error::other(tr(
                "playlist exceeds 8 MiB",
                "плейлист больше 8 МиБ",
            )));
        }
        let base = path.parent().unwrap();
        let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
        let mut append = |entry| {
            let Some(file) = playlist_path(base, entry) else {
                return;
            };
            if is_media(&file) {
                self.items.push(Item::Local(file));
            }
        };
        if matches_extension(path, &["pls"]) {
            let mut entries: Vec<_> = lines.filter_map(pls_entry).collect();
            entries.sort_by_key(|e| e.0);
            for (_, file) in entries {
                append(file);
            }
        } else {
            lines
                .filter(|s| !s.is_empty() && !s.starts_with('#'))
                .for_each(append);
        }
        Ok(())
    }

    pub fn remove(&mut self, index: usize) -> Option<Item> {
        if index >= self.items.len() {
            return None;
        }
        self.current = match self.current {
            Some(i) if i == index => None,
            Some(i) if i > index => Some(i - 1),
            current => current,
        };
        Some(self.items.remove(index))
    }
}

fn matches_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .is_some_and(|ext| extensions.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

/// One local file as opposed to a folder or a playlist. The format is left to mpv.
pub fn is_media(path: &Path) -> bool {
    local(path) && !matches_extension(path, PLAYLISTS) && path.is_file()
}

fn local(path: &Path) -> bool {
    #[cfg(windows)]
    if let Some(path::Component::Prefix(prefix)) = path.components().next() {
        return matches!(
            prefix.kind(),
            path::Prefix::Disk(_) | path::Prefix::VerbatimDisk(_)
        );
    }
    !path.as_os_str().as_encoded_bytes().starts_with(b"//")
        && !path.as_os_str().as_encoded_bytes().starts_with(br"\\")
}

fn pls_entry(line: &str) -> Option<(usize, &str)> {
    let (key, file) = line.split_once('=')?;
    if !key.get(..4)?.eq_ignore_ascii_case("File") {
        return None;
    }
    Some((key[4..].trim().parse().ok()?, file.trim()))
}

fn playlist_path(base: &Path, entry: &str) -> Option<PathBuf> {
    let file = if let Some((scheme, uri)) = entry.split_once("://") {
        if !scheme.eq_ignore_ascii_case("file") {
            return None;
        }
        let uri = uri.strip_prefix("localhost").unwrap_or(uri);
        if !uri.starts_with('/') {
            return None;
        }
        let mut bytes = uri.bytes();
        let mut decoded = Vec::new();
        while let Some(b) = bytes.next() {
            decoded.push(if b == b'%' {
                let high = char::from(bytes.next()?).to_digit(16)?;
                let low = char::from(bytes.next()?).to_digit(16)?;
                (high * 16 + low) as u8
            } else {
                b
            });
        }
        let path = String::from_utf8(decoded).ok()?;
        #[cfg(windows)]
        let path = path.strip_prefix('/')?;
        PathBuf::from(path)
    } else {
        PathBuf::from(entry)
    };
    local(&file).then(|| base.join(file))
}

pub(crate) fn natural_order(a: &Path, b: &Path) -> Ordering {
    // Compare digit runs without parsing integers that can overflow.
    fn number(bytes: &[u8]) -> (usize, &[u8], usize) {
        let len = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
        let zeros = bytes[..len].iter().take_while(|&&b| b == b'0').count();
        (len - zeros, &bytes[zeros..len], len)
    }
    let mut left = a.file_name().unwrap_or_default().as_encoded_bytes();
    let mut right = b.file_name().unwrap_or_default().as_encoded_bytes();
    while let (Some(x), Some(y)) = (left.first(), right.first()) {
        let (order, size) = if x.is_ascii_digit() && y.is_ascii_digit() {
            let n = number(left);
            (n.cmp(&number(right)), n.2)
        } else {
            (x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase()), 1)
        };
        if order != Ordering::Equal {
            return order;
        }
        left = &left[size..];
        right = &right[size..];
    }
    left.len().cmp(&right.len()).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_folders_playlists_and_manual_files() {
        let dir = std::env::temp_dir().join(format!("prosto-queue-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = |name: &str| dir.join(name);
        let a = file("Серия 2.MKV");
        let b = file("Серия 10.mp4");
        let c = file("track");
        for path in [&a, &b, &c] {
            fs::write(path, []).unwrap();
        }
        let m3u = file("test.m3u8");
        let pls = file("test.PLS");
        fs::write(
            &m3u,
            "\u{feff}#EXTM3U\r\nСерия 10.mp4\r\nmissing\ntest.m3u8\nСерия 2.MKV",
        )
        .unwrap();
        fs::write(
            &pls,
            "[playlist]\nFile2=Серия 10.mp4\nTitle1=track\nfile1=Серия 2.MKV",
        )
        .unwrap();
        let paths = |items: &[Item]| -> Vec<PathBuf> {
            let path = |item: &Item| match item {
                Item::Local(path) => path.clone(),
                Item::Plugin { media, .. } => panic!("{}", media.title),
            };
            items.iter().map(path).collect()
        };
        let mut q = Queue::default();
        assert_eq!(q.add(vec![dir.clone()]), Ok(0));
        assert_eq!(paths(&q.items), [&a, &b].map(PathBuf::clone));
        q.current = Some(1);
        assert_eq!(q.add(vec![m3u, c.clone(), pls]), Ok(2));
        assert_eq!(paths(&q.items[2..]), [b.clone(), a.clone(), c, a, b]);
        assert!(q.add(vec![file("missing")]).is_err());
        assert_eq!(q.current, Some(1));
        q.remove(0);
        assert_eq!(q.current, Some(0));
        q.remove(0);
        assert_eq!(q.current, None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_local_uris() {
        let base = Path::new("base");
        for value in [
            "https://example.com",
            "file://host/a",
            "file:///x%4",
            "//host/a",
            r"\\host\a",
        ] {
            assert_eq!(playlist_path(base, value), None);
        }
        let (uri, path) = if cfg!(windows) {
            ("file:///C:/test%20a.mp3", "C:/test a.mp3")
        } else {
            ("file:///test%20a.mp3", "/test a.mp3")
        };
        assert_eq!(playlist_path(base, uri), Some(path.into()));
    }
}
