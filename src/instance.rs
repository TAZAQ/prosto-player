use crate::tr;
use std::{
    env,
    fs::{self, File, TryLockError},
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{Context, ViewportCommand};

const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REQUEST: u64 = 4 * 1024 * 1024;

pub struct Instance {
    _lock: File,
    listener: TcpListener,
    key: [u8; 32],
}

fn directory() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(unix)]
    let base = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|p| p.join(".cache")));
    let dir = base
        .filter(|p| p.is_absolute())
        .ok_or_else(|| {
            io::Error::other(tr(
                "User directory unavailable",
                "Нет каталога пользователя",
            ))
        })?
        .join("prosto-player");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&dir)?;
    Ok(dir)
}

fn open(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.read(true).write(true).create(true).open(path)
}

impl Instance {
    pub fn start(paths: &[PathBuf]) -> io::Result<Option<Self>> {
        Self::claim(&directory()?, paths)
    }

    fn claim(dir: &Path, paths: &[PathBuf]) -> io::Result<Option<Self>> {
        // Serialize simultaneous launches until the owner has published its endpoint.
        let mut endpoint = open(&dir.join("endpoint"))?;
        endpoint.lock()?;
        let lock = open(&dir.join("owner.lock"))?;
        match lock.try_lock() {
            Ok(()) => {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
                let mut key = [0; 32];
                getrandom::fill(&mut key)?;
                endpoint.set_len(0)?;
                endpoint.write_all(&listener.local_addr()?.port().to_le_bytes())?;
                endpoint.write_all(&std::process::id().to_le_bytes())?;
                endpoint.write_all(&key)?;
                Ok(Some(Self {
                    _lock: lock,
                    listener,
                    key,
                }))
            }
            Err(TryLockError::WouldBlock) => {
                forward(endpoint, paths)?;
                Ok(None)
            }
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    fn receive(&self, socket: &mut TcpStream) -> io::Result<Vec<PathBuf>> {
        socket.set_read_timeout(Some(Duration::from_secs(1)))?;
        socket.set_write_timeout(Some(Duration::from_secs(1)))?;
        expect(socket, &self.key[..16])?;
        socket.write_all(&self.key[16..])?;
        let mut body = String::new();
        if socket.take(MAX_REQUEST + 1).read_to_string(&mut body)? > MAX_REQUEST as usize {
            return Err(io::Error::other(tr(
                "File list too large",
                "Слишком большой список файлов",
            )));
        }
        if !body.is_empty() && !body.ends_with('\0') {
            return Err(io::Error::other(tr(
                "Incomplete file list",
                "Получен неполный список файлов",
            )));
        }
        let paths: Vec<_> = body.split_terminator('\0').map(PathBuf::from).collect();
        if paths.iter().any(|p| !p.is_absolute()) {
            return Err(io::Error::other(tr(
                "Expected an absolute path",
                "Ожидался полный путь",
            )));
        }
        Ok(paths)
    }

    pub fn listen(self, ctx: Context) -> io::Result<Receiver<Vec<PathBuf>>> {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new().spawn(move || {
            for mut socket in self.listener.incoming().flatten() {
                let Ok(paths) = self.receive(&mut socket) else {
                    continue;
                };
                if tx.send(paths).is_err() {
                    break;
                }
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                let _ = socket.write_all(b"OK");
            }
        })?;
        Ok(rx)
    }
}

fn forward(mut endpoint: File, paths: &[PathBuf]) -> io::Result<()> {
    let mut body = Vec::new();
    for path in paths {
        let path = path.to_str().ok_or_else(|| {
            io::Error::other(tr(
                "File paths must use UTF-8",
                "Путь к файлу должен быть в UTF-8",
            ))
        })?;
        body.extend_from_slice(path.as_bytes());
        body.push(0);
    }
    if body.len() as u64 > MAX_REQUEST {
        return Err(io::Error::other(tr(
            "File list too large",
            "Слишком большой список файлов",
        )));
    }
    let mut port = [0; 2];
    let mut pid = [0; 4];
    let mut key = [0; 32];
    endpoint.read_exact(&mut port)?;
    endpoint.read_exact(&mut pid)?;
    endpoint.read_exact(&mut key)?;
    drop(endpoint);
    let addr = (Ipv4Addr::LOCALHOST, u16::from_le_bytes(port)).into();
    let mut socket = TcpStream::connect_timeout(&addr, TIMEOUT)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    socket.set_write_timeout(Some(TIMEOUT))?;
    // Authenticate both ends before disclosing file names or accepting requests.
    socket.write_all(&key[..16])?;
    expect(&mut socket, &key[16..])?;
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::from_le_bytes(
            pid,
        ));
    }
    socket.write_all(&body)?;
    socket.shutdown(Shutdown::Write)?;
    expect(&mut socket, b"OK")
}

