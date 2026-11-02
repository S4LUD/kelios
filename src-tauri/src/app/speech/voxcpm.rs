//! Optional, offline-only VoxCPM2 sidecar. No caller-provided executables.
use super::*;
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::sync::Mutex;
#[path="voxcpm_install.rs"]
pub mod installation;
#[path="voxcpm_longform.rs"]
mod longform;
#[path="voxcpm_story.rs"]
mod story;
pub use story::{generate_story,story_installed,verify_story_runtime};

#[derive(Serialize,Deserialize)]
struct SectionPlan {total:u64,cached:u64,phase:String}
fn plan_status(working:&Path,total:u64,cached:u64,phase:&str)->Result<(),String> {
    use std::io::Write;
    let mut file=tempfile::NamedTempFile::new_in(working).map_err(|_|"Cannot update voice progress.")?;
    file.write_all(&serde_json::to_vec(&SectionPlan{total,cached,phase:phase.into()}).unwrap()).map_err(|_|"Cannot update voice progress.")?;
    file.persist(working.join("voxcpm-sections.json")).map_err(|_|"Cannot update voice progress.")?;Ok(())
}
pub fn section_status(working:&Path)->Option<(u64,u64,String)> {
    let mut bytes=Vec::new();File::open(working.join("voxcpm-sections.json")).ok()?.take(4096).read_to_end(&mut bytes).ok()?;
    let plan:SectionPlan=serde_json::from_slice(&bytes).ok()?;
    if matches!(plan.phase.as_str(),"generating"|"retrying_cpu") {
        if let Ok(bytes)=std::fs::read(working.join("story/story-progress.json")) {
            if let Ok(value)=serde_json::from_slice::<serde_json::Value>(&bytes) {
                let total=value["total"].as_u64()?.min(500);
                return Some((value["completed"].as_u64()?.min(total),total,"generating".into()));
            }
        }
    }
    let done=std::fs::read_to_string(working.join("sections/voxcpm-progress.txt")).ok().and_then(|v|v.parse::<u64>().ok()).unwrap_or(0);
    Some((plan.cached.saturating_add(done).min(plan.total),plan.total,plan.phase))
}

