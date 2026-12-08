//! The local file system: listing, metadata, sorting and the small blocking operations the UI needs.
//! Everything that touches the disk outside the task engine goes through here, so archives and
//! remote sources can later come in behind one interface (see ARCHITECTURE.md).

use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Document,
    Archive,
    Image,
    Code,
    Media,
    Other,
}

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_link: bool,
    pub hidden: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub perms: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SortBy {
    #[default]
    Name,
    Size,
    Perms,
    Modified,
}

/// Blocking: call only from a background thread.
pub fn read_dir(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        let lmeta = e.metadata().ok();
        let is_link = lmeta.as_ref().is_some_and(|m| m.file_type().is_symlink());
        let meta = if is_link { fs::metadata(&path).ok().or(lmeta) } else { lmeta };
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        out.push(Entry {
            hidden: name.starts_with('.') || meta.as_ref().is_some_and(os_hidden),
            size: meta.as_ref().map_or(0, |m| if is_dir { 0 } else { m.len() }),
            modified: meta.as_ref().and_then(|m| m.modified().ok()),
            perms: meta.as_ref().map_or_else(String::new, |m| perms(m, is_link)),
            kind: if is_dir { Kind::Folder } else { kind(&name) },
            name,
            path,
            is_dir,
            is_link,
        });
    }
    Ok(out)
}

/// Windows: hidden or system attribute. macOS: hidden from Finder (UF_HIDDEN).
#[cfg(windows)]
fn os_hidden(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & (0x2 | 0x4) != 0
}
#[cfg(target_os = "macos")]
fn os_hidden(m: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    m.st_flags() & 0x8000 != 0
}
#[cfg(not(any(windows, target_os = "macos")))]
fn os_hidden(_: &fs::Metadata) -> bool {
    false
}

#[cfg(unix)]
fn perms(m: &fs::Metadata, link: bool) -> String {
    use std::os::unix::fs::PermissionsExt;
    let mode = m.permissions().mode();
    let mut s = String::from(if link { "l" } else if m.is_dir() { "d" } else { "-" });
    for shift in [6, 3, 0] {
        let b = (mode >> shift) & 7;
        s.push(if b & 4 != 0 { 'r' } else { '-' });
        s.push(if b & 2 != 0 { 'w' } else { '-' });
        s.push(if b & 1 != 0 { 'x' } else { '-' });
    }
    s
}
#[cfg(windows)]
fn perms(m: &fs::Metadata, _link: bool) -> String {
    use std::os::windows::fs::MetadataExt;
    let a = m.file_attributes();
    [(0x1, 'R'), (0x2, 'H'), (0x4, 'S'), (0x20, 'A')]
        .iter()
        .map(|&(bit, c)| if a & bit != 0 { c } else { '-' })
        .collect()
}
#[cfg(not(any(unix, windows)))]
fn perms(_: &fs::Metadata, _link: bool) -> String {
    String::new()
}

pub fn kind(name: &str) -> Kind {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "7z" | "rar" | "iso" | "rpm"
        | "deb" | "cab" | "jar" | "lz" | "lzma" | "dmg" => Kind::Archive,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "tif" | "tiff"
        | "avif" | "heic" => Kind::Image,
        "rs" | "java" | "kt" | "kts" | "js" | "ts" | "tsx" | "jsx" | "py" | "c" | "h" | "cpp"
        | "hpp" | "cc" | "go" | "rb" | "sh" | "bash" | "fish" | "json" | "toml" | "yaml"
        | "yml" | "xml" | "html" | "css" | "scss" | "sql" | "gradle" | "lua" | "php" | "cs"
        | "swift" | "dart" | "zig" | "vue" | "ps1" | "bat" => Kind::Code,
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" | "aac" | "mp4" | "mkv" | "avi"
        | "mov" | "webm" | "wmv" => Kind::Media,
        "txt" | "md" | "log" | "csv" | "ini" | "cfg" | "conf" | "pdf" | "doc" | "docx"
        | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "epub" => Kind::Document,
        _ => Kind::Other,
    }
}

