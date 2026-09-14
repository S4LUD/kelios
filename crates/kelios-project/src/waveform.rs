use super::*;

pub const DEFAULT_WAVEFORM_POINTS_PER_SECOND: u32 = 50;
pub const MAX_WAVEFORM_POINTS: usize = 200_000;

#[derive(Debug)]
pub enum WaveformError {
    Io(std::io::Error),
    InvalidWav(&'static str),
    UnsupportedFormat,
}

impl std::fmt::Display for WaveformError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => error.fmt(formatter),
            Self::InvalidWav(reason) => write!(formatter, "invalid WAV file: {reason}"),
            Self::UnsupportedFormat => formatter.write_str("WAV must contain 32-bit float PCM"),
        }
    }
}

impl std::error::Error for WaveformError {}

impl From<std::io::Error> for WaveformError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Generates a bounded min/max envelope from the float WAV stems written by
/// Kelios. Input is streamed, so long recordings do not need to fit in memory.
pub fn summarize_float_wav<R: Read + Seek>(
    reader: &mut R,
    requested_points_per_second: u32,
) -> Result<AudioWaveform, WaveformError> {
    let mut riff = [0u8; 12];
    reader.read_exact(&mut riff)?;
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return Err(WaveformError::InvalidWav("missing RIFF/WAVE header"));
    }

    let mut format = None;
    let (data_start, data_len) = loop {
        let mut chunk = [0u8; 8];
        reader.read_exact(&mut chunk)?;
        let chunk_size = u32::from_le_bytes(chunk[4..8].try_into().unwrap()) as u64;
        match &chunk[0..4] {
            b"fmt " => {
                if !(16..=128).contains(&chunk_size) {
                    return Err(WaveformError::InvalidWav("invalid format chunk"));
                }
                let mut bytes = vec![0u8; chunk_size as usize];
                reader.read_exact(&mut bytes)?;
                format = Some((
                    u16::from_le_bytes(bytes[0..2].try_into().unwrap()),
                    u16::from_le_bytes(bytes[2..4].try_into().unwrap()),
                    u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
                    u16::from_le_bytes(bytes[12..14].try_into().unwrap()),
                    u16::from_le_bytes(bytes[14..16].try_into().unwrap()),
                ));
            }
            b"data" => break (reader.stream_position()?, chunk_size),
            _ => {
                reader.seek(SeekFrom::Current(chunk_size as i64))?;
            }
        }
        if chunk_size % 2 == 1 {
            reader.seek(SeekFrom::Current(1))?;
        }
    };

    let Some((audio_format, channels, sample_rate, block_align, bits_per_sample)) = format else {
        return Err(WaveformError::InvalidWav("missing format chunk"));
    };
    if audio_format != 3
        || channels == 0
        || sample_rate == 0
        || bits_per_sample != 32
        || block_align != channels.saturating_mul(4)
    {
        return Err(WaveformError::UnsupportedFormat);
    }

    let total_frames = data_len / block_align as u64;
    let requested_rate = requested_points_per_second.max(1);
    let base_frames_per_point = (sample_rate / requested_rate).max(1) as u64;
    let bounded_frames_per_point = total_frames
        .div_ceil(MAX_WAVEFORM_POINTS as u64)
        .max(base_frames_per_point);
    let points_per_second = (sample_rate as u64 / bounded_frames_per_point).max(1) as u32;
    let bytes_per_point = bounded_frames_per_point
        .saturating_mul(block_align as u64)
        .min(8 * 1024 * 1024) as usize;
    let mut buffer = vec![0u8; bytes_per_point.max(block_align as usize)];
    let mut remaining = data_len;
    let mut peaks = Vec::with_capacity(
        total_frames
            .div_ceil(bounded_frames_per_point)
            .min(MAX_WAVEFORM_POINTS as u64) as usize,
    );
    reader.seek(SeekFrom::Start(data_start))?;

    while remaining >= block_align as u64 && peaks.len() < MAX_WAVEFORM_POINTS {
        let wanted = remaining.min(buffer.len() as u64) as usize;
        let aligned = wanted - wanted % block_align as usize;
        reader.read_exact(&mut buffer[..aligned])?;
        remaining -= aligned as u64;
        let mut minimum = 1.0f32;
        let mut maximum = -1.0f32;
        for sample in buffer[..aligned].chunks_exact(4) {
            let value = f32::from_le_bytes(sample.try_into().unwrap());
            if value.is_finite() {
                minimum = minimum.min(value);
                maximum = maximum.max(value);
            }
        }
        if minimum > maximum {
            minimum = 0.0;
            maximum = 0.0;
        }
        peaks.push(WaveformPeak(
            (minimum.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16,
            (maximum.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16,
        ));
    }

    Ok(AudioWaveform {
        points_per_second,
        peaks,
    })
}
