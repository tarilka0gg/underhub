//! Waking the main loop: it sleeps until a key, a timer or this. Whoever hands
//! it something from another thread (hub events, drawn pictures) wakes it.

use rustix::event::{EventfdFlags, eventfd};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::OnceLock;

static FD: OnceLock<Option<OwnedFd>> = OnceLock::new();

fn get() -> Option<&'static OwnedFd> {
    FD.get_or_init(|| eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC).ok()).as_ref()
}

/// The descriptor to wait for besides the keyboard.
pub fn fd() -> Option<BorrowedFd<'static>> {
    get().map(AsFd::as_fd)
}

pub fn wake() {
    if let Some(fd) = get() {
        let _ = rustix::io::write(fd, &1u64.to_ne_bytes());
    }
}

/// Seen: the next wait sleeps again.
pub fn clear() {
    if let Some(fd) = get() {
        let _ = rustix::io::read(fd, &mut [0u8; 8]);
    }
}

extern "C" fn on_resize(_: libc::c_int) {
    wake();
}

/// Asked to end from outside (the window is closed, `kill`).
pub static ENDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn on_end(_: libc::c_int) {
    ENDED.store(true, std::sync::atomic::Ordering::Relaxed);
    wake();
}

/// A new window size (SIGWINCH) wakes the loop as well.
pub fn on_new_size() {
    let _ = get(); // made before the handler needs it
    // SAFETY: the handler only writes to the descriptor made above
    unsafe {
        libc::signal(libc::SIGWINCH, on_resize as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_end as *const () as libc::sighandler_t);
        libc::signal(libc::SIGHUP, on_end as *const () as libc::sighandler_t);
    }
}