pub fn root(app:&tauri::AppHandle)->Result<PathBuf,String> {
    use tauri::Manager;
    let root=app.path().app_data_dir().map_err(|_|"Voice resources are unavailable.")?.join("voice-packs/voxcpm2");
    #[cfg(debug_assertions)]
    let root=if root.join("bundle.json").is_file(){root}else{PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/voxcpm2")};
    Ok(root)
}
fn executable(root:&Path)->PathBuf {
    root.join("runtime").join(if cfg!(windows){"kelios-voxcpm-worker.exe"}else{"kelios-voxcpm-worker"})
}
pub fn gpu_installed(root:&Path)->bool {
    installed_metadata(root,"device_protocol",1) && super::packs::worker_update::current(root) && executable(root).is_file()
}
fn installed_metadata(root:&Path,key:&str,value:u64)->bool {
    std::fs::read(root.join("bundle.json")).ok().filter(|v|v.len()<2*1024*1024)
        .and_then(|v|serde_json::from_slice::<serde_json::Value>(&v).ok()).is_some_and(|v|v[key].as_u64()==Some(value))
}
pub fn device_runtime(app:&tauri::AppHandle,options:&kelios_project::VoxCpmOptions)->Result<Option<PathBuf>,String> {
    use kelios_project::VoiceDevice;
    let runtime=super::packs::root(app,"voxcpm2-gpu")?;
    if gpu_installed(&runtime){return Ok(Some(runtime));}
    if matches!(options.execution.device,VoiceDevice::Gpu|VoiceDevice::Hybrid){return Err("Download the GPU runtime first. Your installed VoxCPM2 model is reused.".into());}
    let runtime=super::packs::root(app,"voxcpm2-story")?;
    if story_installed(&runtime){return Ok(Some(runtime));}
    Err("Update the voice runtime first. Your installed VoxCPM2 model is reused.".into())
}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
pub struct VoiceGpu {pub index:u16,pub name:String,pub total_mb:u64,pub free_mb:u64}

type FileStamp = (PathBuf, u64, Option<std::time::SystemTime>, String);
#[derive(Serialize, Deserialize)]
struct PersistedStamp {
    path: String,
    len: u64,
    mtime_secs: Option<u64>,
    mtime_nanos: Option<u32>,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
struct PersistedVerifyCache {
    manifest_sha256: String,
    files: Vec<PersistedStamp>,
}
fn system_time_parts(t: Option<std::time::SystemTime>) -> (Option<u64>, Option<u32>) {
    let Some(d) = t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) else {
        return (None, None);
    };
    (Some(d.as_secs()), Some(d.subsec_nanos()))
}
fn verified_packs() -> &'static Mutex<std::collections::HashMap<(PathBuf, &'static str), (String, Vec<FileStamp>)>> {
    static CACHE: std::sync::OnceLock<Mutex<std::collections::HashMap<(PathBuf, &'static str), (String, Vec<FileStamp>)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}
pub(super) fn verify_cached_entries(
    canonical: &Path,
    scope: &'static str,
    manifest_bytes: &[u8],
    entries: &[(PathBuf, String)],
    cancel: &AtomicBool,
) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Voice pack operation canceled.".into());
    }
    let manifest_hash = format!("{:x}", Sha256::digest(manifest_bytes));
    let mut stamps = Vec::with_capacity(entries.len());
    for (file, expected) in entries {
        let meta = std::fs::metadata(file).map_err(|_| "Voice pack is incomplete.")?;
        if !meta.is_file() {
            return Err("Invalid voice pack file.".into());
        }
        stamps.push((file.clone(), meta.len(), meta.modified().ok(), expected.clone()));
    }
    let key = (canonical.to_path_buf(), scope);
    if verified_packs()
        .lock()
        .ok()
        .and_then(|cache| cache.get(&key).cloned())
        .is_some_and(|(cached_hash, cached_stamps)| cached_hash == manifest_hash && cached_stamps == stamps)
    {
        return Ok(());
    }
    let stamp_file = canonical.join(format!(".kelios-verified-{scope}.json"));
    let persisted_expected: Vec<PersistedStamp> = stamps
        .iter()
        .map(|(file, len, mtime, sha256)| {
            let (mtime_secs, mtime_nanos) = system_time_parts(*mtime);
            PersistedStamp {
                path: file.to_string_lossy().into_owned(),
                len: *len,
                mtime_secs,
                mtime_nanos,
                sha256: sha256.clone(),
            }
        })
        .collect();
    if let Ok(bytes) = std::fs::read(&stamp_file) {
        if bytes.len() <= 512 * 1024 {
            if let Ok(saved) = serde_json::from_slice::<PersistedVerifyCache>(&bytes) {
                if saved.manifest_sha256 == manifest_hash
                    && saved.files.len() == persisted_expected.len()
                    && saved.files.iter().zip(&persisted_expected).all(|(a, b)| {
                        a.path == b.path
                            && a.len == b.len
                            && a.mtime_secs == b.mtime_secs
                            && a.mtime_nanos == b.mtime_nanos
                            && a.sha256 == b.sha256
                    })
                {
                    if let Ok(mut cache) = verified_packs().lock() {
                        cache.insert(key, (manifest_hash, stamps));
                    }
                    return Ok(());
                }
            }
        }
    }
    for (file, _, _, expected) in &stamps {
        installation::transfer(file, None, expected, cancel, &mut |_| {})?;
    }
    save_verified_cache(canonical, scope, manifest_hash, stamps, persisted_expected);
    Ok(())
}

fn save_verified_cache(
    canonical: &Path,
    scope: &'static str,
    manifest_hash: String,
    stamps: Vec<FileStamp>,
    persisted: Vec<PersistedStamp>,
) {
    let stamp_file = canonical.join(format!(".kelios-verified-{scope}.json"));
    if let Ok(bytes) = serde_json::to_vec(&PersistedVerifyCache {
        manifest_sha256: manifest_hash.clone(),
        files: persisted,
    }) {
        let _ = std::fs::write(&stamp_file, bytes);
    }
    if let Ok(mut cache) = verified_packs().lock() {
        cache.insert((canonical.to_path_buf(), scope), (manifest_hash, stamps));
    }
}

