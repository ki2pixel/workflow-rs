//! Suivi des sous-processus longs et arrêt propre sur signal.
//!
//! Le serveur tue le groupe de processus du CLI, mais un lancement manuel
//! `workflow-cli stepN run` peut recevoir `SIGTERM` seul. Les étapes 1 à 4
//! enregistrent donc leurs enfants (`ffmpeg`, `unrar`) afin qu'un gestionnaire
//! de signal puisse les terminer avant que le CLI ne quitte.
//!
//! Le gestionnaire de signal ne fait que poser un octet dans un tube
//! (opération sûre en contexte de signal). Un thread dédié envoie `SIGTERM`
//! aux groupes d'enfants, attend une fin gracieuse puis escalade en `SIGKILL`
//! avant de quitter avec le code `128 + signal`.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
#[cfg(unix)]
use std::time::{Duration, Instant};

pub const MAX_TRACKED_CHILDREN: usize = 64;
#[cfg(unix)]
const TERMINATION_GRACE: Duration = Duration::from_secs(5);

static CHILD_PIDS: [AtomicI32; MAX_TRACKED_CHILDREN] =
    [const { AtomicI32::new(0) }; MAX_TRACKED_CHILDREN];
static HANDLER_INSTALLED: AtomicBool = AtomicBool::new(false);
#[cfg(unix)]
static SIGNAL_WRITE_FD: AtomicI32 = AtomicI32::new(-1);

/// Réserve un emplacement pour un PID enfant. Le `Drop` libère l'emplacement.
pub struct ChildGuard {
    slot: usize,
}

impl ChildGuard {
    pub fn register(pid: u32) -> Option<Self> {
        if pid == 0 {
            return None;
        }
        for (slot, cell) in CHILD_PIDS.iter().enumerate() {
            if cell
                .compare_exchange(0, pid as i32, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                return Some(Self { slot });
            }
        }
        tracing::warn!(
            pid,
            "plus d'emplacement libre pour suivre un sous-processus long"
        );
        None
    }

    pub fn pid(&self) -> u32 {
        CHILD_PIDS[self.slot].load(Ordering::SeqCst).max(0) as u32
    }

    pub fn terminate(&self, signal: i32) {
        terminate_pid(self.pid(), signal);
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        CHILD_PIDS[self.slot].store(0, Ordering::SeqCst);
    }
}

fn terminate_pid(pid: u32, signal: i32) {
    if pid == 0 {
        return;
    }
    #[cfg(unix)]
    unsafe {
        let pid = pid as libc::pid_t;
        // Les enfants longs sont lancés dans leur propre groupe quand c'est
        // possible ; signaler aussi le PID direct couvre les appels qui ne
        // créent pas de groupe dédié.
        libc::kill(-pid, signal);
        libc::kill(pid, signal);
    }
    #[cfg(not(unix))]
    let _ = (pid, signal);
}

fn terminate_registered(signal: i32) {
    for cell in CHILD_PIDS.iter() {
        let pid = cell.load(Ordering::SeqCst);
        if pid > 0 {
            terminate_pid(pid as u32, signal);
        }
    }
}

fn registered_pids() -> Vec<u32> {
    CHILD_PIDS
        .iter()
        .filter_map(|cell| {
            let pid = cell.load(Ordering::SeqCst);
            (pid > 0).then_some(pid as u32)
        })
        .collect()
}

#[cfg(unix)]
fn target_exists(target: libc::pid_t) -> bool {
    let result = unsafe { libc::kill(target, 0) };
    if result == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(unix)]
fn pid_or_group_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let pid = pid as libc::pid_t;
    // Un enfant direct terminé mais non reaped reste un zombie visible de
    // `kill(pid, 0)` : le reap ici évite d'attendre toute la grâce avant
    // l'escalade sur un arrêt pourtant propre.
    let mut status = 0;
    let waited = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
    let direct_alive = waited != pid && target_exists(pid);
    direct_alive || target_exists(-pid)
}

#[cfg(unix)]
fn terminate_pids_with_grace(pids: &[u32], grace: Duration) {
    if pids.is_empty() {
        return;
    }
    for &pid in pids {
        terminate_pid(pid, libc::SIGTERM);
    }
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        if pids.iter().all(|&pid| !pid_or_group_alive(pid)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    for &pid in pids {
        terminate_pid(pid, libc::SIGKILL);
    }
}

/// Installe le gestionnaire `SIGTERM`/`SIGINT`. À n'appeler que pour les
/// étapes qui n'ont pas déjà leur propre gestionnaire (STEP8 en possède un).
pub fn install_shutdown_handler() {
    if HANDLER_INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    #[cfg(unix)]
    {
        let mut fds = [0 as libc::c_int; 2];
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            tracing::warn!(
                error = %std::io::Error::last_os_error(),
                "création du tube de signaux impossible"
            );
            HANDLER_INSTALLED.store(false, Ordering::SeqCst);
            return;
        }
        for fd in fds {
            unsafe {
                libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            }
        }
        SIGNAL_WRITE_FD.store(fds[1], Ordering::SeqCst);
        let read_fd = fds[0];
        let spawned = std::thread::Builder::new()
            .name("workflow-signals".into())
            .spawn(move || {
                let mut byte = 0_u8;
                loop {
                    let read = unsafe {
                        libc::read(
                            read_fd,
                            &mut byte as *mut u8 as *mut libc::c_void,
                            1 as libc::size_t,
                        )
                    };
                    if read == 1 {
                        break;
                    }
                    if read < 0
                        && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR)
                    {
                        continue;
                    }
                    return;
                }
                let signal = i32::from(byte);
                let pids = registered_pids();
                terminate_pids_with_grace(&pids, TERMINATION_GRACE);
                // Les fichiers `.part`/`.tmp` résiduels sont purgés au
                // démarrage suivant.
                unsafe {
                    libc::_exit(128 + signal);
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "démarrage du thread de signaux impossible");
            SIGNAL_WRITE_FD.store(-1, Ordering::SeqCst);
            unsafe {
                libc::close(read_fd);
                libc::close(fds[1]);
            }
            HANDLER_INSTALLED.store(false, Ordering::SeqCst);
            return;
        }
        unsafe {
            libc::signal(
                libc::SIGTERM,
                handle_signal as *const () as libc::sighandler_t,
            );
            libc::signal(
                libc::SIGINT,
                handle_signal as *const () as libc::sighandler_t,
            );
        }
    }
}

