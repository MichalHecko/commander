//! Background file operations. No GPUI here: one OS thread per task, events out, answers in.
use smol::channel::{Receiver, Sender, TryRecvError, unbounded};
use std::{
    fs::{self, File, FileTimes},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Copy,
    Move,
    Trash,
    Delete,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resolution {
    Overwrite,
    KeepBoth,
    Skip,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Done,
    Skipped,
    Failed,
}

#[derive(Debug)]
pub enum Event {
    Progress { bytes: u64, total_bytes: u64, items: u64, total_items: u64, current: String },
    Conflict { id: usize, src: PathBuf, dst: PathBuf },
    Item { path: PathBuf, status: Status, msg: Option<String> },
    Finished { cancelled: bool },
}

pub struct Answer {
    pub id: usize,
    pub res: Resolution,
    pub all: bool,
}

pub struct Handle {
    pub events: Receiver<Event>,
    pub answers: Sender<Answer>,
    pub cancel: Arc<AtomicBool>,
}

pub fn start(op: Op, sources: Vec<PathBuf>, dest: Option<PathBuf>) -> Handle {
    let (etx, erx) = unbounded();
    let (atx, arx) = unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut w = Worker {
        op,
        ev: etx,
        ans: arx,
        cancel: cancel.clone(),
        bytes: 0,
        total_bytes: 0,
        items: 0,
        total_items: 0,
        current: String::new(),
        last: Instant::now() - Duration::from_secs(1),
        default: None,
        deferred: Vec::new(),
        remove_dirs: Vec::new(),
        buf: Vec::new(),
    };
    std::thread::spawn(move || w.run(sources, dest));
    Handle { events: erx, answers: atx, cancel }
}

struct Worker {
    op: Op,
    ev: Sender<Event>,
    ans: Receiver<Answer>,
    cancel: Arc<AtomicBool>,
    bytes: u64,
    total_bytes: u64,
    items: u64,
    total_items: u64,
    current: String,
    last: Instant,
    default: Option<Resolution>,
    deferred: Vec<(usize, PathBuf, PathBuf)>,
    remove_dirs: Vec<PathBuf>,
    buf: Vec<u8>,
}

impl Worker {
    fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }

    fn send(&self, e: Event) {
        let _ = self.ev.send_blocking(e);
    }

    fn progress(&mut self, force: bool) {
        if force || self.last.elapsed() >= Duration::from_millis(100) {
            self.last = Instant::now();
            self.send(Event::Progress {
                bytes: self.bytes,
                total_bytes: self.total_bytes,
                items: self.items,
                total_items: self.total_items,
                current: self.current.clone(),
            });
        }
    }

    fn item(&mut self, path: &Path, status: Status, msg: Option<String>) {
        self.items += 1;
        self.send(Event::Item { path: path.to_path_buf(), status, msg });
        self.progress(false);
    }

    fn run(&mut self, sources: Vec<PathBuf>, dest: Option<PathBuf>) {
        match (self.op, dest) {
            (Op::Copy | Op::Move, Some(dest)) => self.run_transfer(sources, &dest),
            (Op::Trash, _) => {
                self.total_items = sources.len() as u64;
                for s in &sources {
                    if self.cancelled() {
                        break;
                    }
                    self.current = name(s);
                    match trash::delete(s) {
                        Ok(()) => self.item(s, Status::Done, None),
                        Err(e) => self.item(s, Status::Failed, Some(e.to_string())),
                    }
                }
            }
            (Op::Delete, _) => {
                for s in &sources {
                    let (_, n) = scan(s);
                    self.total_items += n;
                }
                for s in &sources {
                    self.delete(s);
                }
            }
            _ => {}
        }
        self.progress(true);
        self.send(Event::Finished { cancelled: self.cancelled() });
    }

    fn run_transfer(&mut self, sources: Vec<PathBuf>, dest: &Path) {
        let mut pending = Vec::new();
        for src in sources {
            let dst = dest.join(src.file_name().unwrap_or_default());
            // Same-volume move of a non-conflicting item: one rename, no scan.
            if self.op == Op::Move && fs::symlink_metadata(&dst).is_err() && fs::rename(&src, &dst).is_ok() {
                self.item(&src, Status::Done, None);
                continue;
            }
            pending.push((src, dst));
        }
        for (src, _) in &pending {
            let (b, n) = scan(src);
            self.total_bytes += b;
            self.total_items += n;
        }
        self.total_items += self.items;
        for (src, dst) in &pending {
            self.transfer(src, dst, false);
        }
        // Conflicts were parked; everything else is done. Now wait for the user's answers.
        while !self.deferred.is_empty() && !self.cancelled() {
            match self.ans.try_recv() {
                Ok(a) => self.answer(a),
                Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(50)),
                Err(TryRecvError::Closed) => break,
            }
        }
        self.remove_dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
        for d in std::mem::take(&mut self.remove_dirs) {
            let _ = fs::remove_dir(d); // non-empty when something was skipped: keep it
        }
    }

    fn drain_answers(&mut self) {
        while let Ok(a) = self.ans.try_recv() {
            self.answer(a);
        }
    }

    fn answer(&mut self, a: Answer) {
        if a.all {
            self.default = Some(a.res);
            for (_, src, dst) in std::mem::take(&mut self.deferred) {
                self.resolve(&src, &dst, a.res);
            }
        } else if let Some(i) = self.deferred.iter().position(|d| d.0 == a.id) {
            let (_, src, dst) = self.deferred.remove(i);
            self.resolve(&src, &dst, a.res);
        }
    }

    fn resolve(&mut self, src: &Path, dst: &Path, res: Resolution) {
        match res {
            Resolution::Skip => self.skip(src),
            Resolution::KeepBoth => self.transfer(src, &unique_name(dst), false),
            Resolution::Overwrite => self.transfer(src, dst, true),
        }
    }

    fn skip(&mut self, src: &Path) {
        let (b, _) = scan(src);
        self.bytes += b;
        self.item(src, Status::Skipped, None);
    }

    fn transfer(&mut self, src: &Path, dst: &Path, overwrite: bool) {
        if self.cancelled() {
            return;
        }
        self.drain_answers();
        let smeta = match fs::symlink_metadata(src) {
            Ok(m) => m,
            Err(e) => return self.item(src, Status::Failed, Some(e.to_string())),
        };
        if smeta.is_dir() && dst.starts_with(src) {
            return self.item(src, Status::Failed, Some("Cannot copy a folder into itself".into()));
        }
        if let Ok(dmeta) = fs::symlink_metadata(dst) {
            if smeta.is_dir() && dmeta.is_dir() {
                return self.dir(src, dst); // merge
            }
            if !overwrite {
                match self.default {
                    Some(Resolution::Skip) => return self.skip(src),
                    Some(Resolution::KeepBoth) => return self.transfer(src, &unique_name(dst), false),
                    Some(Resolution::Overwrite) => {}
                    None => {
                        let id = next_id();
                        self.deferred.push((id, src.into(), dst.into()));
                        self.send(Event::Conflict { id, src: src.into(), dst: dst.into() });
                        return;
                    }
                }
            }
            if src == dst {
                return self.skip(src);
            }
            // file over file: the final rename replaces it atomically
            let cleared = if dmeta.is_dir() {
                fs::remove_dir_all(dst)
            } else if smeta.is_dir() {
                fs::remove_file(dst)
            } else {
                Ok(())
            };
            if let Err(e) = cleared {
                return self.item(src, Status::Failed, Some(e.to_string()));
            }
        }
        if self.op == Op::Move && fs::rename(src, dst).is_ok() {
            let (b, _) = scan(dst);
            self.bytes += b;
            return self.item(src, Status::Done, None);
        }
        if smeta.is_dir() {
            return self.dir(src, dst);
        }
        self.current = name(src);
        let res = if smeta.is_symlink() { copy_link(src, dst) } else { self.copy_file(src, dst, &smeta) };
        match res {
            Ok(()) => {
                if self.op == Op::Move {
                    if let Err(e) = fs::remove_file(src) {
                        return self.item(src, Status::Failed, Some(format!("copied, but source not removed: {e}")));
                    }
                }
                self.item(src, Status::Done, None)
            }
            Err(_) if self.cancelled() => {}
            Err(e) => self.item(src, Status::Failed, Some(e.to_string())),
        }
    }

    fn dir(&mut self, src: &Path, dst: &Path) {
        if let Err(e) = fs::create_dir(dst) {
            if e.kind() != io::ErrorKind::AlreadyExists {
                return self.item(src, Status::Failed, Some(e.to_string()));
            }
        }
        match fs::read_dir(src) {
            Ok(rd) => {
                for e in rd.flatten() {
                    self.transfer(&e.path(), &dst.join(e.file_name()), false);
                }
            }
            Err(e) => return self.item(src, Status::Failed, Some(e.to_string())),
        }
        if let Ok(m) = fs::metadata(src) {
            let _ = fs::set_permissions(dst, m.permissions());
            if let (Ok(t), Ok(f)) = (m.modified(), File::open(dst)) {
                let _ = f.set_modified(t);
            }
        }
        if self.op == Op::Move {
            self.remove_dirs.push(src.into());
        }
    }

    /// Chunked copy into a temp name, then rename: a crash never leaves a half file under the real name.
    fn copy_file(&mut self, src: &Path, dst: &Path, meta: &fs::Metadata) -> io::Result<()> {
        let tmp = dst.with_file_name(format!(".{}.cmdr-part", name(dst)));
        let r = (|| {
            let mut r = File::open(src)?;
            let mut w = File::create(&tmp)?;
            self.buf.resize(1 << 20, 0);
            loop {
                if self.cancelled() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let n = r.read(&mut self.buf)?;
                if n == 0 {
                    break;
                }
                w.write_all(&self.buf[..n])?;
                self.bytes += n as u64;
                self.progress(false);
            }
            let mut times = FileTimes::new();
            if let Ok(t) = meta.modified() {
                times = times.set_modified(t);
            }
            if let Ok(t) = meta.accessed() {
                times = times.set_accessed(t);
            }
            w.set_times(times)?;
            w.set_permissions(meta.permissions())?;
            drop(w);
            fs::rename(&tmp, dst)
        })();
        if r.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        r
    }

    fn delete(&mut self, p: &Path) {
        if self.cancelled() {
            return;
        }
        self.current = name(p);
        let is_dir = fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
        if is_dir {
            if let Ok(rd) = fs::read_dir(p) {
                for e in rd.flatten() {
                    self.delete(&e.path());
                }
            }
        }
        let r = if is_dir { fs::remove_dir(p) } else { fs::remove_file(p) };
        match r {
            Ok(()) => self.item(p, Status::Done, None),
            Err(e) => self.item(p, Status::Failed, Some(e.to_string())),
        }
    }
}

