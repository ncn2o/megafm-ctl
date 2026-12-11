//! Append-only file logger for hardware sessions, off unless the environment
//! variable `MEGAFM_CTL_LOG` is set (ARCHITECTURE decision 12).
//!
//! `MEGAFM_CTL_LOG=1` writes `~/.cache/megafm-ctl/megafm-ctl.log`; any other
//! value is taken as the file path. Bitwig must be launched from a shell that
//! has the variable, since plugin host processes inherit its environment —
//! launching it from the Dock silently logs nothing, which cost two hardware
//! sessions on 2026-09-09. So the file `~/.cache/megafm-ctl/enable-log` turns
//! logging on as well, with no environment to lose: `touch` it before a
//! session, delete it after. The variable still wins when both are present.
//!
//! **Never call this from `process()`** (SPEC §9). Callers are the midir
//! callback thread, the nih-plug background thread and the GUI thread.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

struct Sink {
    file: Option<Mutex<File>>,
    path: Option<PathBuf>,
    t0: Instant,
}

static SINK: OnceLock<Sink> = OnceLock::new();

fn sink() -> &'static Sink {
    SINK.get_or_init(|| {
        let t0 = Instant::now();
        let home = std::env::var_os("HOME").unwrap_or_else(|| ".".into());
        let default_dir = PathBuf::from(&home).join(".cache/megafm-ctl");
        let setting = std::env::var_os("MEGAFM_CTL_LOG").or_else(|| {
            // No environment (a Dock launch): the marker file enables logging.
            default_dir.join("enable-log").exists().then(|| "1".into())
        });
        let Some(setting) = setting else {
            return Sink {
                file: None,
                path: None,
                t0,
            };
        };
        let path = if setting == "1" || setting.is_empty() {
            default_dir.join("megafm-ctl.log")
        } else {
            PathBuf::from(setting)
        };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok()
            .map(Mutex::new);
        Sink {
            file,
            path: Some(path),
            t0,
        }
    })
}

/// Whether logging is active (the variable was set, or the marker file exists).
pub fn enabled() -> bool {
    sink().file.is_some()
}

/// Where the log is being written, if anywhere.
pub fn path() -> Option<&'static std::path::Path> {
    sink().path.as_deref()
}

/// Write one line: `<unix secs> +<secs since first log> [<thread>] <msg>`.
pub fn write(args: fmt::Arguments<'_>) {
    let s = sink();
    let Some(file) = &s.file else { return };
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let rel = s.t0.elapsed().as_secs_f64();
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("?");
    let line = format!("{wall:.3} +{rel:9.3} [{name}] {args}\n");
    if let Ok(mut f) = file.lock() {
        let _ = f.write_all(line.as_bytes());
        let _ = f.flush();
    }
}

#[macro_export]
macro_rules! ctl_log {
    ($($arg:tt)*) => {
        $crate::log::write(format_args!($($arg)*))
    };
}
