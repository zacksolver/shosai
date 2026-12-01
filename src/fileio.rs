//! Reading a file into the editor and writing it back the way it was:
//! UTF-8 (Latin-1 when not valid UTF-8), BOM kept, CRLF kept. Saves are atomic.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Files up to this size open in the editor (a rope keeps edits fast at any length); larger ones, or binary, open in the read-only large-file view.
pub const EDIT_LIMIT: u64 = 256 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Format {
    pub crlf: bool,
    pub latin1: bool,
    pub bom: bool,
}

impl Format {
    pub fn encoding_name(&self) -> &'static str {
        if self.latin1 { "Latin-1" } else { "UTF-8" }
    }
    pub fn line_ending_name(&self) -> &'static str {
        if self.crlf { "CRLF" } else { "LF" }
    }
}

/// A NUL byte in the first 64 KiB.
pub fn looks_binary(bytes: &[u8]) -> bool {
    memchr::memchr(0, &bytes[..bytes.len().min(64 * 1024)]).is_some()
}

/// Bytes → editor text ('\n' only) and how to write it back.
pub fn decode(bytes: &[u8]) -> (String, Format) {
    let mut f = Format::default();
    let mut b = bytes;
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        f.bom = true;
        b = &b[3..];
    }
    let mut text = match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => {
            f.latin1 = true;
            f.bom = false;
            b.iter().map(|&c| c as char).collect()
        }
    };
    if memchr::memmem::find(text.as_bytes(), b"\r\n").is_some() {
        f.crlf = true;
        text = text.replace("\r\n", "\n");
    }
    (text, f)
}

pub fn encode(text: &str, f: Format) -> (Vec<u8>, Format) {
    let mut f = f;
    let body: std::borrow::Cow<str> = if f.crlf { text.replace('\n', "\r\n").into() } else { text.into() };
    // Latin-1 stays Latin-1 only while every char fits; otherwise it becomes UTF-8.
    if f.latin1 && body.chars().all(|c| (c as u32) < 256) {
        return (body.chars().map(|c| c as u8).collect(), f);
    }
    f.latin1 = false;
    let mut out = Vec::with_capacity(body.len() + 3);
    if f.bom {
        out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    out.extend_from_slice(body.as_bytes());
    (out, f)
}

/// Writes to a temp file in the same folder, syncs, then renames over the target.
/// The target's permissions are kept.
pub fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.shosai-{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        if let Ok(meta) = std::fs::metadata(path) {
            let _ = std::fs::set_permissions(&tmp, meta.permissions());
        }
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// "New text file.txt", or "New text file 2.txt", … — the first free name in `folder`.
pub fn free_new_file_path(folder: &Path) -> PathBuf {
    let first = folder.join("New text file.txt");
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| folder.join(format!("New text file {n}.txt")))
        .find(|p| !p.exists())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_formats() {
        for raw in [
            &b"a\r\nb\r\n"[..],
            &b"\xEF\xBB\xBFhi\n"[..],
            &b"caf\xE9\n"[..],
            &b"plain\nlf"[..],
        ] {
            let (text, f) = decode(raw);
            assert!(!text.contains('\r'));
            let (back, _) = encode(&text, f);
            assert_eq!(back, raw);
        }
        let (t, f) = decode(b"caf\xE9");
        assert!(f.latin1);
        assert_eq!(t, "café");
        // A char beyond Latin-1 turns the file into UTF-8.
        let (b, f2) = encode("€", f);
        assert!(!f2.latin1);
        assert_eq!(b, "€".as_bytes());
    }

    #[test]
    fn atomic_write_replaces_and_keeps_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("shosai-v2-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.sh");
        std::fs::write(&p, "old").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        atomic_write(&p, b"new").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"new");
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(free_new_file_path(&dir), dir.join("New text file.txt"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
