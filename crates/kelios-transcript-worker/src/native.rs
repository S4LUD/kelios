//! Native handles remain on the isolated worker's thread. No ASR DLL is loaded
//! into the recorder process. ABI and model identities are pinned and checked.
use super::ffi::*;
use std::{
    ffi::{c_char, c_void, CStr, CString},
    path::Path,
};
type Handle = *const c_void;
type Destroy = unsafe extern "C" fn(Handle);
pub struct Native {
    recognizer: Handle,
    destroy: Destroy,
    create_stream: unsafe extern "C" fn(Handle) -> Handle,
    destroy_stream: Destroy,
    accept: unsafe extern "C" fn(Handle, i32, *const f32, i32),
    decode: unsafe extern "C" fn(Handle, Handle),
    result: unsafe extern "C" fn(Handle) -> *const TextResult,
    destroy_result: unsafe extern "C" fn(*const TextResult),
    create_vad: unsafe extern "C" fn(*const SherpaOnnxVadModelConfig, f32) -> Handle,
    pub destroy_vad: Destroy,
    pub vad_accept: unsafe extern "C" fn(Handle, *const f32, i32),
    pub vad_detected: unsafe extern "C" fn(Handle) -> i32,
    pub vad_empty: unsafe extern "C" fn(Handle) -> i32,
    pub vad_front: unsafe extern "C" fn(Handle) -> *const SherpaOnnxSpeechSegment,
    pub vad_destroy_segment: unsafe extern "C" fn(*const SherpaOnnxSpeechSegment),
    pub vad_pop: Destroy,
    pub vad_flush: Destroy,
    pub vad_reset: Destroy,
    _library: libloading::Library,
    _onnx: libloading::Library,
}
#[repr(C)]
struct TextResult {
    text: *const c_char,
}
impl Native {
    pub fn open(root: &Path) -> Result<Self, String> {
        let required = crate::MODEL_FILES
            .iter()
            .map(|f| format!("model/{f}"))
            .chain([
                "runtime/sherpa-onnx-c-api.dll".into(),
                "runtime/onnxruntime.dll".into(),
                "model/silero_vad.onnx".into(),
            ])
            .collect::<Vec<_>>();
        crate::bundle::verify_bundle_cancellable(
            root,
            "parakeet-tdt-0.6b-v2-int8",
            &required,
            None,
        )?;
        // Preload the verified ORT explicitly. Windows can otherwise satisfy
        // the transitive import using its older system ONNX Runtime.
        #[cfg(windows)]
        let onnx: libloading::Library = unsafe {
            libloading::os::windows::Library::load_with_flags(
                root.join("runtime/onnxruntime.dll"),
                0x100 | 0x1000,
            )
            .map_err(|_| "Could not load the local ONNX runtime.")?
            .into()
        };
        #[cfg(windows)]
        let library: libloading::Library = unsafe {
            libloading::os::windows::Library::load_with_flags(
                root.join("runtime/sherpa-onnx-c-api.dll"),
                0x100 | 0x1000,
            )
            .map_err(|_| "Could not load the local speech runtime. Repair the captions pack.")?
            .into()
        };
        #[cfg(not(windows))]
        return Err("Live transcription requires Windows x64.".into());
        #[cfg(windows)]
        unsafe {
            macro_rules! symbol {
                ($name:literal) => {
                    *library.get(concat!($name, "\0").as_bytes()).map_err(|_| {
                        "The local speech runtime is incompatible. Repair the captions pack."
                    })?
                };
            }
            let version: unsafe extern "C" fn() -> *const c_char =
                symbol!("SherpaOnnxGetVersionStr");
            if CStr::from_ptr(version()).to_bytes() != b"1.13.8" {
                return Err("Unsupported local speech runtime version.".into());
            }
            let paths = crate::MODEL_FILES
                .iter()
                .map(|f| {
                    CString::new(root.join("model").join(f).to_string_lossy().as_bytes())
                        .map_err(|_| "Invalid local model path.")
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut config: SherpaOnnxOfflineRecognizerConfig = std::mem::zeroed();
            config.feat_config.sample_rate = 16000;
            config.feat_config.feature_dim = 80;
            config.model_config.transducer.encoder = paths[0].as_ptr();
            config.model_config.transducer.decoder = paths[1].as_ptr();
            config.model_config.transducer.joiner = paths[2].as_ptr();
            config.model_config.tokens = paths[3].as_ptr();
            config.model_config.model_type = c"nemo_transducer".as_ptr();
            config.model_config.provider = c"cpu".as_ptr();
            config.model_config.num_threads = std::thread::available_parallelism()
                .map_or(1, usize::from)
                .saturating_sub(2)
                .clamp(1, 4) as i32;
            config.decoding_method = c"greedy_search".as_ptr();
            config.max_active_paths = 4;
            let create: unsafe extern "C" fn(*const SherpaOnnxOfflineRecognizerConfig) -> Handle =
                symbol!("SherpaOnnxCreateOfflineRecognizer");
            // Resolve every symbol before creating a native resource.
            let mut native = Self {
                recognizer: std::ptr::null(),
                destroy: symbol!("SherpaOnnxDestroyOfflineRecognizer"),
                create_stream: symbol!("SherpaOnnxCreateOfflineStream"),
                destroy_stream: symbol!("SherpaOnnxDestroyOfflineStream"),
                accept: symbol!("SherpaOnnxAcceptWaveformOffline"),
                decode: symbol!("SherpaOnnxDecodeOfflineStream"),
                result: symbol!("SherpaOnnxGetOfflineStreamResult"),
                destroy_result: symbol!("SherpaOnnxDestroyOfflineRecognizerResult"),
                create_vad: symbol!("SherpaOnnxCreateVoiceActivityDetector"),
                destroy_vad: symbol!("SherpaOnnxDestroyVoiceActivityDetector"),
                vad_accept: symbol!("SherpaOnnxVoiceActivityDetectorAcceptWaveform"),
                vad_detected: symbol!("SherpaOnnxVoiceActivityDetectorDetected"),
                vad_empty: symbol!("SherpaOnnxVoiceActivityDetectorEmpty"),
                vad_front: symbol!("SherpaOnnxVoiceActivityDetectorFront"),
                vad_destroy_segment: symbol!("SherpaOnnxDestroySpeechSegment"),
                vad_pop: symbol!("SherpaOnnxVoiceActivityDetectorPop"),
                vad_flush: symbol!("SherpaOnnxVoiceActivityDetectorFlush"),
                vad_reset: symbol!("SherpaOnnxVoiceActivityDetectorReset"),
                _library: library,
                _onnx: onnx,
            };
            native.recognizer = create(&config);
            if native.recognizer.is_null() {
                return Err("Could not initialize the local English speech model.".into());
            }
            Ok(native)
        }
    }
    pub fn decode(&self, samples: &[f32]) -> Result<String, String> {
        if samples.is_empty()
            || samples.len() > 16000 * 20
            || samples.iter().any(|s| !s.is_finite())
        {
            return Err("Invalid live speech audio.".into());
        }
        unsafe {
            let stream = (self.create_stream)(self.recognizer);
            if stream.is_null() {
                return Err("Could not allocate speech recognition state.".into());
            }
            (self.accept)(stream, 16000, samples.as_ptr(), samples.len() as i32);
            (self.decode)(self.recognizer, stream);
            let result = (self.result)(stream);
            let text = if result.is_null() || (*result).text.is_null() {
                Err("The speech worker returned no result.".into())
            } else {
                CStr::from_ptr((*result).text)
                    .to_str()
                    .map_err(|_| "The speech worker returned invalid text.".into())
                    .and_then(|text| {
                        if text.len() > 32_000 {
                            Err("The speech result is too large.".into())
                        } else {
                            Ok(text.trim().to_owned())
                        }
                    })
            };
            if !result.is_null() {
                (self.destroy_result)(result);
            }
            (self.destroy_stream)(stream);
            text
        }
    }
    pub fn vad(&self, root: &Path) -> Result<Handle, String> {
        let path = CString::new(
            root.join("model/silero_vad.onnx")
                .to_string_lossy()
                .as_bytes(),
        )
        .map_err(|_| "Invalid speech detection path.")?;
        unsafe {
            let mut config: SherpaOnnxVadModelConfig = std::mem::zeroed();
            config.sample_rate = 16000;
            config.num_threads = 1;
            config.provider = c"cpu".as_ptr();
            config.silero_vad = SherpaOnnxSileroVadModelConfig {
                model: path.as_ptr(),
                threshold: 0.5,
                min_silence_duration: 0.65,
                min_speech_duration: 0.2,
                window_size: 512,
                max_speech_duration: 15.0,
            };
            let handle = (self.create_vad)(&config, 35.0);
            if handle.is_null() {
                Err("Could not initialize local speech detection.".into())
            } else {
                Ok(handle)
            }
        }
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        if !self.recognizer.is_null() {
            unsafe {
                (self.destroy)(self.recognizer);
            }
        }
    }
}