pub(super) fn record_verified_entries(
    canonical: &Path,
    scope: &'static str,
    manifest_bytes: &[u8],
    entries: &[(PathBuf, String)],
) {
    let manifest_hash = format!("{:x}", Sha256::digest(manifest_bytes));
    let mut stamps = Vec::with_capacity(entries.len());
    let mut persisted = Vec::with_capacity(entries.len());
    for (file, expected) in entries {
        let Ok(meta) = std::fs::metadata(file) else { return; };
        if !meta.is_file() { return; }
        let mtime = meta.modified().ok();
        let (mtime_secs, mtime_nanos) = system_time_parts(mtime);
        persisted.push(PersistedStamp {
            path: file.to_string_lossy().into_owned(),
            len: meta.len(),
            mtime_secs,
            mtime_nanos,
            sha256: expected.clone(),
        });
        stamps.push((file.clone(), meta.len(), mtime, expected.clone()));
    }
    save_verified_cache(canonical, scope, manifest_hash, stamps, persisted);
}

fn parse_nvidia_smi_csv(output: &str) -> Option<Vec<VoiceGpu>> {
    let mut devices = Vec::new();
    for line in output.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (index_str, rest) = line.split_once(',')?;
        let (rest, free_str) = rest.rsplit_once(',')?;
        let (name_str, total_str) = rest.rsplit_once(',')?;
        let index: u16 = index_str.trim().parse().ok()?;
        let name = name_str.trim().to_owned();
        let total_mb: u64 = total_str.trim().parse().ok()?;
        let free_mb: u64 = free_str.trim().parse().ok()?;
        if index >= 16 || name.is_empty() || name.len() > 256 || free_mb > total_mb {
            return None;
        }
        devices.push(VoiceGpu {
            index,
            name,
            total_mb,
            free_mb,
        });
        if devices.len() > 16 {
            return None;
        }
    }
    (!devices.is_empty()).then_some(devices)
}

fn probe_devices_nvidia_smi() -> Option<Vec<VoiceGpu>> {
    let candidates = [
        PathBuf::from("nvidia-smi"),
        #[cfg(windows)]
        PathBuf::from(r"C:\Windows\System32\nvidia-smi.exe"),
    ];
    for candidate in candidates {
        let mut command = Command::new(candidate);
        command
            .args([
                "--query-gpu=index,name,memory.total,memory.free",
                "--format=csv,noheader,nounits",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let Ok(output) = command.output() else {
            continue;
        };
        if !output.status.success() || output.stdout.len() > 16384 {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&output.stdout) else {
            continue;
        };
        if let Some(devices) = parse_nvidia_smi_csv(text) {
            return Some(devices);
        }
    }
    None
}

fn probed_devices_cache() -> &'static Mutex<std::collections::HashMap<PathBuf, (Instant, Vec<VoiceGpu>)>> {
    static CACHE: std::sync::OnceLock<Mutex<std::collections::HashMap<PathBuf, (Instant, Vec<VoiceGpu>)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}
pub fn probe_devices(runtime:&Path)->Result<Vec<VoiceGpu>,String> {
    let canonical=dunce::canonicalize(runtime).unwrap_or_else(|_|runtime.to_path_buf());
    if let Some(devices)=probed_devices_cache().lock().ok().and_then(|cache|cache.get(&canonical).and_then(|(at,list)|(at.elapsed()<Duration::from_secs(30)).then(||list.clone()))) {
        return Ok(devices);
    }
    if let Some(devices)=probe_devices_nvidia_smi() {
        if let Ok(mut cache)=probed_devices_cache().lock() {
            cache.insert(canonical,(Instant::now(),devices.clone()));
        }
        return Ok(devices);
    }
    if !gpu_installed(runtime) {
        return Ok(Vec::new());
    }
    let cancel=AtomicBool::new(false);verify_story_runtime(runtime,&cancel)?;
    let directory=tempfile::tempdir().map_err(|_|"Cannot prepare device detection.")?;
    let output=directory.path().join("devices.json");
    let mut command=Command::new(executable(runtime));command.args(["--probe"]).arg(&output)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x0800_0000);}
    run_captured_with_policy(command.spawn().map_err(|_|"Cannot start device detection.")?,&cancel,SpeechTask::Voice,None)?;
    let bytes=std::fs::read(output).map_err(|_|"Cannot read detected devices.")?;
    if bytes.len()>16384{return Err("Invalid GPU information.".into());}
    let devices:Vec<VoiceGpu>=serde_json::from_slice(&bytes).map_err(|_|"Invalid GPU information.")?;
    if devices.len()>16 || devices.iter().any(|d|d.index>=16||d.name.len()>256||d.free_mb>d.total_mb) {return Err("Invalid GPU information.".into());}
    if let Ok(mut cache)=probed_devices_cache().lock() {
        cache.insert(canonical,(Instant::now(),devices.clone()));
    }
    Ok(devices)
}