/// `file2 < file10`, case-insensitive; ties broken by exact compare so the order is total.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.next_if(char::is_ascii_digit) {
                        s.push(c);
                    }
                    s
                };
                let (n, m) = (take(&mut x), take(&mut y));
                let (tn, tm) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = tn.len().cmp(&tm.len()).then_with(|| tn.cmp(tm));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

pub fn sort(entries: &mut [Entry], by: SortBy, asc: bool) {
    entries.sort_by(|a, b| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            let o = match by {
                SortBy::Name => Ordering::Equal,
                SortBy::Size => a.size.cmp(&b.size),
                SortBy::Perms => a.perms.cmp(&b.perms),
                SortBy::Modified => a.modified.cmp(&b.modified),
            }
            .then_with(|| natural_cmp(&a.name, &b.name));
            if asc { o } else { o.reverse() }
        })
    });
}

/// What the user typed as a path: `~` is home, a relative path starts at `base`.
pub fn resolve(base: &Path, input: &str) -> PathBuf {
    let p = match input.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            dirs::home_dir().unwrap_or_default().join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(input),
    };
    base.join(p) // an absolute `p` replaces `base`
}

/// One file name: not empty, not `.` or `..`, no path separator.
pub fn valid_name(name: &str) -> bool {
    let sep = if cfg!(windows) { &['/', '\\'][..] } else { &['/'][..] };
    !name.is_empty() && name != "." && name != ".." && !name.contains(sep)
}

/// Blocking. Rename that never replaces an existing name.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

/// Blocking. An empty new file, or a folder with its parents.
pub fn create(path: &Path, dir: bool) -> io::Result<()> {
    if dir { fs::create_dir_all(path) } else { fs::File::create_new(path).map(|_| ()) }
}

/// Blocking.
pub fn is_dir(path: &Path) -> io::Result<bool> {
    fs::metadata(path).map(|m| m.is_dir())
}

pub fn human_size(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{n} B") } else { format!("{v:.1} {}", U[i]) }
}

pub fn fmt_time(t: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string()
}

pub struct Disk {
    pub mount: PathBuf,
    pub label: String,
    pub free: u64,
    pub total: u64,
}

/// Blocking.
pub fn disks() -> Vec<Disk> {
    let list = sysinfo::Disks::new_with_refreshed_list();
    let mut v: Vec<Disk> = list
        .list()
        .iter()
        .map(|d| Disk {
            mount: d.mount_point().to_path_buf(),
            label: d.name().to_string_lossy().into_owned(),
            free: d.available_space(),
            total: d.total_space(),
        })
        .collect();
    v.sort_by(|a, b| a.mount.cmp(&b.mount));
    v.dedup_by(|a, b| a.mount == b.mount);
    v
}

/// Blocking. Free space of the volume holding `path` (longest mount-point prefix).
pub fn free_space(path: &Path) -> Option<u64> {
    disks()
        .into_iter()
        .filter(|d| path.starts_with(&d.mount))
        .max_by_key(|d| d.mount.as_os_str().len())
        .map(|d| d.free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["file10", "File2", "file1", "a", "file02", "B"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["a", "B", "file1", "File2", "file02", "file10"]);
    }

    #[test]
    fn typed_paths_and_names() {
        let base = Path::new("/data/work");
        assert_eq!(resolve(base, "sub/x"), Path::new("/data/work/sub/x"));
        assert_eq!(resolve(base, "/etc"), Path::new("/etc"));
        assert_eq!(resolve(base, "~/a"), dirs::home_dir().unwrap().join("a"));
        assert!(valid_name("a.txt") && valid_name(".bashrc"));
        assert!(!valid_name("") && !valid_name("..") && !valid_name("a/b"));
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1536), "1.5 KB");
    }
}
