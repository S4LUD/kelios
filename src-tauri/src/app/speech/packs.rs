//! Explicit one-time pack downloads. Synthesis/transcription never download.
//! URLs/hashes are compiled from reviewed locks, never supplied by the webview.
use super::*;
use super::voxcpm::installation::InstallJob;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::{collections::HashSet,io::Write,sync::Arc};
#[path="voxcpm_update.rs"]pub(super) mod worker_update;

pub fn check_id(id:&str)->Result<(),String>{if matches!(id,"kokoro"|"captions"|"voxcpm2"|"voxcpm2-story"|"voxcpm2-gpu"){Ok(())}else{Err("Unknown offline pack.".into())}}
pub fn supported()->bool{cfg!(all(target_os="windows",target_arch="x86_64"))}
pub fn root(app:&tauri::AppHandle,id:&str)->Result<PathBuf,String>{
    use tauri::Manager;check_id(id)?;
    if id=="voxcpm2-gpu" {return destination(app,id);}
    if id=="voxcpm2" {return super::voxcpm::root(app);}
    if id=="voxcpm2-story" {
        let model=super::voxcpm::root(app)?;
        if super::voxcpm::story_installed(&model){return Ok(model);}
        let gpu=destination(app,"voxcpm2-gpu")?;
        if super::voxcpm::gpu_installed(&gpu){return Ok(gpu);}
        return destination(app,id);
    }
    let private=app.path().app_data_dir().map_err(|_|"Offline pack storage is unavailable.")?.join("speech-packs").join(id);
    if private.join("bundle.json").is_file(){return Ok(private);}
    let folder=if id=="kokoro"{"voice"}else{"speech"};
    let packaged=app.path().resource_dir().map_err(|_|"Offline resources are unavailable.")?.join("resources").join(folder);
    if packaged.join("bundle.json").is_file(){return Ok(packaged);}
    #[cfg(debug_assertions)]{
        let development=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join(folder);
        if development.join("bundle.json").is_file(){return Ok(development);}
    }
    Ok(private)
}
pub fn destination(app:&tauri::AppHandle,id:&str)->Result<PathBuf,String>{
    use tauri::Manager;check_id(id)?;
    Ok(app.path().app_data_dir().map_err(|_|"Offline pack storage is unavailable.")?
        .join(if id.starts_with("voxcpm2"){"voice-packs"}else{"speech-packs"}).join(id))
}
pub fn installed(root:&Path,id:&str)->bool{
    if id=="voxcpm2-gpu"{return super::voxcpm::gpu_installed(root);}
    if id=="voxcpm2-story"{return super::voxcpm::story_installed(root);}
    if id=="voxcpm2"{return super::voxcpm::installed(root);}
    root.join("bundle.json").is_file() && root.join("runtime/onnxruntime.dll").is_file()
        && root.join(if id=="kokoro"{"model/model.onnx"}else{"model/encoder.int8.onnx"}).is_file()
}
pub fn hint(id:&str)->u64{match id{"voxcpm2"=>5_230_000_000,"voxcpm2-gpu"=>2_557_305_444,"voxcpm2-story"=>270_000_000,"kokoro"=>700_000_000,_=>700_000_000}}
pub fn download_hint(id:&str,root:&Path)->u64 {
    if matches!(id,"voxcpm2-gpu"|"voxcpm2-story") && root.join("bundle.json").is_file() && !worker_update::current(root) {
        let lock:Value=serde_json::from_str(include_str!("../../../../scripts/voxcpm-worker-update.lock.json")).unwrap_or_default();
        return lock[if id=="voxcpm2-gpu"{"gpu"}else{"cpu"}]["bytes"].as_u64().unwrap_or_else(||hint(id));
    }
    hint(id)
}
pub fn client()->Result<reqwest::Client,String>{
    reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(60))
        .timeout(Duration::from_secs(7200)).user_agent("Kelios-offline-packs/1")
        .redirect(reqwest::redirect::Policy::custom(|attempt|{
            if attempt.previous().len()>=10 || attempt.url().scheme()!="https" {attempt.error("Unsafe download redirect")}
            else {attempt.follow()}
        })).build().map_err(|_|"Cannot prepare the secure downloader.".into())
}
async fn canceled(job:&InstallJob){while !job.cancel.load(Ordering::Acquire){tokio::time::sleep(Duration::from_millis(100)).await;}}
fn digest(path:&Path,job:&InstallJob)->Result<String,String>{
    let mut file=File::open(path).map_err(|_|"Cannot read the downloaded pack.")?;let mut hash=Sha256::new();let mut buffer=vec![0;256*1024];
    loop{job.check_cancel()?;let n=file.read(&mut buffer).map_err(|_|"Cannot verify the downloaded pack.")?;if n==0{break;}hash.update(&buffer[..n]);}
    Ok(format!("{:x}",hash.finalize()))
}
/// Resume only content with a compiled SHA-256 identity. Never trust a cache
/// name, redirect, Content-Length or Range response as proof of integrity.
pub async fn fetch(client:&reqwest::Client,url:&str,hash:&str,max:u64,cache:&Path,job:&InstallJob)->Result<PathBuf,String>{
    job.check_cancel()?;
    job.file_index.fetch_add(1,Ordering::Relaxed);
    for attempt in 0..3 {
        match fetch_once(client,url,hash,max,cache,job).await {
            Ok(path)=>return Ok(path),
            Err(error)=>{
                let retryable=error.starts_with("Download connection failed") || error.starts_with("Download was interrupted")
                    || error.starts_with("Download server returned 5") || error.starts_with("Download server returned 408")
                    || error.starts_with("The server rejected the saved download range");
                if !retryable || attempt==2 || job.cancel.load(Ordering::Acquire){return Err(error);}
                job.phase("retrying");
                tokio::select!{_=tokio::time::sleep(Duration::from_secs(1<<attempt))=>{},_=canceled(job)=>return Err("Download canceled.".into())}
            }
        }
    }
    Err("Download failed. Retry to resume.".into())
}
async fn fetch_once(client:&reqwest::Client,url:&str,hash:&str,max:u64,cache:&Path,job:&InstallJob)->Result<PathBuf,String>{
    job.check_cancel()?;
    if hash.len()!=64 || !hash.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Invalid download checksum.".into());}
    std::fs::create_dir_all(cache).map_err(|_|"Cannot create the offline download cache.")?;
    let path=cache.join(format!("{hash}.part"));
    let mut offset=std::fs::metadata(&path).map_or(0,|m|m.len());
    if offset>0 {
        if offset<=max && digest(&path,job)?==hash{return Ok(path);}
        if offset>=max {std::fs::write(&path,[]).map_err(|_|"Cannot reset the incomplete download.")?;offset=0;}
    }
    job.phase("downloading");job.completed.store(offset,Ordering::Release);job.total.store(0,Ordering::Release);job.bytes_per_second.store(0,Ordering::Release);
    #[cfg(test)] eprintln!("Fetching pinned asset: {url}");
    let mut request=client.get(url).header(reqwest::header::ACCEPT_ENCODING,"identity");
    if offset>0{request=request.header(reqwest::header::RANGE,format!("bytes={offset}-"));}
    let mut response=tokio::select!{result=request.send()=>result.map_err(|_error|{
        #[cfg(test)] eprintln!("Download request failed (timeout={}, connection={}): {}",_error.is_timeout(),_error.is_connect(),_error.without_url());
        "Download connection failed. Retry to resume.".to_owned()
    })?,_=canceled(job)=>return Err("Download canceled.".into())};
    if response.status()==reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        std::fs::write(&path,[]).map_err(|_|"Cannot reset the incomplete download.")?;
        return Err("The server rejected the saved download range. Retry to start this file again.".into());
    }
    let total=if response.status()==reqwest::StatusCode::PARTIAL_CONTENT {
        let range=response.headers().get(reqwest::header::CONTENT_RANGE).and_then(|v|v.to_str().ok()).ok_or("Invalid download range response.")?;
        parse_range(range,offset)?
    }else if response.status()==reqwest::StatusCode::OK {
        offset=0;response.content_length().unwrap_or(0)
    }else{return Err(format!("Download server returned {}. Retry later; completed files are retained.",response.status().as_u16()));};
    if total>max{return Err("Download exceeds its allowed size.".into());}
    job.total.store(total,Ordering::Release);job.completed.store(offset,Ordering::Release);
    let mut output=std::fs::OpenOptions::new().write(true).create(true).truncate(offset==0).append(offset>0).open(&path).map_err(|_|"Cannot save the download. Check available disk space.")?;
    let started=Instant::now();let initial=offset;
    loop {
        let chunk=tokio::select!{result=response.chunk()=>result.map_err(|_|"Download was interrupted. Retry to resume.".to_owned())?,_=canceled(job)=>return Err("Download canceled.".into())};
        let Some(chunk)=chunk else{break;};
        offset=offset.checked_add(chunk.len() as u64).filter(|n|*n<=max).ok_or("Download exceeds its allowed size.")?;
        output.write_all(&chunk).map_err(|_|"Cannot save the download. Check available disk space.")?;
        job.completed.store(offset,Ordering::Release);
        job.bytes_per_second.store(((offset-initial) as f64/started.elapsed().as_secs_f64().max(0.1)) as u64,Ordering::Release);
    }
    output.sync_all().map_err(|_|"Cannot finish saving the download.")?;drop(output);
    if total>0 && offset!=total {return Err("The download is incomplete. Retry to resume.".into());}
    job.phase("verifying");
    if digest(&path,job)?!=hash {
        // Only this exact, app-owned cache file is invalidated; no installed
        // resource or user media is touched. Retry must start fresh.
        std::fs::remove_file(&path).map_err(|_|"Cannot discard the corrupt download.")?;
        return Err("Download integrity check failed. Retry to download a clean copy.".into());
    }
    Ok(path)
}
fn parse_range(value:&str,offset:u64)->Result<u64,String>{
    let (range,total)=value.strip_prefix("bytes ").and_then(|s|s.split_once('/')).ok_or("Invalid download range.")?;
    let (start,end)=range.split_once('-').ok_or("Invalid download range.")?;
    let start=start.parse::<u64>().map_err(|_|"Invalid download range.")?;let end=end.parse::<u64>().map_err(|_|"Invalid download range.")?;
    let total=total.parse::<u64>().map_err(|_|"Invalid download total.")?;
    if start!=offset || end<start || end.checked_add(1)!=Some(total){return Err("The server returned an inconsistent download range.".into());}Ok(total)
}
fn safe(path:&Path)->bool{!path.as_os_str().is_empty() && path.components().all(|p|matches!(p,std::path::Component::Normal(_)))}
fn extract(path:&Path,dest:&Path,gzip:bool,job:&InstallJob)->Result<(),String>{
    extract_limited(path,dest,gzip,job,4*1024*1024*1024)
}
fn extract_limited(path:&Path,dest:&Path,gzip:bool,job:&InstallJob,limit:u64)->Result<(),String>{
    job.phase("extracting");std::fs::create_dir_all(dest).map_err(|_|"Cannot prepare pack extraction.")?;
    let input=File::open(path).map_err(|_|"Cannot read the pack archive.")?;
    let reader:Box<dyn Read>=if gzip{Box::new(flate2::read::GzDecoder::new(input))}else{Box::new(bzip2::read::BzDecoder::new(input))};
    let mut archive=tar::Archive::new(reader);let mut seen=HashSet::new();let mut total=0u64;
    for item in archive.entries().map_err(|_|"Invalid pack archive.")? {
        job.check_cancel()?;let mut entry=item.map_err(|_|"Cannot read the pack archive.")?;
        let raw=entry.path().map_err(|_|"Invalid archive path.")?.into_owned();
        if entry.header().entry_type().is_dir() && matches!(raw.to_str(),Some(".")|Some("./")){continue;}
        let relative=raw.strip_prefix("./").unwrap_or(&raw).to_path_buf();
        if !safe(&relative){return Err("Unsafe archive path.".into());}
        if entry.header().entry_type().is_dir(){continue;}
        if !entry.header().entry_type().is_file() || !seen.insert(relative.to_string_lossy().to_lowercase()) || seen.len()>100_000 {return Err("Unsupported or duplicate archive entry.".into());}
        total=total.checked_add(entry.size()).filter(|n|*n<=limit).ok_or("Pack archive is too large.")?;
        let target=dest.join(relative);if let Some(parent)=target.parent(){std::fs::create_dir_all(parent).map_err(|_|"Cannot create a pack folder.")?;}
        let mut output=std::fs::OpenOptions::new().create_new(true).write(true).open(target).map_err(|_|"Cannot extract the pack. Check disk space.")?;
        let mut buffer=vec![0;256*1024];loop{job.check_cancel()?;let n=entry.read(&mut buffer).map_err(|_|"Damaged pack archive.")?;if n==0{break;}output.write_all(&buffer[..n]).map_err(|_|"Cannot extract the pack. Check disk space.")?;}
    }
    Ok(())
}
fn copy(source:&Path,dest:&Path,job:&InstallJob)->Result<(),String>{
    job.check_cancel()?;job.phase("copying");
    if let Some(parent)=dest.parent(){std::fs::create_dir_all(parent).map_err(|_|"Cannot create a pack directory.")?;}
    let mut input=File::open(source).map_err(|_|"Cannot read the downloaded pack.")?;
    job.total.store(input.metadata().map_err(|_|"Cannot read file metadata.")?.len(),Ordering::Release);job.completed.store(0,Ordering::Release);
    let mut output=std::fs::OpenOptions::new().create_new(true).write(true).open(dest).map_err(|_|"Cannot create pack files. Check disk space.")?;
    let mut buffer=vec![0;256*1024];loop{job.check_cancel()?;let n=input.read(&mut buffer).map_err(|_|"Cannot read the downloaded pack.")?;if n==0{break;}output.write_all(&buffer[..n]).map_err(|_|"Cannot assemble the pack. Check disk space.")?;job.completed.fetch_add(n as u64,Ordering::Relaxed);}
    output.sync_all().map_err(|_|"Cannot finish writing the pack. Check disk space.")?;Ok(())
}
fn copy_tree(source:&Path,dest:&Path,job:&InstallJob)->Result<(),String>{
    for item in std::fs::read_dir(source).map_err(|_|"Downloaded pack is incomplete.")? {
        job.check_cancel()?;let entry=item.map_err(|_|"Cannot read the extracted pack.")?;let kind=entry.file_type().map_err(|_|"Cannot read pack metadata.")?;
        if kind.is_dir(){copy_tree(&entry.path(),&dest.join(entry.file_name()),job)?;}else if kind.is_file(){copy(&entry.path(),&dest.join(entry.file_name()),job)?;}else{return Err("Unsupported pack entry.".into());}
    }Ok(())
}
fn write(root:&Path,path:&str,data:&[u8])->Result<(),String>{let dest=root.join(path);if let Some(parent)=dest.parent(){std::fs::create_dir_all(parent).map_err(|_|"Cannot create pack metadata.")?;}std::fs::write(dest,data).map_err(|_|"Cannot save pack metadata.".into())}
fn text<'a>(value:&'a Value,key:&str)->Result<&'a str,String>{value[key].as_str().ok_or_else(||"Invalid built-in download inventory.".into())}
async fn asset(client:&reqwest::Client,entry:&Value,cache:&Path,job:&InstallJob)->Result<PathBuf,String>{fetch(client,text(entry,"url")?,text(entry,"sha256")?,entry["size"].as_u64().or_else(||entry["bytes"].as_u64()).unwrap_or(2*1024*1024*1024),cache,job).await}
/// Large CUDA runtimes exceed a release asset's size limit. Each part resumes
/// independently; the assembled archive must also match its compiled digest.
async fn runtime_asset(client:&reqwest::Client,entry:&Value,cache:&Path,job:&InstallJob,downloaded:&mut Vec<PathBuf>)->Result<PathBuf,String>{
    let Some(parts)=entry["parts"].as_array() else{return asset(client,entry,cache,job).await;};
    if parts.is_empty() || parts.len()>8{return Err("Invalid runtime parts.".into());}
    let bytes=entry["bytes"].as_u64().filter(|n|*n>0&&*n<=8*1024*1024*1024).ok_or("Invalid runtime size.")?;
    let hash=text(entry,"sha256")?;
    if hash.len()!=64 || !hash.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Invalid runtime checksum.".into());}
    let archive=cache.join(format!("{hash}.part"));
    job.file_count.store(parts.len() as u64,Ordering::Release);
    if std::fs::metadata(&archive).is_ok_and(|m|m.len()==bytes) && digest(&archive,job)?==hash {return Ok(archive);}
    let mut paths=Vec::new();let mut total=0u64;
    for part in parts {
        total=total.checked_add(part["bytes"].as_u64().ok_or("Invalid runtime part size.")?).filter(|n|*n<=bytes).ok_or("Invalid runtime parts.")?;
        let path=asset(client,part,cache,job).await?;downloaded.push(path.clone());paths.push(path);
    }
    if total!=bytes{return Err("Incomplete runtime inventory.".into());}
    job.phase("copying");job.total.store(bytes,Ordering::Release);job.completed.store(0,Ordering::Release);
    let mut assembled=tempfile::NamedTempFile::new_in(cache).map_err(|_|"Cannot assemble the runtime download.")?;
    let mut written=0u64;let mut buffer=vec![0;256*1024];
    for path in paths {
        let mut input=File::open(path).map_err(|_|"Cannot read a runtime part.")?;
        loop {job.check_cancel()?;let count=input.read(&mut buffer).map_err(|_|"Cannot read a runtime part.")?;if count==0{break;}
            written=written.checked_add(count as u64).filter(|n|*n<=bytes).ok_or("Runtime parts exceed the expected size.")?;
            assembled.write_all(&buffer[..count]).map_err(|_|"Cannot assemble the runtime. Check disk space.")?;job.completed.store(written,Ordering::Release);
        }
    }
    assembled.as_file().sync_all().map_err(|_|"Cannot finish assembling the runtime.")?;
    job.phase("verifying");
    if written!=bytes || digest(assembled.path(),job)?!=hash{return Err("Assembled runtime checksum failed. No pack was installed.".into());}
    job.check_cancel()?;assembled.persist(&archive).map_err(|_|"Cannot save the verified runtime archive.")?;
    Ok(archive)
}
fn inventory(root:&Path,base:&Path,job:&InstallJob,files:&mut Vec<Value>)->Result<(),String>{
    for item in std::fs::read_dir(root).map_err(|_|"Cannot check pack contents.")? {
        let entry=item.map_err(|_|"Cannot check pack contents.")?;let kind=entry.file_type().map_err(|_|"Cannot check pack metadata.")?;
        if kind.is_dir(){inventory(&entry.path(),base,job,files)?;}else if kind.is_file(){files.push(json!({"path":entry.path().strip_prefix(base).map_err(|_|"Invalid pack path.")?.to_string_lossy().replace('\\',"/"),"sha256":digest(&entry.path(),job)?}));}else{return Err("Unsupported pack entry.".into());}
    }Ok(())
}
pub async fn download(id:&str,destination:&Path,cache:&Path,job:Arc<InstallJob>)->Result<(),String>{
    check_id(id)?;if !supported(){return Err("These offline packs currently support Windows x64.".into());}
    if installed(destination,id){return Ok(());}
    let upgrading=destination.exists() && matches!(id,"voxcpm2-story"|"voxcpm2-gpu");
    if destination.exists() && !upgrading{return Err("An incomplete pack folder already exists. Its contents were not changed.".into());}
    let parent=destination.parent().ok_or("Invalid pack destination.")?;std::fs::create_dir_all(parent).map_err(|_|"Cannot create pack storage.")?;
    let needed=if upgrading {512*1024*1024}else if id=="voxcpm2-gpu" {
        let lock:Value=serde_json::from_str(include_str!("../../../../scripts/voxcpm-gpu-runtime.lock.json")).map_err(|_|"Invalid GPU runtime lock.")?;
        let size=|key:&str|lock[key].as_u64().filter(|n|*n>0&&*n<=8*1024*1024*1024).ok_or("Invalid GPU runtime size.");
        // Parts + assembled archive + extracted runtime, with a 1 GiB margin.
        2*size("bytes")?+size("unpacked_bytes")?+1024*1024*1024
    }else if id=="voxcpm2"{13*1024*1024*1024}else{3*1024*1024*1024};
    if fs2::available_space(parent).map_err(|_|"Cannot check available disk space.")?<needed {return Err(format!("Free at least {} GB before installing this pack.",needed.div_ceil(1024*1024*1024)));}
    let temporary=tempfile::Builder::new().prefix(".offline-install-").tempdir_in(parent).map_err(|_|"Cannot stage the offline pack.")?;
    let stage=temporary.path().join("pack");std::fs::create_dir(&stage).map_err(|_|"Cannot stage the offline pack.")?;
    let client=client()?;let mut downloaded=Vec::new();
    if upgrading {
        worker_update::reuse(destination,&stage,id,&job)?;
        worker_update::update(&client,&stage,id,cache,&job,&mut downloaded).await?;
    }else if matches!(id,"voxcpm2-story"|"voxcpm2-gpu") {
        let runtime:Value=serde_json::from_str(if id=="voxcpm2-gpu"{include_str!("../../../../scripts/voxcpm-gpu-runtime.lock.json")}else{include_str!("../../../../scripts/voxcpm-story-runtime.lock.json")}).map_err(|_|"Invalid voice runtime lock.")?;
        job.file_count.store(1,Ordering::Release);
        let archive=runtime_asset(&client,&runtime,cache,&job,&mut downloaded).await?;
        extract_limited(&archive,&stage,true,&job,if id=="voxcpm2-gpu"{8*1024*1024*1024}else{4*1024*1024*1024})?;downloaded.push(archive);
        worker_update::update(&client,&stage,id,cache,&job,&mut downloaded).await?;
        job.phase("verifying");super::voxcpm::verify_story_runtime(&stage,&job.cancel)?;
        if id=="voxcpm2-gpu" && !super::voxcpm::gpu_installed(&stage){return Err("This pack does not support device selection.".into());}
    }else if id=="voxcpm2" {
        let runtime:Value=serde_json::from_str(include_str!("../../../../scripts/voxcpm-runtime.lock.json")).map_err(|_|"Invalid runtime lock.")?;
        let model:Value=serde_json::from_str(include_str!("../../../../scripts/voxcpm-model.lock.json")).map_err(|_|"Invalid model lock.")?;
        let files=model["files"].as_array().ok_or("Invalid model lock.")?;
        job.file_count.store(files.len() as u64+1,Ordering::Release);
        let archive=asset(&client,&runtime,cache,&job).await?;extract(&archive,&stage,true,&job)?;downloaded.push(archive);
        for file in files {
            let path=text(file,"path")?;if !safe(Path::new(path)){return Err("Invalid model path.".into());}
            let url=format!("https://huggingface.co/{}/resolve/{}/{}",text(&model,"repository")?,text(&model,"revision")?,path);
            let asset=fetch(&client,&url,text(file,"sha256")?,file["size"].as_u64().ok_or("Invalid model size.")?,cache,&job).await?;
            copy(&asset,&stage.join("model").join(path),&job)?;downloaded.push(asset);
        }
        worker_update::update(&client,&stage,id,cache,&job,&mut downloaded).await?;
        job.phase("verifying");super::voxcpm::verify(&stage,&job.cancel)?;
    }else{
        let voice=id=="kokoro";
        let lock:Value=serde_json::from_str(if voice{include_str!("../../../../scripts/local-voice.lock.json")}else{include_str!("../../../../scripts/local-speech.lock.json")}).map_err(|_|"Invalid offline pack lock.")?;
        job.file_count.store(if voice{3+lock["sources"].as_array().ok_or("Invalid source lock.")?.len() as u64}else{2+lock["model"]["files"].as_array().ok_or("Invalid model lock.")?.len() as u64+lock["notices"].as_array().ok_or("Invalid notice lock.")?.len() as u64},Ordering::Release);
        let runtime=asset(&client,&lock["runtime"],cache,&job).await?;let extracted=temporary.path().join("runtime");extract(&runtime,&extracted,false,&job)?;downloaded.push(runtime);
        let source=extracted.join(text(&lock["runtime"],"directory")?);
        for item in std::fs::read_dir(source.join("lib")).map_err(|_|"Downloaded runtime is incomplete.")? {
            let entry=item.map_err(|_|"Cannot read runtime files.")?;if entry.path().extension().is_some_and(|ext|ext=="dll"){copy(&entry.path(),&stage.join("runtime").join(entry.file_name()),&job)?;}
        }
        for name in if voice{vec!["sherpa-onnx-offline-tts.exe"]}else{vec!["sherpa-onnx-offline.exe","sherpa-onnx-vad.exe"]}{copy(&source.join("bin").join(name),&stage.join("runtime").join(name),&job)?;}
        if voice {
            let archive=asset(&client,&lock["model"],cache,&job).await?;let extracted=temporary.path().join("model");extract(&archive,&extracted,false,&job)?;downloaded.push(archive);
            let source=extracted.join(text(&lock["model"],"directory")?);
            for file in lock["model"]["files"].as_array().ok_or("Invalid voice model lock.")?{if digest(&source.join(text(file,"name")?),&job)?!=text(file,"sha256")?{return Err("Voice model integrity check failed.".into());}}
            for name in ["model.onnx","voices.bin","tokens.txt"]{copy(&source.join(name),&stage.join("model").join(name),&job)?;}
            copy_tree(&source.join("espeak-ng-data"),&stage.join("model/espeak-ng-data"),&job)?;
            copy(&source.join("LICENSE"),&stage.join("licenses/Kokoro-LICENSE.txt"),&job)?;copy(&source.join("README.md"),&stage.join("licenses/Voice-model-card.txt"),&job)?;
            for source in lock["sources"].as_array().ok_or("Invalid voice source lock.")?{let path=asset(&client,source,cache,&job).await?;copy(&path,&stage.join("sources").join(text(source,"name")?),&job)?;downloaded.push(path);}
            let path=fetch(&client,"https://raw.githubusercontent.com/csukuangfj/espeak-ng/ed530aa113046142eb5115cf2fc9157854d0ffe1/COPYING","8ceb4b9ee5adedde47b31e975c1d90c73ad27b6b165a1dcd80c7c545eb65b903",1024*1024,cache,&job).await?;
            copy(&path,&stage.join("licenses/GPL-3.0.txt"),&job)?;downloaded.push(path);
            write(&stage,"licenses/Distribution-and-build-information.md",include_bytes!("../../../../docs/local-voice.md"))?;
            write(&stage,"sources/asset-inventory.json",include_bytes!("../../../../scripts/local-voice.lock.json"))?;
        }else {
            for file in lock["model"]["files"].as_array().ok_or("Invalid caption model lock.")?{
                let url=format!("{}/{}",text(&lock["model"],"base_url")?,text(file,"name")?);
                let path=fetch(&client,&url,text(file,"sha256")?,1024*1024*1024,cache,&job).await?;
                copy(&path,&stage.join("model").join(text(file,"name")?),&job)?;downloaded.push(path);
            }
            let path=asset(&client,&lock["vad"],cache,&job).await?;copy(&path,&stage.join("model/silero_vad.onnx"),&job)?;downloaded.push(path);
            for notice in lock["notices"].as_array().ok_or("Invalid caption notices.")?{let path=asset(&client,notice,cache,&job).await?;copy(&path,&stage.join("licenses").join(text(notice,"name")?),&job)?;downloaded.push(path);}
            write(&stage,"licenses/Distribution-and-source-information.md",include_bytes!("../../../../docs/local-speech.md"))?;
        }
        job.phase("verifying");let mut files=Vec::new();inventory(&stage,&stage,&job,&mut files)?;
        let manifest=json!({"version":1,"engine":"sherpa-onnx-1.13.8","model":if voice{"kokoro-en-v0_19"}else{"parakeet-tdt-0.6b-v2-int8"},"files":files});
        write(&stage,"bundle.json",&serde_json::to_vec(&manifest).map_err(|_|"Cannot save pack inventory.")?)?;
        if voice{VoiceSynth::open_cancellable(stage.clone(),&job.cancel)?;}else{Recognizer::open_cancellable(stage.clone(),&job.cancel)?;}
    }
    job.check_cancel()?;job.phase("finishing");
    worker_update::publish(&stage,destination,&job)?;
    // Exact app-owned, verified cache paths only; installed files persist.
    for path in downloaded{let _=std::fs::remove_file(path);}
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const BODY:&[u8]=b"Kelios download fixture.";
    #[test]
    fn range_validation_is_strict(){
        assert_eq!(parse_range("bytes 5-9/10",5).unwrap(),10);
        for value in ["bytes 4-9/10","bytes 5-8/10","bytes 8-5/10","bytes 5-9/*","5-9/10","bytes -1-9/10"]{assert!(parse_range(value,5).is_err(),"{value}");}
    }
    #[test]
    fn archives_reject_links_and_traversal(){
        assert!(!safe(Path::new("../escape")));assert!(!safe(Path::new("/escape")));
        #[cfg(windows)] assert!(!safe(Path::new("C:\\escape")));
        let temp=tempfile::tempdir().unwrap();let archive=temp.path().join("bad.tar.gz");
        let gzip=flate2::write::GzEncoder::new(File::create(&archive).unwrap(),flate2::Compression::default());
        let mut tar=tar::Builder::new(gzip);let mut header=tar::Header::new_gnu();header.set_entry_type(tar::EntryType::Symlink);header.set_size(0);header.set_link_name("../outside").unwrap();header.set_cksum();
        tar.append_data(&mut header,"link",std::io::empty()).unwrap();tar.into_inner().unwrap().finish().unwrap();
        assert!(extract(&archive,&temp.path().join("extract"),true,&InstallJob::new()).is_err());assert!(!temp.path().join("outside").exists());
    }
    #[tokio::test]
    #[ignore="Run against the local Postman simulation; no live provider or account required"]
    async fn download_http_contract(){
        let base=std::env::var("KELIOS_DOWNLOAD_TEST_BASE").expect("Set the local simulation base URL");assert!(base.starts_with("http://127.0.0.1:"));
        let client=client().unwrap();let hash=format!("{:x}",Sha256::digest(BODY));
        for route in ["file","ignore-range"] {
            let temp=tempfile::tempdir().unwrap();let part=temp.path().join(format!("{hash}.part"));std::fs::write(&part,&BODY[..5]).unwrap();
            let job=InstallJob::new();let path=fetch(&client,&format!("{base}/{route}"),&hash,1024,temp.path(),&job).await.unwrap();
            assert_eq!(std::fs::read(&path).unwrap(),BODY);assert_eq!(job.snapshot().completed,BODY.len() as u64);
            // A verified cache is reusable even if the provider is unavailable.
            assert_eq!(fetch(&client,"http://127.0.0.1:1/unreachable",&hash,1024,temp.path(),&job).await.unwrap(),path);
        }
        for route in ["missing","error","oversize","corrupt","bad-range"] {
            let temp=tempfile::tempdir().unwrap();let path=temp.path().join(format!("{hash}.part"));
            if route=="bad-range"{std::fs::write(&path,&BODY[..5]).unwrap();}
            assert!(fetch(&client,&format!("{base}/{route}"),&hash,1024,temp.path(),&InstallJob::new()).await.is_err(),"{route}");
            if route=="corrupt"{assert!(!path.exists(),"Corrupt cache must not be resumed");}
        }
        let temp=tempfile::tempdir().unwrap();let job=Arc::new(InstallJob::new());let cancel=job.clone();
        tokio::spawn(async move{tokio::time::sleep(Duration::from_millis(150)).await;cancel.cancel.store(true,Ordering::Release);});
        let start=Instant::now();assert!(fetch(&client,&format!("{base}/slow"),&hash,1024,temp.path(),&job).await.is_err());assert!(start.elapsed()<Duration::from_secs(2));
        // Multipart assembly exercises real HTTP/range semantics for every part,
        // followed by a second, independent integrity check of the whole file.
        let temp=tempfile::tempdir().unwrap();let mut downloaded=Vec::new();
        let part=|name:&str,body:&[u8]|json!({"url":format!("{base}/{name}"),"bytes":body.len(),"sha256":format!("{:x}",Sha256::digest(body))});
        let mut lock=json!({"bytes":BODY.len(),"sha256":hash,"parts":[part("part-a",&BODY[..10]),part("part-b",&BODY[10..])]});
        let first_hash=lock["parts"][0]["sha256"].as_str().unwrap();
        std::fs::write(temp.path().join(format!("{first_hash}.part")),&BODY[..5]).unwrap();
        let archive=runtime_asset(&client,&lock,temp.path(),&InstallJob::new(),&mut downloaded).await.unwrap();
        assert_eq!(std::fs::read(&archive).unwrap(),BODY);assert_eq!(downloaded.len(),2);
        lock["parts"][0]["url"]="http://127.0.0.1:1/unreachable".into();
        assert_eq!(runtime_asset(&client,&lock,temp.path(),&InstallJob::new(),&mut downloaded).await.unwrap(),archive);
        let fail=tempfile::tempdir().unwrap();lock["parts"][0]=part("part-a",&BODY[..10]);lock["parts"][1]["url"]=format!("{base}/missing").into();
        assert!(runtime_asset(&client,&lock,fail.path(),&InstallJob::new(),&mut downloaded).await.is_err());
        assert!(!fail.path().join(format!("{hash}.part")).exists());
        lock["parts"][1]=part("part-b",&BODY[10..]);lock["sha256"]="0".repeat(64).into();
        assert!(runtime_asset(&client,&lock,fail.path(),&InstallJob::new(),&mut downloaded).await.unwrap_err().contains("checksum failed"));
        assert!(!fail.path().join(format!("{}.part","0".repeat(64))).exists());
    }
    #[tokio::test]
    #[ignore="Explicit real upstream download/install acceptance; writes only a new target test directory"]
    async fn real_pack_download_install(){
        let id=std::env::var("KELIOS_TEST_DOWNLOAD_PACK").expect("Set kokoro, captions, or voxcpm2");check_id(&id).unwrap();
        let target=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target");
        let test_root=if let Some(reuse)=std::env::var_os("KELIOS_TEST_DOWNLOAD_REUSE") {
            let reuse=dunce::canonicalize(PathBuf::from(reuse)).unwrap();let target=dunce::canonicalize(&target).unwrap();
            assert!(reuse.starts_with(&target) && reuse!=target && reuse.file_name().unwrap().to_string_lossy().starts_with("offline-pack-acceptance-"));reuse
        }else{tempfile::Builder::new().prefix("offline-pack-acceptance-").tempdir_in(target).unwrap().keep()};
        let cache=test_root.join("cache");
        // Reuse the already downloaded model for VoxCPM2 tests without another
        // five-GB network transfer. Hard links do not modify its source bytes.
        if id=="voxcpm2" {
            if let Some(source)=std::env::var_os("KELIOS_TEST_VOX_MODEL") {
                std::fs::create_dir_all(&cache).unwrap();let source=PathBuf::from(source);
                let lock:Value=serde_json::from_str(include_str!("../../../../scripts/voxcpm-model.lock.json")).unwrap();
                for file in lock["files"].as_array().unwrap(){std::fs::hard_link(source.join(file["path"].as_str().unwrap()),cache.join(format!("{}.part",file["sha256"].as_str().unwrap()))).unwrap();}
            }
        }
        let job=Arc::new(InstallJob::new());let dest=test_root.join("installed");let start=Instant::now();
        if let Err(error)=download(&id,&dest,&cache,job).await {panic!("{error}; retained cache for retry: {}",test_root.display());}assert!(installed(&dest,&id));
        println!("Real {id} download + verified installation passed in {:.2}s: {}",start.elapsed().as_secs_f64(),test_root.display());
    }
    #[test]
    #[ignore="Smoke inference with an explicitly selected downloaded acceptance pack"]
    fn real_downloaded_pack_inference(){
        let id=std::env::var("KELIOS_TEST_DOWNLOAD_PACK").expect("Set kokoro or captions");
        let root=dunce::canonicalize(PathBuf::from(std::env::var_os("KELIOS_TEST_INSTALLED_PACK").expect("Set the downloaded acceptance pack path"))).unwrap();
        let target=dunce::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target")).unwrap();
        assert!(root.starts_with(target));assert!(installed(&root,&id));
        let cancel=AtomicBool::new(false);
        if id=="kokoro" {
            let output=root.parent().unwrap().join(format!("speech-smoke-{}.wav",uuid::Uuid::new_v4()));
            VoiceSynth::open_cancellable(root,&cancel).unwrap().generate("Hello. Your voiceover is ready.",&output,&cancel).unwrap();
            let bytes=std::fs::read(&output).unwrap();assert!(bytes.starts_with(b"RIFF") && bytes.len()>32000);
            assert!(bytes[44..].iter().any(|byte|*byte!=0));println!("Downloaded Kokoro generated real speech: {}",output.display());
        }else if id=="captions" {
            let wav=kelios_encode::extract_analysis_audio_wav(&root.join("model/test_wavs/0.wav"),0.0,30.0,&cancel).unwrap();
            let duration=((wav.len()-44)/2) as u64*1_000_000/16000;
            let words=Recognizer::open_cancellable(root,&cancel).unwrap().transcribe(&wav,0,duration,1_000_000,&cancel).unwrap();
            assert!(!words.is_empty());assert!(words.windows(2).all(|w|w[0].end<=w[1].start));println!("Downloaded caption pack recognized {} timed words",words.len());
        }else{panic!("Use the four-mode frozen worker acceptance for VoxCPM2");}
    }
}
