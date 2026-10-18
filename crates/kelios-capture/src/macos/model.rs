use super::*;

#[derive(Debug)]
pub struct CapturedFrame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorKind {
    #[default]
    Arrow,
    Hand,
    Grabbing,
    Pencil,
    IBeam,
    Hidden,
}

#[derive(Debug, Clone, Copy)]
pub struct ClickEvent {
    pub x: f32,
    pub y: f32,
    pub pressed_ms: u64,
    pub right: bool,
}
pub type ClickQueue = Arc<Mutex<VecDeque<ClickEvent>>>;

#[derive(Debug, Clone, Copy)]
pub struct CursorSample {
    pub x: f32,
    pub y: f32,
    /// Physical pixels per desktop point for cursor overlay sizing.
    pub pixel_scale: f32,
    pub updated_ms: u64,
    pub kind: CursorKind,
    pub primary_down: bool,
    /// Reserved for caret geometry; unavailable on this backend for now.
    pub typing_focus: Option<(f32, f32)>,
}
impl Default for CursorSample {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            pixel_scale: 1.0,
            updated_ms: 0,
            kind: CursorKind::Hidden,
            primary_down: false,
            typing_focus: None,
        }
    }
}

#[derive(Clone, Default)]
pub struct CaptureStats {
    pub frames_captured: Arc<AtomicU64>,
    pub frames_dropped: Arc<AtomicU64>,
}
impl CaptureStats {
    pub fn captured(&self) -> u64 {
        self.frames_captured.load(Ordering::Relaxed)
    }
    pub fn dropped(&self) -> u64 {
        self.frames_dropped.load(Ordering::Relaxed)
    }
}

pub struct CaptureHandle {
    pub stats: CaptureStats,
    pub cursor: Arc<Mutex<CursorSample>>,
    pub clicks: ClickQueue,
    /// Reserved for privacy-safe typing activity; native collection is
    /// currently implemented by the Windows backend.
    pub keyboard_activity_ms: Arc<AtomicU64>,
    pub source_size: (u32, u32),
    pub(super) cursor_suppressed: Arc<AtomicBool>,
    pub(super) drawing_cursor: Arc<AtomicBool>,
    pub(super) stop: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
    join: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    pub fn set_cursor_suppressed(&self, suppressed: bool) {
        self.cursor_suppressed.store(suppressed, Ordering::Release);
    }

    pub fn set_drawing_cursor(&self, active: bool) {
        self.drawing_cursor.store(active, Ordering::Release);
    }

    pub fn stop(mut self) -> Result<()> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        if let Some(failure) = self
            .failure
            .lock()
            .unwrap_or_else(|value| value.into_inner())
            .take()
        {
            bail!("macOS screen capture stopped: {failure}");
        }
        Ok(())
    }
}

pub fn send_drop_oldest<T>(tx: &Sender<T>, rx: &Receiver<T>, value: T, dropped: &AtomicU64) {
    let mut value = value;
    loop {
        match tx.try_send(value) {
            Ok(()) => return,
            Err(TrySendError::Full(returned)) => {
                value = returned;
                if rx.try_recv().is_ok() {
                    dropped.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(TrySendError::Disconnected(_)) => return,
        }
    }
}