fn next_id() -> usize {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    N.fetch_add(1, Relaxed)
}

fn name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

#[cfg(unix)]
fn copy_link(src: &Path, dst: &Path) -> io::Result<()> {
    let target = fs::read_link(src)?;
    if fs::symlink_metadata(dst).is_ok() {
        fs::remove_file(dst)?;
    }
    std::os::unix::fs::symlink(target, dst)
}
#[cfg(not(unix))]
fn copy_link(src: &Path, dst: &Path) -> io::Result<()> {
    fs::copy(src, dst).map(|_| ()) // ponytail: follows the link on Windows; recreate junctions if anyone asks
}

/// (bytes, entries) under `p` including `p`, not following symlinks.
pub fn scan(p: &Path) -> (u64, u64) {
    let (mut bytes, mut n) = (0, 0);
    let mut stack = vec![p.to_path_buf()];
    while let Some(p) = stack.pop() {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        n += 1;
        if m.is_dir() {
            if let Ok(rd) = fs::read_dir(&p) {
                stack.extend(rd.flatten().map(|e| e.path()));
            }
        } else {
            bytes += m.len();
        }
    }
    (bytes, n)
}

/// `a.txt` -> `a (2).txt`, `a (3).txt`, ...
pub fn unique_name(p: &Path) -> PathBuf {
    let file = name(p);
    let (stem, ext) = match file.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !p.is_dir() => (s.to_string(), format!(".{e}")),
        _ => (file.clone(), String::new()),
    };
    (2..)
        .map(|i| p.with_file_name(format!("{stem} ({i}){ext}")))
        .find(|c| fs::symlink_metadata(c).is_err())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Temp dir removed on drop.
    struct TempDir(PathBuf);
    impl TempDir {
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn tempdir_in(base: impl AsRef<Path>) -> io::Result<TempDir> {
        let p = base.as_ref().join(format!("cmdr-test-{}-{}", std::process::id(), next_id()));
        fs::create_dir_all(&p)?;
        Ok(TempDir(p))
    }
    fn tempdir() -> TempDir {
        tempdir_in(std::env::temp_dir()).unwrap()
    }

    fn wait(h: &Handle) -> Vec<Event> {
        let mut v = Vec::new();
        while let Ok(e) = h.events.recv_blocking() {
            let done = matches!(e, Event::Finished { .. });
            v.push(e);
            if done {
                break;
            }
        }
        v
    }

    fn conflict(h: &Handle) -> usize {
        loop {
            if let Event::Conflict { id, .. } = h.events.recv_blocking().unwrap() {
                return id;
            }
        }
    }

    #[test]
    fn copy_tree_keeps_mtime() {
        let t = tempdir();
        let (src, dst) = (t.path().join("src"), t.path().join("dst"));
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::create_dir(&dst).unwrap();
        fs::write(src.join("sub/a.txt"), "hello").unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        File::options().write(true).open(src.join("sub/a.txt")).unwrap().set_modified(old).unwrap();
        wait(&start(Op::Copy, vec![src.clone()], Some(dst.clone())));
        let out = dst.join("src/sub/a.txt");
        assert_eq!(fs::read_to_string(&out).unwrap(), "hello");
        assert_eq!(fs::metadata(&out).unwrap().modified().unwrap(), old);
        assert!(src.join("sub/a.txt").exists());
    }

    #[test]
    fn conflict_does_not_block_other_files_then_keep_both() {
        let t = tempdir();
        let (src, dst) = (t.path().join("src"), t.path().join("dst"));
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("a.txt"), "new").unwrap();
        fs::write(src.join("b.txt"), "b").unwrap();
        fs::write(dst.join("a.txt"), "old").unwrap();
        let h = start(Op::Copy, vec![src.join("a.txt"), src.join("b.txt")], Some(dst.clone()));
        let id = conflict(&h);
        // b.txt goes on while a.txt waits for an answer
        let t0 = Instant::now();
        while !dst.join("b.txt").exists() {
            assert!(t0.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
        h.answers.send_blocking(Answer { id, res: Resolution::KeepBoth, all: false }).unwrap();
        wait(&h);
        assert_eq!(fs::read_to_string(dst.join("a.txt")).unwrap(), "old");
        assert_eq!(fs::read_to_string(dst.join("a (2).txt")).unwrap(), "new");
    }

    #[test]
    fn overwrite_and_skip_all() {
        let t = tempdir();
        let (src, dst) = (t.path().join("src"), t.path().join("dst"));
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();
        for f in ["a", "b", "c"] {
            fs::write(src.join(f), "new").unwrap();
            fs::write(dst.join(f), "old").unwrap();
        }
        let h = start(Op::Copy, vec![src.join("a")], Some(dst.clone()));
        let id = conflict(&h);
        h.answers.send_blocking(Answer { id, res: Resolution::Overwrite, all: false }).unwrap();
        wait(&h);
        assert_eq!(fs::read_to_string(dst.join("a")).unwrap(), "new");

        let h = start(Op::Copy, vec![src.join("b"), src.join("c")], Some(dst.clone()));
        let id = conflict(&h);
        h.answers.send_blocking(Answer { id, res: Resolution::Skip, all: true }).unwrap();
        wait(&h);
        assert_eq!(fs::read_to_string(dst.join("b")).unwrap(), "old");
        assert_eq!(fs::read_to_string(dst.join("c")).unwrap(), "old");
        assert_eq!(fs::read_dir(&dst).unwrap().count(), 3);
    }

    #[test]
    fn cancel_leaves_no_partial_file() {
        let t = tempdir();
        let (src, dst) = (t.path().join("big"), t.path().join("dst"));
        fs::create_dir(&dst).unwrap();
        fs::write(&src, vec![7u8; 3 << 20]).unwrap();
        let h = start(Op::Copy, vec![src.clone()], Some(dst.clone()));
        h.cancel.store(true, Relaxed);
        let ev = wait(&h);
        assert!(matches!(ev.last(), Some(Event::Finished { .. })));
        // either finished before the flag landed (whole file) or nothing at all; never a part
        let names: Vec<_> = fs::read_dir(&dst).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(names.iter().all(|n| !n.to_string_lossy().ends_with(".cmdr-part")));
        if let Ok(m) = fs::metadata(dst.join("big")) {
            assert_eq!(m.len(), 3 << 20);
        }
    }

    #[test]
    fn move_merges_and_removes_source() {
        let t = tempdir();
        let (src, dst) = (t.path().join("d"), t.path().join("dst"));
        fs::create_dir_all(src.join("x")).unwrap();
        fs::create_dir_all(dst.join("d/x")).unwrap();
        fs::write(src.join("x/f"), "1").unwrap();
        wait(&start(Op::Move, vec![src.clone()], Some(dst.clone())));
        assert_eq!(fs::read_to_string(dst.join("d/x/f")).unwrap(), "1");
        assert!(!src.exists());
    }

    /// Move across volumes = copy + delete. Runs only where /dev/shm is a different device.
    #[cfg(unix)]
    #[test]
    fn move_across_volumes() {
        use std::os::unix::fs::MetadataExt;
        let t = tempdir();
        let Ok(shm) = tempdir_in("/dev/shm") else { return };
        if fs::metadata(t.path()).unwrap().dev() == fs::metadata(shm.path()).unwrap().dev() {
            return;
        }
        let src = t.path().join("m");
        fs::create_dir_all(src.join("in")).unwrap();
        fs::write(src.join("in/f"), "x").unwrap();
        wait(&start(Op::Move, vec![src.clone()], Some(shm.path().into())));
        assert_eq!(fs::read_to_string(shm.path().join("m/in/f")).unwrap(), "x");
        assert!(!src.exists());
    }

    #[test]
    fn delete_recursive() {
        let t = tempdir();
        let d = t.path().join("d");
        fs::create_dir_all(d.join("a/b")).unwrap();
        fs::write(d.join("a/b/f"), "x").unwrap();
        wait(&start(Op::Delete, vec![d.clone()], None));
        assert!(!d.exists());
    }

    #[test]
    fn unique_names() {
        let t = tempdir();
        let p = t.path().join("a.tar.gz");
        fs::write(&p, "").unwrap();
        assert_eq!(unique_name(&p).file_name().unwrap(), "a.tar (2).gz");
    }
}
