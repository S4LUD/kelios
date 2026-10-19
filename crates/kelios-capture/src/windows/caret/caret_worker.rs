//! Only geometry crosses this worker boundary. COM objects stay on their MTA.
use super::super::*;
use crossbeam_channel::{Sender, bounded};

const MAX_SAMPLE_AGE: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GeometrySample {
    pub position: (f32, f32),
    // Preserve request time: repeatedly reading a cached reply must not make
    // old geometry fresh again or extend the selection hold indefinitely.
    pub sampled_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FocusKey {
    pub window: usize,
    pub focus: usize,
    pub process: u32,
    pub bounds: CaptureRect,
}

impl FocusKey {
    pub fn current(target: &CaptureTarget, bounds: CaptureRect) -> Option<Self> {
        unsafe {
            let window = GetForegroundWindow();
            if window.0.is_null() {
                return None;
            }
            if let CaptureTarget::Window { handle, .. } = target {
                let captured = HWND(*handle as *mut _);
                if GetAncestor(window, GA_ROOT) != GetAncestor(captured, GA_ROOT) {
                    return None;
                }
            }
            let mut process = 0;
            let thread = GetWindowThreadProcessId(window, Some(&mut process));
            if thread == 0 || process == 0 || process == GetCurrentProcessId() {
                return None;
            }
            let mut info = windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO {
                cbSize: std::mem::size_of::<windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO>(
                ) as u32,
                ..Default::default()
            };
            // A provider-backed app may not publish native focus geometry.
            // Do not make the accessibility fallback depend on that native
            // path succeeding; UIA independently verifies keyboard focus.
            let _ = windows::Win32::UI::WindowsAndMessaging::GetGUIThreadInfo(thread, &mut info);
            Some(Self {
                window: window.0 as usize,
                focus: info.hwndFocus.0 as usize,
                process,
                bounds,
            })
        }
    }

    pub fn still_current(self) -> bool {
        Self::current(
            &CaptureTarget::Window {
                handle: self.window as _,
                bounds: self.bounds,
            },
            self.bounds,
        ) == Some(self)
    }
}

#[derive(Clone, Copy)]
struct Request {
    key: FocusKey,
    generation: u64,
    started: Instant,
}

struct Reply {
    request: Request,
    position: Option<(f32, f32)>,
}

#[derive(Default)]
struct Shared {
    generation: AtomicU64,
    in_flight: AtomicBool,
    reply: Mutex<Option<Reply>>,
}

#[derive(Default)]
pub(super) struct CaretWorker {
    sender: Option<Sender<Request>>,
    attempted: bool,
    key: Option<FocusKey>,
    shared: Arc<Shared>,
}

impl CaretWorker {
    pub fn clear(&mut self) {
        if self.key.take().is_some() {
            self.shared.generation.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub fn query(&mut self, key: FocusKey) -> Option<GeometrySample> {
        if self.key != Some(key) {
            self.shared.generation.fetch_add(1, Ordering::AcqRel);
            self.key = Some(key);
        }
        if !self.attempted {
            self.start_with(|| {
                let reader = super::accessibility::AccessibilityReader::new()?;
                Some(move |key| reader.position(key))
            });
        }
        let generation = self.shared.generation.load(Ordering::Acquire);
        let position = self.shared.reply.try_lock().ok().and_then(|reply| {
            reply
                .as_ref()
                .filter(|reply| valid_reply(reply.request, key, generation, Instant::now()))
                .and_then(|reply| {
                    reply.position.map(|position| GeometrySample {
                        position,
                        sampled_at: reply.request.started,
                    })
                })
        });
        if !self.shared.in_flight.swap(true, Ordering::AcqRel) {
            let request = Request {
                key,
                generation,
                started: Instant::now(),
            };
            if self
                .sender
                .as_ref()
                .is_none_or(|sender| sender.try_send(request).is_err())
            {
                self.shared.in_flight.store(false, Ordering::Release);
            }
        }
        position
    }

    fn start_with<F, Q>(&mut self, factory: F)
    where
        F: FnOnce() -> Option<Q> + Send + 'static,
        Q: FnMut(FocusKey) -> Option<(f32, f32)> + 'static,
    {
        self.attempted = true;
        let (sender, receiver) = bounded::<Request>(1);
        let shared = self.shared.clone();
        if thread::Builder::new()
            .name("kelios-caret-accessibility".into())
            .spawn(move || {
                // The factory creates COM state here, not on the calling thread.
                let Some(mut read) = factory() else {
                    return;
                };
                while let Ok(request) = receiver.recv() {
                    let position = if request.generation
                        == shared.generation.load(Ordering::Acquire)
                        && request.started.elapsed() <= MAX_SAMPLE_AGE
                    {
                        read(request.key)
                    } else {
                        None
                    };
                    if let Ok(mut slot) = shared.reply.lock() {
                        *slot = Some(Reply { request, position });
                    }
                    shared.in_flight.store(false, Ordering::Release);
                }
            })
            .is_ok()
        {
            self.sender = Some(sender);
        }
    }
}

impl Drop for CaretWorker {
    fn drop(&mut self) {
        // Invalidate late replies and close the channel. Never join a provider
        // call on the capture thread; the sole worker exits when it returns.
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        self.sender.take();
    }
}

fn valid_reply(request: Request, key: FocusKey, generation: u64, now: Instant) -> bool {
    request.key == key
        && request.generation == generation
        && now.saturating_duration_since(request.started) <= MAX_SAMPLE_AGE
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key() -> FocusKey {
        FocusKey {
            window: 1,
            focus: 2,
            process: 3,
            bounds: CaptureRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
        }
    }
    #[test]
    fn hung_provider_does_not_block_queries_or_stop_and_has_no_request_backlog() {
        let mut worker = CaretWorker::default();
        let (entered_tx, entered) = bounded(2);
        let (release, release_rx) = bounded(1);
        let (exited_tx, exited) = bounded(1);
        struct Exit(Sender<()>);
        impl Drop for Exit {
            fn drop(&mut self) {
                let _ = self.0.try_send(());
            }
        }
        worker.start_with(move || {
            let exit = Exit(exited_tx);
            Some(move |_| {
                let _keep_alive = &exit;
                entered_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                Some((100.0, 200.0))
            })
        });
        assert_eq!(worker.query(key()), None);
        entered.recv_timeout(Duration::from_secs(2)).unwrap();
        // Hold the result mutex too: query must use try_lock, never wait.
        let shared = worker.shared.clone();
        let lock = shared.reply.lock().unwrap();
        for _ in 0..1000 {
            assert_eq!(worker.query(key()), None);
        }
        assert!(entered.try_recv().is_err());
        drop(lock);
        drop(worker); // Must return while the provider is still blocked.
        release.send(()).unwrap();
        exited.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(entered.try_recv().is_err());
    }
    #[test]
    fn worker_delivers_geometry_but_clearing_rejects_its_old_reply() {
        let mut worker = CaretWorker::default();
        worker.start_with(|| Some(|_| Some((100.0, 200.0))));
        assert_eq!(worker.query(key()), None);
        let deadline = Instant::now() + Duration::from_secs(2);
        while worker.shared.in_flight.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        // Test delivery without scheduling a second request.
        let slot = worker.shared.reply.lock().unwrap();
        let reply = slot.as_ref().unwrap();
        assert_eq!(reply.position, Some((100.0, 200.0)));
        assert!(valid_reply(
            reply.request,
            key(),
            worker.shared.generation.load(Ordering::Acquire),
            reply.request.started
        ));
        drop(slot);
        worker.clear();
        assert_eq!(worker.query(key()), None);
    }
    #[test]
    fn stale_window_focus_region_generation_and_slow_results_are_rejected() {
        let key = FocusKey {
            window: 1,
            focus: 2,
            process: 3,
            bounds: CaptureRect {
                x: -1920,
                y: 0,
                width: 1920,
                height: 1080,
            },
        };
        let now = Instant::now();
        let request = Request {
            key,
            generation: 7,
            started: now,
        };
        assert!(valid_reply(
            request,
            key,
            7,
            now + Duration::from_millis(149)
        ));
        assert!(!valid_reply(
            request,
            key,
            7,
            now + Duration::from_millis(151)
        ));
        assert!(!valid_reply(request, key, 8, now));
        for changed in [
            FocusKey { window: 9, ..key },
            FocusKey { focus: 9, ..key },
            FocusKey { process: 9, ..key },
            FocusKey {
                bounds: CaptureRect { x: 0, ..key.bounds },
                ..key
            },
        ] {
            assert!(!valid_reply(request, changed, 7, now));
        }
    }
    #[test]
    fn clear_invalidates_even_if_returning_to_the_same_window() {
        let mut worker = CaretWorker::default();
        worker.key = Some(FocusKey {
            window: 1,
            focus: 2,
            process: 3,
            bounds: CaptureRect {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            },
        });
        worker.clear();
        assert_eq!(worker.shared.generation.load(Ordering::Acquire), 1);
        assert!(worker.key.is_none());
        worker.clear();
        assert_eq!(worker.shared.generation.load(Ordering::Acquire), 1);
    }
}
