use std::{
    env, fs, io,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

static RUSSIAN: AtomicBool = AtomicBool::new(false);

pub fn tr(en: &'static str, ru: &'static str) -> &'static str {
    if russian() { ru } else { en }
}

pub fn russian() -> bool {
    RUSSIAN.load(Relaxed)
}

fn config_dir() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(unix)]
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|p| p.join(".config")));

    base.filter(|p| p.is_absolute())
        .map(|p| p.join("prosto-player"))
        .ok_or_else(|| io::Error::other(tr("No config directory", "Нет каталога настроек")))
}

pub fn load() {
    if let Ok(dir) = config_dir()
        && let Ok(code) = fs::read_to_string(dir.join("language"))
    {
        RUSSIAN.store(code.trim() == "ru", Relaxed);
    }
}

pub fn select(russian: bool) -> io::Result<()> {
    RUSSIAN.store(russian, Relaxed);
    let dir = config_dir()?;
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("language"), tr("en", "ru"))
}