/// Auto fallback starts a fresh process and a separate execution checkpoint.
/// Explicit GPU/hybrid choices always surface failures instead of using CPU.
fn run_worker(runtime:&Path,input:&Path,working:&Path,cancel:&AtomicBool,progress:&Path)->Result<(),String> {
    let launch=|input:&Path| {
        let mut command=Command::new(executable(runtime));
        command.arg(input).current_dir(working).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .env("HF_HUB_OFFLINE","1").env("TRANSFORMERS_OFFLINE","1").env("DO_NOT_TRACK","1");
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x0800_0000 | 0x0000_4000);}
        run_captured_with_policy(command.spawn().map_err(|_|"Could not start the VoxCPM2 worker.")?,cancel,SpeechTask::Voice,Some(progress.to_path_buf())).map(|_|())
    };
    let result=launch(input);
    if result.is_ok() || cancel.load(Ordering::Acquire) || !gpu_installed(runtime){return result;}
    let mut request:serde_json::Value=serde_json::from_slice(&std::fs::read(input).map_err(|_|"Cannot read voice request.")?).map_err(|_|"Invalid voice request.")?;
    if request["options"]["execution"]["device"]!="auto" {return result;}
    let output=input.parent().ok_or("Invalid voice request directory.")?;
    let code=std::fs::read_to_string(output.join("voxcpm-error.txt")).unwrap_or_default();
    if !matches!(code.trim(),"out_of_memory"|"device_unavailable"|"invalid_output"|"inference_failed") {return result;}
    request["options"]["execution"]["device"]="cpu".into();request["cpu_fallback"]=true.into();
    let retry=output.join("voxcpm-cpu-request.json");
    std::fs::write(&retry,serde_json::to_vec(&request).unwrap()).map_err(|_|"Cannot prepare CPU fallback.")?;
    plan_status(working,0,0,"retrying_cpu")?;
    for name in ["story-progress.json","voxcpm-progress.txt","voxcpm-error.txt"] {let _=std::fs::remove_file(output.join(name));}
    launch(&retry)
}
fn worker_error(folder:&Path,fallback:String)->String {
    let code=std::fs::read_to_string(folder.join("voxcpm-error.txt")).unwrap_or_default();
    match code.trim() {
        "device_unavailable"=>"The selected NVIDIA GPU is unavailable. Check its driver or retry on CPU.".into(),
        "out_of_memory"=>"VoxCPM2 ran out of memory. Enable Lower VRAM use, choose CPU + GPU, or retry on CPU.".into(),
        "invalid_output"=>"VoxCPM2 produced invalid audio. Retry on CPU. No audio was added.".into(),
        "incomplete_pack"=>"The VoxCPM2 runtime is incomplete or incompatible. Reinstall the matching runtime.".into(),
        "inference_failed"=>"VoxCPM2 could not finish generation. Retry on CPU or try again. No audio was added.".into(),
        _=>fallback,
    }
}
pub fn installed(root:&Path)->bool {root.join("bundle.json").is_file() && executable(root).is_file() && root.join("model/config.json").is_file()}

