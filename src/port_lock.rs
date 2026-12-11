//! One active Controller per MIDI In port, across processes (SPEC §5.2.3,
//! ARCHITECTURE decision 20).
//!
//! Bitwig may run plugin instances in separate processes, so a
//! process-local singleton is not enough. A lock file per port under
//! `~/.cache/megafm-ctl/locks/` holds `pid:instance` of the holder; a second
//! instance that finds a live holder refuses to open the port and says so.
//! A stale lock (holder process gone) is taken over.
//!
//! Runs on the background thread only (file I/O).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static INSTANCE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Identity of this plugin instance: process id + a per-process counter,
/// so two instances in one process are still distinct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub pid: u32,
    pub instance: u64,
}

impl Owner {
    pub fn new() -> Self {
        Self {
            pid: std::process::id(),
            instance: INSTANCE_COUNTER.fetch_add(1, Ordering::Relaxed) + 1,
        }
    }

    fn encode(&self) -> String {
        format!("{}:{}", self.pid, self.instance)
    }

    fn decode(s: &str) -> Option<Self> {
        let (pid, inst) = s.trim().split_once(':')?;
        Some(Self {
            pid: pid.parse().ok()?,
            instance: inst.parse().ok()?,
        })
    }
}

impl Default for Owner {
    fn default() -> Self {
        Self::new()
    }
}

/// Is a process with this id alive? `kill(pid, 0)` succeeds, or fails with
/// EPERM (alive but not ours). ESRCH means gone.
fn process_alive(pid: u32) -> bool {
    // SAFETY: signal 0 delivers nothing; it only checks.
    let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

pub fn default_dir() -> PathBuf {
    let home = std::env::var_os("HOME").unwrap_or_else(|| ".".into());
    PathBuf::from(home).join(".cache/megafm-ctl/locks")
}

fn lock_path(dir: &Path, port_id: &str) -> PathBuf {
    let safe: String = port_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    dir.join(format!("{safe}.lock"))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Acquire {
    /// The lock is ours (fresh, re-acquired, or taken over from a dead holder).
    Ours,
    /// Another live instance holds it.
    HeldBy(Owner),
}

/// A held lock; removes its file on drop.
#[derive(Debug)]
pub struct PortLock {
    path: PathBuf,
    owner: Owner,
}

impl PortLock {
    /// Try to take the lock for `port_id` in `dir`.
    pub fn acquire(dir: &Path, port_id: &str, owner: Owner) -> std::io::Result<Result<PortLock, Owner>> {
        fs::create_dir_all(dir)?;
        let path = lock_path(dir, port_id);
        if let Ok(existing) = fs::read_to_string(&path) {
            if let Some(holder) = Owner::decode(&existing) {
                if holder != owner && process_alive(holder.pid) {
                    return Ok(Err(holder));
                }
            }
        }
        fs::write(&path, owner.encode())?;
        Ok(Ok(PortLock { path, owner }))
    }

    pub fn owner(&self) -> Owner {
        self.owner
    }
}

impl Drop for PortLock {
    fn drop(&mut self) {
        // Only remove it if it is still ours (a takeover after our death is
        // not our file any more).
        if let Ok(s) = fs::read_to_string(&self.path) {
            if Owner::decode(&s) == Some(self.owner) {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        // Its own counter: INSTANCE_COUNTER is bumped by Owner::new() from
        // both tests, which run in parallel, so two tests could share a dir
        // and one's remove_dir_all would race the other's write (seen on
        // macOS as EINVAL from fs::write).
        static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
        let d = std::env::temp_dir().join(format!(
            "megafm-port-lock-{}-{}",
            std::process::id(),
            TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn second_instance_is_refused_while_the_first_lives() {
        let dir = tmp();
        let a = Owner::new();
        let b = Owner::new();
        let lock = PortLock::acquire(&dir, "USB MIDI Device Port 1", a).unwrap().unwrap();
        assert_eq!(PortLock::acquire(&dir, "USB MIDI Device Port 1", b).unwrap().err(), Some(a));
        // Same owner may re-acquire (reopen after a poll).
        assert!(PortLock::acquire(&dir, "USB MIDI Device Port 1", a).unwrap().is_ok());
        // A different port is free.
        assert!(PortLock::acquire(&dir, "Port 2", b).unwrap().is_ok());
        drop(lock);
        assert!(PortLock::acquire(&dir, "USB MIDI Device Port 1", b).unwrap().is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dead_holder_is_taken_over_and_release_only_removes_our_own_file() {
        let dir = tmp();
        fs::create_dir_all(&dir).unwrap();
        let path = lock_path(&dir, "p");
        // pid 1 is alive on every Unix and never ours; a huge pid is not.
        fs::write(&path, "4000000000:1").unwrap();
        let me = Owner::new();
        let lock = PortLock::acquire(&dir, "p", me).unwrap().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), me.encode());
        // Someone else took the file over (as after our crash): drop must not delete theirs.
        fs::write(&path, "1:7").unwrap();
        drop(lock);
        assert!(path.exists());
        let other = Owner::decode(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(other, Owner { pid: 1, instance: 7 });
        // And a live foreign holder (pid 1) refuses us.
        assert_eq!(PortLock::acquire(&dir, "p", me).unwrap().err(), Some(other));
        let _ = fs::remove_dir_all(&dir);
    }
}
