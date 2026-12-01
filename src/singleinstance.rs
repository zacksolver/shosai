//! One window per Hyprland workspace: a second launch on a workspace that already has a
//! Shosai V2 window hands its files to that window and exits. Same scheme as the Qt app:
//! ask Hyprland's socket for the active workspace and the clients on it, then talk to the
//! other window's own socket ($XDG_RUNTIME_DIR/shosai-v2-<pid>.sock).

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

pub const APP_ID: &str = "shosai-v2";

fn runtime_dir() -> PathBuf {
    std::env::var("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir())
}

pub fn socket_path(pid: u32) -> PathBuf {
    runtime_dir().join(format!("{APP_ID}-{pid}.sock"))
}

fn hypr_request(cmd: &str) -> Option<String> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let path = runtime_dir().join("hypr").join(sig).join(".socket.sock");
    let mut s = UnixStream::connect(path).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(300))).ok()?;
    s.set_write_timeout(Some(Duration::from_millis(300))).ok()?;
    s.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

/// The pid of another Shosai V2 window on `workspace`, from Hyprland's client list.
pub fn pick_window(clients_json: &str, workspace: i64, own_pid: u32) -> Option<u32> {
    let v: serde_json::Value = serde_json::from_str(clients_json).ok()?;
    v.as_array()?.iter().find_map(|c| {
        let class = c.get("class")?.as_str()?;
        let ws = c.get("workspace")?.get("id")?.as_i64()?;
        let pid = c.get("pid")?.as_i64()? as u32;
        (class == APP_ID && ws == workspace && pid != own_pid).then_some(pid)
    })
}

/// Sends the files to a window on this workspace. True when it took them (this process should exit).
pub fn forward(paths: &[PathBuf]) -> bool {
    let Some(ws) = hypr_request("j/activeworkspace")
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("id")?.as_i64())
    else {
        return false;
    };
    let Some(clients) = hypr_request("j/clients") else { return false };
    let Some(pid) = pick_window(&clients, ws, std::process::id()) else { return false };
    let Ok(mut s) = UnixStream::connect(socket_path(pid)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(4)));
    let list: Vec<String> = paths.iter().map(|p| crate::fileio::absolute(p).to_string_lossy().into_owned()).collect();
    let msg = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into()) + "\n";
    if s.write_all(msg.as_bytes()).is_err() {
        return false;
    }
    let mut ack = [0u8; 1];
    if s.read_exact(&mut ack).is_err() || ack[0] != b'1' {
        return false;
    }
    let reply = hypr_request(&format!("dispatch hl.dsp.focus({{window=\"pid:{pid}\"}})")).unwrap_or_default();
    if reply.trim_start().starts_with("error") || reply.contains("Invalid") || reply.is_empty() {
        let _ = hypr_request(&format!("dispatch focuswindow pid:{pid}"));
    }
    true
}

/// Listens for files from later launches; each list goes to `tx`, then `wake` is called.
pub fn listen(tx: Sender<Vec<PathBuf>>, wake: impl Fn() + Send + 'static) -> Option<PathBuf> {
    let path = socket_path(std::process::id());
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).ok()?;
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            let mut reader = BufReader::new(&stream);
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let paths: Vec<PathBuf> = serde_json::from_str::<Vec<String>>(line.trim()).unwrap_or_default().into_iter().map(PathBuf::from).collect();
            let _ = tx.send(paths);
            wake();
            let mut w = &stream;
            let _ = w.write_all(b"1");
        }
    });
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_a_window_on_the_same_workspace() {
        let j = r#"[{"class":"firefox","workspace":{"id":1},"pid":10},
                   {"class":"shosai-v2","workspace":{"id":2},"pid":11},
                   {"class":"shosai-v2","workspace":{"id":1},"pid":12},
                   {"class":"shosai-v2","workspace":{"id":1},"pid":99}]"#;
        assert_eq!(pick_window(j, 1, 99), Some(12));
        assert_eq!(pick_window(j, 3, 99), None);
        assert_eq!(pick_window(j, 2, 11), None);
    }
}