#[derive(Deserialize)]
struct Manifest {version:u32,engine:String,target:String,files:Vec<Entry>}
#[derive(Deserialize)]
struct Entry {path:String,sha256:String}
fn read_manifest(root:&Path)->Result<(Manifest,Vec<u8>),String> {
    let mut bytes=Vec::new();
    File::open(root.join("bundle.json")).map_err(|_|"Cannot read the VoxCPM2 pack manifest.")?.take(2*1024*1024+1)
        .read_to_end(&mut bytes).map_err(|_|"Cannot read the VoxCPM2 pack manifest.")?;
    if bytes.len()>2*1024*1024 {return Err("Invalid VoxCPM2 pack manifest.".into());}
    let manifest:Manifest=serde_json::from_slice(&bytes).map_err(|_|"Invalid VoxCPM2 pack manifest.")?;
    let target=format!("{}-{}",std::env::consts::OS,std::env::consts::ARCH);
    if manifest.version!=1 || manifest.engine!="voxcpm2" || manifest.target!=target || manifest.files.is_empty() {
        return Err("Install the VoxCPM2 pack matching this operating system and architecture.".into());
    }
    let mut listed=std::collections::HashSet::new();
    for entry in &manifest.files {
        let path=Path::new(&entry.path);
        if path.as_os_str().is_empty() || path.components().any(|c|!matches!(c,std::path::Component::Normal(_))) || !listed.insert(entry.path.clone())
            || entry.sha256.len()!=64 || !entry.sha256.bytes().all(|b|b.is_ascii_hexdigit()) || entry.path=="bundle.json" {
            return Err("Invalid VoxCPM2 pack path.".into());
        }
    }
    for required in [if cfg!(windows){"runtime/kelios-voxcpm-worker.exe"}else{"runtime/kelios-voxcpm-worker"},"model/config.json","model/model.safetensors"] {
        if !listed.contains(required){return Err("VoxCPM2 pack is incomplete.".into());}
    }
    let pinned:serde_json::Value=serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/../scripts/voxcpm-model.lock.json")))
        .map_err(|_|"Invalid built-in VoxCPM2 model lock.")?;
    for entry in pinned["files"].as_array().ok_or("Invalid VoxCPM2 model lock.")? {
        let relative=format!("model/{}",entry["path"].as_str().ok_or("Invalid model path.")?);
        let expected=entry["sha256"].as_str().ok_or("Invalid model checksum.")?;
        if !manifest.files.iter().any(|f|f.path==relative && f.sha256==expected) {
            return Err("VoxCPM2 model does not match this Kelios release.".into());
        }
    }
    Ok((manifest,bytes))
}
pub fn verify(root:&Path,cancel:&AtomicBool)->Result<(),String> {
    if cancel.load(Ordering::Acquire) {return Err("Voice pack operation canceled.".into());}
    if !installed(root) {return Err("VoxCPM2 offline pack is not installed. Choose Kokoro or install the matching VoxCPM2 pack.".into());}
    let (manifest,bytes)=read_manifest(root)?;
    let canonical=dunce::canonicalize(root).map_err(|_|"VoxCPM2 pack is unavailable.")?;
    let mut files=Vec::with_capacity(manifest.files.len());
    for entry in manifest.files {
        let resolved=dunce::canonicalize(root.join(&entry.path)).map_err(|_|"VoxCPM2 pack is incomplete.")?;
        if !resolved.starts_with(&canonical){return Err("VoxCPM2 pack points outside its installation.".into());}
        files.push((resolved,entry.sha256));
    }
    verify_cached_entries(&canonical,"full",&bytes,&files,cancel)
}
pub fn install(source:&Path,destination:&Path,job:&installation::InstallJob)->Result<(),String> {
    job.check_cancel()?;
    job.phase("preparing");
    let (manifest,bytes)=read_manifest(source).map_err(|e|if !source.join("bundle.json").is_file(){"Choose the pack folder containing bundle.json, model, and runtime—not its parent folder.".to_owned()}else{e})?;
    install_manifest(source,destination,job,manifest,bytes)
}
fn install_manifest(source:&Path,destination:&Path,job:&installation::InstallJob,manifest:Manifest,bytes:Vec<u8>)->Result<(),String> {
    if destination.exists(){return Err("A VoxCPM2 pack is already installed. Keep it closed and remove the old pack before installing a replacement.".into());}
    let canonical=dunce::canonicalize(source).map_err(|_|"Cannot read the selected voice pack folder.")?;
    let mut sources=Vec::new();let mut total=0u64;
    for entry in &manifest.files {
        job.check_cancel()?;
        let path=dunce::canonicalize(source.join(&entry.path)).map_err(|_|"VoxCPM2 pack is incomplete.")?;
        if !path.starts_with(&canonical){return Err("VoxCPM2 pack points outside its installation.".into());}
        let info=std::fs::metadata(&path).map_err(|_|"Cannot read the voice pack.")?;
        if !info.is_file(){return Err("Invalid voice pack file.".into());}
        total=total.checked_add(info.len()).ok_or("Voice pack is too large.")?;
        sources.push(path);
    }
    job.total.store(total,Ordering::Release);
    let parent=destination.parent().ok_or("Invalid voice pack destination.")?;
    std::fs::create_dir_all(parent).map_err(|_|"Cannot create the private voice pack folder.")?;
    let staging=tempfile::Builder::new().prefix(".voxcpm-install-").tempdir_in(parent).map_err(|_|"Cannot stage the voice pack.")?;
    let pack=staging.path().join("pack");
    std::fs::create_dir(&pack).map_err(|_|"Cannot stage the voice pack.")?;
    job.phase("copying");
    for (file,source) in manifest.files.iter().zip(sources) {
        job.check_cancel()?;
        let target=pack.join(&file.path);
        if let Some(parent)=target.parent(){std::fs::create_dir_all(parent).map_err(|_|"Cannot create a voice pack directory.")?;}
        // Hash exactly the bytes written, once, rather than reading the entire
        // 5.7 GB source, copying it, then reading the entire destination again.
        installation::transfer(&source,Some(&target),&file.sha256,&job.cancel,&mut |bytes|{job.completed.fetch_add(bytes,Ordering::Relaxed);})?;
    }
    std::fs::write(pack.join("bundle.json"),&bytes).map_err(|_|"Cannot write the voice pack manifest.")?;
    job.check_cancel()?;
    job.phase("finishing");
    std::fs::rename(&pack,destination).map_err(|_|"Cannot publish the voice pack. The previous installation was not changed.")?;
    if let Ok(canonical)=dunce::canonicalize(destination) {
        let mut entries=Vec::with_capacity(manifest.files.len());
        for entry in &manifest.files {
            if let Ok(resolved)=dunce::canonicalize(destination.join(&entry.path)) {
                entries.push((resolved,entry.sha256.clone()));
            }
        }
        if entries.len()==manifest.files.len() {
            record_verified_entries(&canonical,"full",&bytes,&entries);
        }
    }
    Ok(())
}
#[derive(Serialize)]
pub struct Utterance {pub text:String,pub filename:String}