#[cfg(unix)]
extern "C" fn handle_signal(signal: libc::c_int) {
    let fd = SIGNAL_WRITE_FD.load(Ordering::SeqCst);
    if fd >= 0 {
        let byte = signal as u8;
        let written = unsafe {
            libc::write(
                fd,
                &byte as *const u8 as *const libc::c_void,
                1 as libc::size_t,
            )
        };
        if written == 1 {
            return;
        }
    }
    terminate_registered(libc::SIGTERM);
    unsafe {
        libc::_exit(128 + signal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[cfg(unix)]
    #[test]
    #[allow(clippy::zombie_processes)] // le test tue et attend l'enfant sur chaque chemin
    fn given_registered_child_when_terminated_then_it_exits() {
        let mut child = Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let guard = ChildGuard::register(child.id()).unwrap();
        assert_eq!(guard.pid(), child.id());
        guard.terminate(libc::SIGTERM);
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if child.try_wait().unwrap().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        panic!("le sous-processus enregistré a survécu à SIGTERM");
    }

    #[cfg(unix)]
    #[test]
    #[allow(clippy::zombie_processes)] // kill/wait best-effort avant les assertions
    fn given_child_guard_dropped_when_new_child_registered_then_slot_reused() {
        let mut child = Command::new("sleep")
            .arg("5")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        {
            let guard = ChildGuard::register(pid).unwrap();
            assert_eq!(guard.pid(), pid);
        }
        let guard = ChildGuard::register(pid).unwrap();
        assert_eq!(guard.pid(), pid);
        let _ = child.kill();
        let _ = child.wait();
    }

    #[cfg(unix)]
    #[test]
    #[allow(clippy::zombie_processes)] // le test tue et attend les deux processus
    fn given_process_group_when_terminated_then_descendant_stops() {
        use std::os::unix::process::CommandExt;

        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("grandchild.pid");
        let mut command = Command::new("sh");
        command
            .args([
                "-c",
                "sleep 30 & echo $! > \"$1\"; wait",
                "sh",
                pid_file.to_str().unwrap(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command.process_group(0);
        let mut child = command.spawn().unwrap();
        let guard = ChildGuard::register(child.id()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let grandchild = loop {
            if let Ok(text) = std::fs::read_to_string(&pid_file) {
                if let Ok(pid) = text.trim().parse::<u32>() {
                    break pid;
                }
            }
            assert!(Instant::now() < deadline, "PID du petit-enfant absent");
            std::thread::sleep(Duration::from_millis(20));
        };
        guard.terminate(libc::SIGTERM);
        while Instant::now() < deadline {
            if child.try_wait().unwrap().is_some() && !pid_or_group_alive(grandchild) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        let _ = child.wait();
        panic!("le groupe enfant a survécu à SIGTERM");
    }

    #[cfg(unix)]
    #[test]
    #[allow(clippy::zombie_processes)] // le test attend l'enfant après l'escalade
    fn given_child_ignoring_sigterm_when_grace_expires_then_sigkill_is_sent() {
        use std::os::unix::process::CommandExt;
        use std::os::unix::process::ExitStatusExt;

        let dir = tempfile::tempdir().unwrap();
        let ready = dir.path().join("ready");
        let mut command = Command::new("sh");
        command
            .args([
                "-c",
                "trap '' TERM; : > \"$1\"; while :; do sleep 1; done",
                "sh",
                ready.to_str().unwrap(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command.process_group(0);
        let mut child = command.spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !ready.exists() {
            assert!(Instant::now() < deadline, "trap SIGTERM non installé");
            std::thread::sleep(Duration::from_millis(10));
        }
        let pid = child.id();
        terminate_pids_with_grace(&[pid], Duration::from_millis(100));
        let status = child.wait().unwrap();
        assert_eq!(status.signal(), Some(libc::SIGKILL));
    }

    #[cfg(unix)]
    #[test]
    #[allow(clippy::zombie_processes)] // l'enfant est reaped par la boucle de grâce
    fn given_child_exiting_on_sigterm_when_terminated_then_grace_returns_early() {
        use std::os::unix::process::CommandExt;

        let mut command = Command::new("sleep");
        command
            .arg("30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command.process_group(0);
        let child = command.spawn().unwrap();
        let started = Instant::now();
        terminate_pids_with_grace(&[child.id()], Duration::from_secs(5));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "la fin gracieuse ne doit pas attendre tout le délai ({} ms)",
            started.elapsed().as_millis()
        );
    }
}
