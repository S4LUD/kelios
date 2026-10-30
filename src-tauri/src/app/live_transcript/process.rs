use super::*;
use kelios_transcript_worker::{Event, Packet};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
};
#[path = "../speech/process_lifetime.rs"]
mod lifetime;
struct OwnedChild {
    child: Child,
    _lifetime: lifetime::WorkerLifetime,
}
impl Drop for OwnedChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
pub(super) fn apply(event: Event, state: &Shared, id: &str, root: &Path) -> Result<bool, String> {
    let shared = state.clone();
    let mut state = state.lock().unwrap();
    if state.document.as_ref().is_none_or(|d| d.id != id) {
        return Err("The active transcript changed.".into());
    }
    match event {
        Event::Ready => {
            if state.phase == "preparing" {
                state.phase = "listening".into();
            }
        }
        Event::Partial { source, text } => {
            if source == "microphone" {
                state.partial_mic = text;
            } else if source == "system" {
                state.partial_system = text;
            } else {
                return Err("Unknown live speech source.".into());
            }
        }
        Event::Segment {
            source,
            start_ms,
            end_ms,
            text,
        } => {
            if start_ms >= end_ms
                || text.len() > 32_000
                || !matches!(source.as_str(), "microphone" | "system")
            {
                return Err(
                    "The local speech engine returned an invalid transcript segment.".into(),
                );
            }
            let document = state.document.as_mut().unwrap();
            if document.segments.len() >= 50_000
                || document
                    .segments
                    .iter()
                    .map(|s| s.text.len())
                    .sum::<usize>()
                    + text.len()
                    > 8 * 1024 * 1024
            {
                return Err("This transcript has reached its document capacity. Export it, then start a new transcript.".into());
            }
            document.segments.push(Segment {
                id: document.segments.len() as u64,
                source,
                start_ms,
                end_ms,
                text,
            });
            let document = document.clone();
            state.revision += 1;
            state.saved = false;
            drop(state);
            store::save(root, &document)?;
            let mut state = shared.lock().unwrap();
            state.saved = true;
            return Ok(false);
        }
        Event::Progress { at_ms } => {
            let _ = at_ms;
        }
        Event::Error { message } => return Err(message),
        Event::Done => return Ok(true),
    }
    state.revision += 1;
    Ok(false)
}
pub(super) fn run(
    speech: &Path,
    root: &Path,
    options: &Options,
    control: &Arc<Control>,
    state: &Shared,
    id: &str,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let executable = std::env::current_exe()
        .map_err(|_| "Could not locate the speech worker executable.")?
        .with_file_name("kelios-transcript-worker.exe");
    let child = Command::new(executable)
        .arg(speech)
        .creation_flags(0x0800_0000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Could not launch local speech recognition.")?;
    let lifetime = match lifetime::WorkerLifetime::attach(&child) {
        Ok(lifetime) => lifetime,
        Err(error) => {
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let mut child = OwnedChild {
        child,
        _lifetime: lifetime,
    };
    let stdout = child
        .child
        .stdout
        .take()
        .ok_or("Could not connect to the speech worker.")?;
    let stdin = child
        .child
        .stdin
        .take()
        .ok_or("Could not send live audio to the speech worker.")?;
    let (events_send, events) = crossbeam_channel::bounded(16);
    let reader = std::thread::spawn(move || {
        let mut output = BufReader::new(stdout);
        let mut line = Vec::new();
        loop {
            line.clear();
            let result = (&mut output).take(128_001).read_until(b'\n', &mut line);
            match result {
                Ok(0) => break,
                Ok(count) if count <= 128_000 && line.last() == Some(&b'\n') => {
                    let event = serde_json::from_slice::<Event>(&line)
                        .map_err(|_| "The speech worker returned invalid data.".to_owned());
                    if events_send.send(event).is_err() {
                        break;
                    }
                }
                _ => {
                    let _ = events_send.send(Err(
                        "The speech worker returned an oversized or incomplete update.".into(),
                    ));
                    break;
                }
            }
        }
    });
    // Recognition is loaded before capturing: no audio is silently discarded
    // during a multi-second model initialization.
    let initialized = Instant::now();
    let ready = loop {
        if control.stop.load(Ordering::Acquire) || control.cancel.load(Ordering::Acquire) {
            break Ok(false);
        }
        match events.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(Event::Ready)) => {
                apply(Event::Ready, state, id, root)?;
                break Ok(true);
            }
            Ok(Ok(Event::Error { message })) => break Err(message),
            Ok(Err(error)) => break Err(error),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break Err(
                "The local speech worker could not initialize. Repair the offline captions pack."
                    .into(),
            ),
            _ => {}
        }
        if initialized.elapsed() > Duration::from_secs(120) {
            break Err(
                "The speech model took too long to load. Close heavy tasks and try again.".into(),
            );
        }
    };
    if !ready? {
        drop(child);
        drop(events);
        let _ = reader.join();
        return Ok(());
    }
    let (audio_send, audio) = crossbeam_channel::bounded::<Packet>(50);
    let capture_control = control.clone();
    let capture_state = state.clone();
    let capture_id = id.to_owned();
    let capture_options = options.clone();
    let capture = std::thread::spawn(move || {
        super::capture::run(
            capture_options,
            capture_control,
            capture_state,
            capture_id,
            audio_send,
        )
    });
    let writer = std::thread::spawn(move || -> Result<(), String> {
        let mut input = std::io::BufWriter::new(stdin);
        while let Ok(packet) = audio.recv() {
            serde_json::to_writer(&mut input, &packet)
                .map_err(|_| "The speech worker disconnected.")?;
            input
                .write_all(b"\n")
                .and_then(|_| input.flush())
                .map_err(|_| "The speech worker disconnected.")?;
        }
        // EOF flushes all speech still held by VAD, including the last sentence.
        Ok(())
    });
    let mut progress = Instant::now();
    let mut stopping = None;
    let outcome = loop {
        if control.paused.load(Ordering::Acquire) {
            progress = Instant::now();
        }
        if control.cancel.load(Ordering::Acquire) {
            break Err("Live transcription was cancelled. Finalized text was kept.".into());
        }
        if control.stop.load(Ordering::Acquire) {
            stopping.get_or_insert_with(Instant::now);
        }
        match events.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(event)) => {
                progress = Instant::now();
                match apply(event, state, id, root) {
                    Ok(true) => break Ok(()),
                    Ok(false) => {}
                    Err(e) => break Err(e),
                }
            }
            Ok(Err(error)) => break Err(error),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                break Err(
                    "The local speech worker stopped unexpectedly. Finalized text was kept.".into(),
                )
            }
            _ => {}
        }
        // A paused worker has no new audio or heartbeat until resumed.
        if !control.paused.load(Ordering::Acquire) && progress.elapsed() > Duration::from_secs(60) {
            break Err(
                "Speech recognition stopped responding. Your finalized transcript was kept.".into(),
            );
        }
        if stopping.is_some_and(|start| start.elapsed() > Duration::from_secs(30)) {
            break Err(
                "The remaining speech took too long to finish. Finalized text was kept.".into(),
            );
        }
    };
    control.stop.store(true, Ordering::Release);
    drop(child);
    drop(events);
    let capture_result = capture
        .join()
        .map_err(|_| "Live audio capture stopped unexpectedly.".to_owned())?;
    let write_result = writer
        .join()
        .map_err(|_| "The speech input worker stopped unexpectedly.".to_owned())?;
    let _ = reader.join();
    let document = state
        .lock()
        .unwrap()
        .document
        .clone()
        .ok_or("No active transcript.")?;
    if let Err(error) = store::save(root, &document) {
        state.lock().unwrap().saved = false;
        return Err(error);
    }
    state.lock().unwrap().saved = true;
    capture_result?;
    outcome?;
    write_result
}