#[cfg(test)]
mod install_tests {
    use super::*;
    #[test]
    fn section_progress_counts_cached_sections_and_clamps_worker_values() {
        let temp=tempfile::tempdir().unwrap();std::fs::create_dir(temp.path().join("sections")).unwrap();
        plan_status(temp.path(),4,2,"generating").unwrap();
        assert_eq!(section_status(temp.path()),Some((2,4,"generating".into())));
        std::fs::write(temp.path().join("sections/voxcpm-progress.txt"),"1").unwrap();
        assert_eq!(section_status(temp.path()).unwrap().0,3);
        std::fs::write(temp.path().join("sections/voxcpm-progress.txt"),"999999").unwrap();
        assert_eq!(section_status(temp.path()).unwrap().0,4);
    }
    #[test]
    #[ignore="Explicit local CPU speech generation; loads the real model once and may take several minutes"]
    fn real_longform_and_cached_retry() {
        let pack=PathBuf::from(std::env::var_os("KELIOS_TEST_VOX_PACK").expect("Set local prepared pack"));
        let parent=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target");
        let work=tempfile::Builder::new().prefix("longform-acceptance-").tempdir_in(parent).unwrap().keep();
        let text="Once upon a time, a small rabbit named Milo lived near a quiet forest. Every morning he visited his friends and listened to the birds. One day he saw a rainbow above the hills, and decided to follow the winding path. His friends joined him on the journey, sharing stories and helping each other along the way. At sunset, they returned home together.";
        let run=||generate(&pack,&work,vec![Utterance{text:text.into(),filename:"voice-0.wav".into()}],&kelios_project::VoxCpmOptions::default(),None,&AtomicBool::new(false));
        println!("Longform acceptance output: {}",work.display());let started=Instant::now();run().unwrap();
        let status=section_status(&work).unwrap();assert!(status.1>1);assert_eq!(status.0,status.1);
        let output=std::fs::read(work.join("voice-0.wav")).unwrap();assert!(output.len()>48000);
        let first=work.join("sections/voice-0.wav");let modified=first.metadata().unwrap().modified().unwrap();
        let initial=started.elapsed();let retry=Instant::now();run().unwrap();assert_eq!(std::fs::read(work.join("voice-0.wav")).unwrap(),output);
        assert_eq!(first.metadata().unwrap().modified().unwrap(),modified);
        println!("{} sections, initial {:.2}s, cached retry {:.2}s",status.1,initial.as_secs_f64(),retry.elapsed().as_secs_f64());
    }
    fn fixture(root:&Path,valid:bool)->(Manifest,Vec<u8>){
        std::fs::create_dir_all(root.join("model")).unwrap();
        std::fs::write(root.join("model/fixture"),b"test bytes").unwrap();
        let hash=if valid{format!("{:x}",Sha256::digest(b"test bytes"))}else{"0".repeat(64)};
        (Manifest{version:1,engine:"voxcpm2".into(),target:"test".into(),files:vec![Entry{path:"model/fixture".into(),sha256:hash}]},b"manifest fixture".to_vec())
    }
    #[test]
    fn atomic_install_matches_verified_bytes_and_preserves_existing_pack(){
        let root=tempfile::tempdir().unwrap();let source=root.path().join("source");let dest=root.path().join("installed/voxcpm2");
        let (manifest,bytes)=fixture(&source,true);let job=installation::InstallJob::new();
        install_manifest(&source,&dest,&job,manifest,bytes).unwrap();
        assert_eq!(std::fs::read(dest.join("model/fixture")).unwrap(),b"test bytes");
        assert_eq!(job.snapshot().completed,10);assert_eq!(job.snapshot().total,10);
        let (manifest,bytes)=fixture(&source,true);
        assert!(install_manifest(&source,&dest,&job,manifest,bytes).is_err());
        assert_eq!(std::fs::read(dest.join("model/fixture")).unwrap(),b"test bytes");
    }
    #[test]
    fn corrupt_or_canceled_install_never_activates_partial_pack(){
        let root=tempfile::tempdir().unwrap();let source=root.path().join("source");let dest=root.path().join("installed/voxcpm2");
        let (manifest,bytes)=fixture(&source,false);let job=installation::InstallJob::new();
        assert!(install_manifest(&source,&dest,&job,manifest,bytes).is_err());assert!(!dest.exists());
        assert_eq!(std::fs::read_dir(dest.parent().unwrap()).unwrap().count(),0,"Staging is removed on failure");
        let (manifest,bytes)=fixture(&source,true);job.cancel.store(true,Ordering::Release);
        assert!(install_manifest(&source,&dest,&job,manifest,bytes).is_err());assert!(!dest.exists());
    }
    #[test]
    fn cached_verification_skips_redundant_reads_and_rehashes_on_modification(){
        let root=tempfile::tempdir().unwrap();let canonical=dunce::canonicalize(root.path()).unwrap();
        let file=canonical.join("payload.bin");std::fs::write(&file,b"initial contents").unwrap();
        let expected=format!("{:x}",Sha256::digest(b"initial contents"));
        let entries=vec![(file.clone(),expected.clone())];
        let cancel=AtomicBool::new(false);
        verify_cached_entries(&canonical,"full",b"manifest-v1",&entries,&cancel).unwrap();
        assert!(canonical.join(".kelios-verified-full.json").is_file());
        // Simulate process restart by clearing the in-memory map: persisted stamp still hits.
        verified_packs().lock().unwrap().clear();
        verify_cached_entries(&canonical,"full",b"manifest-v1",&entries,&cancel).unwrap();
        // Modifying the file size or mtime invalidates both caches and detects corruption.
        std::fs::write(&file,b"corrupted contents with different length").unwrap();
        assert!(verify_cached_entries(&canonical,"full",b"manifest-v1",&entries,&cancel).is_err());
    }
    #[test]
    fn parent_folder_is_rejected_with_actionable_error(){
        let root=tempfile::tempdir().unwrap();let dest=root.path().join("unused");let job=installation::InstallJob::new();
        assert!(install(root.path(),&dest,&job).unwrap_err().contains("not its parent folder"));assert!(!dest.exists());
    }
    #[test]
    fn nvidia_smi_csv_parser_extracts_gpu_names_and_vram_bounds(){
        let parsed=parse_nvidia_smi_csv("0, NVIDIA GeForce GTX 1660 Ti, 6144, 4569\r\n").unwrap();
        assert_eq!(parsed,vec![VoiceGpu{index:0,name:"NVIDIA GeForce GTX 1660 Ti".into(),total_mb:6144,free_mb:4569}]);
        assert!(parse_nvidia_smi_csv("").is_none());
        assert!(parse_nvidia_smi_csv("0, Bad GPU, 4096, 8192").is_none());
    }
    #[test]
    #[ignore="Explicit read-only integrity check of an already installed real pack"]
    fn installed_pack_integrity(){
        let path=PathBuf::from(std::env::var_os("KELIOS_TEST_VOX_PACK").expect("Set KELIOS_TEST_VOX_PACK to the existing pack folder"));
        let start=Instant::now();verify(&path,&AtomicBool::new(false)).unwrap();
        println!("Real pack integrity verified in {:.2}s",start.elapsed().as_secs_f64());
    }
}