fn expect(socket: &mut TcpStream, expected: &[u8]) -> io::Result<()> {
    let mut bytes = vec![0; expected.len()];
    socket.read_exact(&mut bytes)?;
    if bytes != expected {
        return Err(io::Error::other(tr(
            "Another application responded",
            "Ответ другого приложения",
        )));
    }
    Ok(())
}

// Explorer may start one process per selected file, even for a Player verb.
#[derive(Default)]
pub struct Selection {
    paths: Vec<PathBuf>,
    last: Option<Instant>,
    ordered: bool,
}

impl Selection {
    pub fn push(&mut self, paths: Vec<PathBuf>, now: Instant) {
        if !paths.is_empty() {
            self.ordered |= paths.len() > 1;
            self.paths.extend(paths);
            self.last = Some(now);
        }
    }

    pub fn take_ready(&mut self, now: Instant, ctx: &Context) -> Option<Vec<PathBuf>> {
        let last = self.last?;
        let wait = Duration::from_millis(200).saturating_sub(now.duration_since(last));
        if !wait.is_zero() {
            ctx.request_repaint_after(wait);
            return None;
        }
        let mut batch = std::mem::take(self);
        if !batch.ordered {
            batch
                .paths
                .sort_by(|a, b| crate::queue::natural_order(a, b));
        }
        Some(batch.paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_launches_form_one_selection_but_explicit_order_wins() {
        let ctx = Context::default();
        let mut batch = Selection::default();
        let start = Instant::now();
        let later = start + Duration::from_millis(100);
        let ten = PathBuf::from("Серия 10.mp4");
        let two = PathBuf::from("Серия 2.mp4");
        batch.push(vec![ten.clone()], start);
        batch.push(vec![two.clone()], later);
        assert!(
            batch
                .take_ready(start + Duration::from_millis(210), &ctx)
                .is_none()
        );
        let ready = later + Duration::from_millis(200);
        assert_eq!(
            batch.take_ready(ready, &ctx),
            Some(vec![two.clone(), ten.clone()])
        );
        assert!(batch.take_ready(ready, &ctx).is_none());
        batch.push(vec![ten.clone(), two.clone()], ready);
        assert_eq!(
            batch.take_ready(ready + Duration::from_secs(1), &ctx),
            Some(vec![ten, two])
        );
    }

    #[test]
    fn forwards_paths_and_reclaims_the_lock_after_exit() {
        let dir = env::temp_dir().join(format!("prosto-ipc-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let owner = Instance::claim(&dir, &[]).unwrap().unwrap();
        let paths = vec![dir.join("Трек 1.mp3"), dir.join("Два слова.mkv")];
        thread::scope(|scope| {
            let client = scope.spawn(|| Instance::claim(&dir, &paths).unwrap().is_none());
            let (mut socket, _) = owner.listener.accept().unwrap();
            assert_eq!(owner.receive(&mut socket).unwrap(), paths);
            socket.write_all(b"OK").unwrap();
            assert!(client.join().unwrap());
        });
        drop(owner);
        assert!(Instance::claim(&dir, &[]).unwrap().is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}
