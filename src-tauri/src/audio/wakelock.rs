#[cfg(target_os = "windows")]
mod imp {
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::JoinHandle;

    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;

    #[link(name = "kernel32")]
    extern "system" {
        fn SetThreadExecutionState(es_flags: u32) -> u32;
    }

    pub struct WakeLockGuard {
        signal: Arc<(Mutex<bool>, Condvar)>,
        handle: Option<JoinHandle<()>>,
    }

    impl WakeLockGuard {
        pub fn acquire() -> Self {
            let signal = Arc::new((Mutex::new(false), Condvar::new()));
            let signal_clone = signal.clone();
            let handle = std::thread::spawn(move || {
                // SetThreadExecutionState is thread-local, so acquire and clear on the same thread.
                unsafe {
                    SetThreadExecutionState(
                        ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
                    );
                }
                let (lock, cvar) = &*signal_clone;
                let mut done = lock.lock().unwrap();
                while !*done {
                    done = cvar.wait(done).unwrap();
                }
                unsafe {
                    SetThreadExecutionState(ES_CONTINUOUS);
                }
            });
            Self {
                signal,
                handle: Some(handle),
            }
        }
    }

    impl Drop for WakeLockGuard {
        fn drop(&mut self) {
            let (lock, cvar) = &*self.signal;
            {
                let mut done = lock.lock().unwrap();
                *done = true;
            }
            cvar.notify_one();
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::{Child, Command, Stdio};

    pub struct WakeLockGuard {
        child: Option<Child>,
    }

    impl WakeLockGuard {
        pub fn acquire() -> Self {
            let pid = std::process::id().to_string();
            let child = Command::new("/usr/bin/caffeinate")
                .args(["-i", "-d", "-w", &pid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok();
            Self { child }
        }
    }

    impl Drop for WakeLockGuard {
        fn drop(&mut self) {
            if let Some(mut c) = self.child.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod imp {
    pub struct WakeLockGuard;

    impl WakeLockGuard {
        pub fn acquire() -> Self {
            Self
        }
    }
}

pub use imp::WakeLockGuard;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acquires_and_releases_wakelock_cleanly() {
        let guard = WakeLockGuard::acquire();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let _ = guard;
    }
}
