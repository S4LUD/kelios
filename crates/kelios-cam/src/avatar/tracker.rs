use super::*;
use std::{
    io::Write,
    net::UdpSocket,
    process::{Command, Stdio},
};

/// OpenSeeFace v1.20.5 single-face little-endian packet (see upstream OpenSee.cs).
pub fn decode_packet(bytes: &[u8]) -> Option<(f64, f32, f32)> {
    if bytes.len() != 1785
        || i32::from_le_bytes(bytes[8..12].try_into().ok()?) != 0
        || bytes[28] != 1
    {
        return None;
    }
    let timestamp = f64::from_le_bytes(bytes[..8].try_into().ok()?);
    let float = |offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let (right, left, mouth) = (float(20), float(24), float(1777));
    if !timestamp.is_finite()
        || ![right, left, mouth].iter().all(|v| v.is_finite())
        || !(0.0..=1.0).contains(&right)
        || !(0.0..=1.0).contains(&left)
        || !(-2.0..=2.0).contains(&mouth)
    {
        return None;
    }
    Some((timestamp, (left + right) * 0.5, mouth.clamp(0.0, 1.0)))
}
struct ChildGuard(std::process::Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) fn run(
    raw: CamSlot,
    settings: BackgroundSettings,
    stop: Arc<AtomicBool>,
    config: Arc<AvatarConfig>,
) -> anyhow::Result<()> {
    let root = config.runtime.as_ref().unwrap();
    let socket = UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    socket.set_nonblocking(true)?;
    let mut command = Command::new(root.join("Binary/facetracker.exe"));
    command
        .current_dir(root.join("Binary"))
        .args([
            "--raw-rgb",
            "1",
            "-W",
            "320",
            "-H",
            "180",
            "--faces",
            "1",
            "--model",
            "3",
            "--max-threads",
            "1",
            "--gaze-tracking",
            "1",
            "--visualize",
            "0",
            "--silent",
            "1",
            "--ip",
            "127.0.0.1",
            "--port",
        ])
        .arg(socket.local_addr()?.port().to_string())
        .arg("--model-dir")
        .arg(root.join("models"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = ChildGuard(command.spawn()?);
    let mut input = child
        .0
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("tracker input unavailable"))?;
    let writer_stop = Arc::new(AtomicBool::new(false));
    let written = Arc::new(AtomicU64::new(0));
    let (done, count) = (writer_stop.clone(), written.clone());
    let writer = std::thread::Builder::new()
        .name("kelios-avatar-input".into())
        .spawn(move || {
            let mut last = None;
            let mut pixels = vec![0; 320 * 180 * 3];
            while !done.load(Ordering::Acquire) {
                let frame = raw.lock().unwrap().clone();
                if let Some(frame) = frame.filter(|frame| {
                    Some(frame.sequence) != last
                        && frame.width > 0
                        && frame.height > 0
                        && frame.data.len() == frame.width as usize * frame.height as usize * 4
                }) {
                    last = Some(frame.sequence);
                    for y in 0..180 {
                        for x in 0..320 {
                            let sx = x * frame.width as usize / 320;
                            let sy = y * frame.height as usize / 180;
                            let source = &frame.data[(sy * frame.width as usize + sx) * 4..][..3];
                            pixels[(y * 320 + x) * 3..][..3].copy_from_slice(source); // OpenCV-style BGR, despite upstream flag name.
                        }
                    }
                    if input.write_all(&pixels).is_err() {
                        break;
                    }
                    count.fetch_add(1, Ordering::Release);
                }
                std::thread::sleep(Duration::from_millis(66));
            }
        })?;
    let result = (|| -> anyhow::Result<()> {
        let mut data = [0u8; 1786];
        let mut last_timestamp = f64::NEG_INFINITY;
        let mut last_count = 0;
        let mut progress = Instant::now();
        while !stop.load(Ordering::Acquire)
            && settings
                .read()
                .unwrap()
                .avatar
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &config))
        {
            if let Some(status) = child.0.try_wait()? {
                anyhow::bail!("OpenSeeFace exited ({status})");
            }
            let count = written.load(Ordering::Acquire);
            if count != last_count {
                last_count = count;
                progress = Instant::now();
            }
            anyhow::ensure!(
                progress.elapsed() < Duration::from_secs(if last_count == 0 { 60 } else { 15 }),
                "OpenSeeFace stopped consuming frames"
            );
            for _ in 0..32 {
                match socket.recv_from(&mut data) {
                    Ok((size, peer)) if peer.ip().is_loopback() => {
                        if let Some((timestamp, eyes_open, mouth_open)) =
                            decode_packet(&data[..size])
                        {
                            if timestamp > last_timestamp {
                                last_timestamp = timestamp;
                                *config.tracking.lock().unwrap() = TrackingState {
                                    updated: Some(Instant::now()),
                                    eyes_open,
                                    mouth_open,
                                    eye_left: f32::from_le_bytes(data[24..28].try_into().unwrap()),
                                    eye_right: f32::from_le_bytes(data[20..24].try_into().unwrap()),
                                    rotation: decode_rotation(&data[..size]),
                                    error: None,
                                };
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(error) => return Err(error.into()),
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    })();
    writer_stop.store(true, Ordering::Release);
    drop(child);
    let _ = writer.join();
    config.tracking.lock().unwrap().updated = None;
    result
}

fn decode_rotation(bytes: &[u8]) -> Option<[f32;4]> {
    if bytes.len()!=1785 {return None;}
    let fit=f32::from_le_bytes(bytes[29..33].try_into().ok()?);
    if bytes[28]!=1||!fit.is_finite()||!(0.0..=100.0).contains(&fit){return None;}
    // Packet header: timestamp, id, dimensions, eyes, success, fit error.
    let q=std::array::from_fn(|i|f32::from_le_bytes(bytes[33+i*4..37+i*4].try_into().unwrap()));
    let length=q.iter().map(|v|v*v).sum::<f32>().sqrt();
    (q.iter().all(|v|v.is_finite())&&(0.8..=1.2).contains(&length)).then(||q.map(|v|v/length))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotation_packet_is_normalized_and_rejects_invalid_quaternions(){
        let mut bytes=vec![0;1785];bytes[28]=1;bytes[45..49].copy_from_slice(&1.0f32.to_le_bytes());
        assert_eq!(decode_rotation(&bytes),Some([0.0,0.0,0.0,1.0]));
        bytes[29..33].copy_from_slice(&101.0f32.to_le_bytes());assert!(decode_rotation(&bytes).is_none());bytes[29..33].copy_from_slice(&0.0f32.to_le_bytes());
        bytes[33..37].copy_from_slice(&f32::NAN.to_le_bytes());assert!(decode_rotation(&bytes).is_none());
        assert!(decode_rotation(&bytes[..1784]).is_none());assert!(decode_rotation(&vec![0;1785]).is_none());
    }
    #[test]
    fn strict_packet_parsing_rejects_invalid_faces_nan_and_truncation() {
        let mut packet = vec![0; 1785];
        packet[..8].copy_from_slice(&1f64.to_le_bytes());
        packet[28] = 1;
        packet[20..24].copy_from_slice(&0.1f32.to_le_bytes());
        packet[24..28].copy_from_slice(&0.2f32.to_le_bytes());
        packet[1777..1781].copy_from_slice(&0.7f32.to_le_bytes());
        let (_, eyes, mouth) = decode_packet(&packet).unwrap();
        assert!((eyes - 0.15).abs() < 0.001);
        assert_eq!(mouth, 0.7);
        assert!(decode_packet(&packet[..1784]).is_none());
        packet[28] = 0;
        assert!(decode_packet(&packet).is_none());
        packet[28] = 1;
        packet[1777..1781].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode_packet(&packet).is_none());
    }
}