pub fn generate(root:&Path,working:&Path,utterances:Vec<Utterance>,options:&kelios_project::VoxCpmOptions,reference:Option<&Path>,cancel:&AtomicBool)->Result<(),String> {
    generate_with_runtime(root,root,working,utterances,options,reference,cancel)
}
pub fn generate_with_runtime(root:&Path,runtime:&Path,working:&Path,utterances:Vec<Utterance>,options:&kelios_project::VoxCpmOptions,reference:Option<&Path>,cancel:&AtomicBool)->Result<(),String> {
    options.validate()?;
    let folder=working.join("sections");std::fs::create_dir_all(&folder).map_err(|_|"Cannot prepare voice sections.")?;
    let mut pending=Vec::new();let mut outputs=Vec::new();let mut total=0u64;let mut cached=0u64;
    for utterance in utterances {
        let path=Path::new(&utterance.filename);
        if path.components().count()!=1 || !matches!(path.components().next(),Some(std::path::Component::Normal(_))) || !utterance.filename.ends_with(".wav") {return Err("Invalid voice output filename.".into());}
        let mut paths=Vec::new();
        for text in longform::sections(&utterance.text) {
            let filename=format!("voice-{total}.wav");let path=folder.join(&filename);total+=1;
            if longform::valid_section(&path){cached+=1;}else{
                if path.exists(){std::fs::remove_file(&path).map_err(|_|"Cannot retry a voice section.")?;}
                pending.push(Utterance{text,filename});
            }
            paths.push(path);
        }
        outputs.push((working.join(utterance.filename),paths));
    }
    // Previous worker counters describe its pending batch, not this retry's.
    let _=std::fs::remove_file(folder.join("voxcpm-progress.txt"));
    plan_status(working,total,cached,"verifying")?;verify(root,cancel)?;
    if runtime!=root {verify_story_runtime(runtime,cancel)?;}
    let request=serde_json::json!({"version":1,"model":root.join("model"),"output":folder,
        "utterances":pending,"options":options,"reference":reference});
    let input=folder.join("voxcpm-request.json");
    std::fs::write(&input,serde_json::to_vec(&request).map_err(|_|"Cannot prepare VoxCPM2 request.")?).map_err(|_|"Cannot prepare VoxCPM2 request.")?;
    let _=std::fs::remove_file(folder.join("voxcpm-error.txt"));
    plan_status(working,total,cached,"generating")?;
    let result=if pending.is_empty(){Ok(())}else{run_worker(runtime,&input,working,cancel,&folder.join("voxcpm-progress.txt"))};
    if result.is_err() && !cancel.load(Ordering::Acquire) {
        return Err(worker_error(&folder,result.err().unwrap()));
    }
    result?;plan_status(working,total,total,"assembling")?;
    for (output,paths) in outputs {longform::assemble(&paths,&output,cancel)?;}
    plan_status(working,total,total,"complete")?;Ok(())
}
