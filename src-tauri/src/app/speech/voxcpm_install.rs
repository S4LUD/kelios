//! One app-wide install, independent of editor/dialog lifetimes.
use super::*;
use std::io::Write;
use std::sync::{Arc,Mutex,OnceLock,atomic::AtomicU64};

pub struct InstallJob {
    pub pack_id:String,
    started:Instant,
    finished_seconds:AtomicU64,
    pub cancel:AtomicBool,
    pub completed:AtomicU64,
    pub total:AtomicU64,
    pub file_index:AtomicU64,pub file_count:AtomicU64,pub bytes_per_second:AtomicU64,
    state:Mutex<(String,Option<String>)>,
}
#[derive(Clone,Serialize)]
pub struct InstallStatus {
    pub pack_id:String,pub file_index:u64,pub file_count:u64,pub bytes_per_second:u64,
    pub state:String,pub completed:u64,pub total:u64,pub elapsed_seconds:u64,pub error:Option<String>,
}
impl InstallJob {
    #[cfg(test)]
    pub(crate) fn new()->Self {Self::for_pack("voxcpm2")}
    fn for_pack(pack_id:&str)->Self {Self{pack_id:pack_id.into(),started:Instant::now(),finished_seconds:AtomicU64::new(0),cancel:AtomicBool::new(false),completed:AtomicU64::new(0),total:AtomicU64::new(0),file_index:AtomicU64::new(0),file_count:AtomicU64::new(0),bytes_per_second:AtomicU64::new(0),state:Mutex::new(("choosing".into(),None))}}
    pub fn check_cancel(&self)->Result<(),String>{if self.cancel.load(Ordering::Acquire){Err("Voice pack installation canceled.".into())}else{Ok(())}}
    pub fn phase(&self,phase:&str){self.state.lock().unwrap().0=phase.into();}
    pub fn finish(&self,result:Result<(),String>){
        let mut state=self.state.lock().unwrap();
        self.finished_seconds.store(self.started.elapsed().as_secs().saturating_add(1),Ordering::Release);
        if let Err(ref e)=result {
            if !self.cancel.load(Ordering::Acquire) {
                crate::record_release_error(e);
            }
        }
        *state=match result {Ok(())=>("ready".into(),None),Err(_) if self.cancel.load(Ordering::Acquire)=>("canceled".into(),None),Err(e)=>("failed".into(),Some(e))};
    }
    pub fn snapshot(&self)->InstallStatus {
        let state=self.state.lock().unwrap();
        let finished=self.finished_seconds.load(Ordering::Acquire);
        InstallStatus{pack_id:self.pack_id.clone(),file_index:self.file_index.load(Ordering::Acquire),file_count:self.file_count.load(Ordering::Acquire),bytes_per_second:self.bytes_per_second.load(Ordering::Acquire),state:state.0.clone(),error:state.1.clone(),completed:self.completed.load(Ordering::Acquire),total:self.total.load(Ordering::Acquire),elapsed_seconds:if finished==0{self.started.elapsed().as_secs()}else{finished-1}}
    }
}
fn slot()->&'static Mutex<Option<Arc<InstallJob>>>{static SLOT:OnceLock<Mutex<Option<Arc<InstallJob>>>>=OnceLock::new();SLOT.get_or_init(||Mutex::new(None))}
fn active(state:&str)->bool{matches!(state,"choosing"|"preparing"|"copying"|"finishing"|"downloading"|"extracting"|"verifying"|"retrying")}
pub fn reserve_pack(pack_id:&str)->Result<(Arc<InstallJob>,bool),String>{
    let mut slot=slot().lock().unwrap();
    if let Some(job)=slot.as_ref().filter(|job|active(&job.snapshot().state)){
        return if job.pack_id==pack_id {Ok((job.clone(),false))}else{Err("Another offline pack is installing. Wait for it to finish or cancel it first.".into())};
    }
    let job=Arc::new(InstallJob::for_pack(pack_id));*slot=Some(job.clone());Ok((job,true))
}
pub fn status()->InstallStatus {
    slot().lock().unwrap().as_ref().map(|job|job.snapshot()).unwrap_or(InstallStatus{pack_id:String::new(),file_index:0,file_count:0,bytes_per_second:0,state:"idle".into(),completed:0,total:0,elapsed_seconds:0,error:None})
}
pub fn cancel_pack(pack_id:&str){if let Some(job)=slot().lock().unwrap().as_ref(){if job.pack_id==pack_id && active(&job.snapshot().state){job.cancel.store(true,Ordering::Release);}}}

// Cancellation and progress are bounded to one 256 KiB chunk, even for the
// multi-gigabyte weights. A staging TempDir removes partial copies on failure.
pub(super) fn transfer(source:&Path,target:Option<&Path>,expected:&str,cancel:&AtomicBool,progress:&mut impl FnMut(u64))->Result<(),String>{
    let mut input=File::open(source).map_err(|_|"Cannot read the voice pack.")?;
    let mut output=target.map(|path|std::fs::OpenOptions::new().create_new(true).write(true).open(path)).transpose()
        .map_err(|_|"Cannot create a voice pack file. Check available disk space.")?;
    let mut hash=Sha256::new();let mut buffer=vec![0u8;256*1024];
    loop {
        if cancel.load(Ordering::Acquire){return Err("Voice pack operation canceled.".into());}
        let count=input.read(&mut buffer).map_err(|_|"Cannot read the voice pack.")?;
        if count==0 {break;}
        if let Some(output)=output.as_mut(){output.write_all(&buffer[..count]).map_err(|_|"Cannot copy the voice pack. Check available disk space.")?;}
        hash.update(&buffer[..count]);progress(count as u64);
    }
    if format!("{:x}",hash.finalize())!=expected{return Err("Voice pack integrity check failed. The installed pack was not changed.".into());}
    if let Some(output)=output.as_mut(){output.sync_all().map_err(|_|"Cannot finish writing the voice pack. Check available disk space.")?;}
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completed_jobs_do_not_keep_advancing_the_elapsed_timer(){
        let mut job=InstallJob::new();job.started=Instant::now()-Duration::from_secs(30);job.finish(Ok(()));
        let elapsed=job.snapshot().elapsed_seconds;job.started=Instant::now()-Duration::from_secs(90);
        assert_eq!(job.snapshot().elapsed_seconds,elapsed);
    }
    #[test]
    fn streaming_copy_hash_progress_and_cancellation(){
        let temp=tempfile::tempdir().unwrap();let source=temp.path().join("source");let dest=temp.path().join("dest");
        let bytes=vec![42u8;700_000];std::fs::write(&source,&bytes).unwrap();
        let hash=format!("{:x}",Sha256::digest(&bytes));let cancel=AtomicBool::new(false);let mut done=0;
        transfer(&source,Some(&dest),&hash,&cancel,&mut |n|done+=n).unwrap();
        assert_eq!(done,bytes.len() as u64);assert_eq!(std::fs::read(&dest).unwrap(),bytes);
        assert!(transfer(&source,None,&"0".repeat(64),&cancel,&mut |_|{}).is_err());
        cancel.store(true,Ordering::Release);
        assert!(transfer(&source,None,&hash,&cancel,&mut |_|panic!("canceled reads must not proceed")).is_err());
    }
    #[test]
    fn cancellation_between_chunks_and_no_overwrite(){
        let temp=tempfile::tempdir().unwrap();let source=temp.path().join("source");let dest=temp.path().join("dest");
        std::fs::write(&source,vec![42;700_000]).unwrap();std::fs::write(&dest,b"keep").unwrap();
        let cancel=AtomicBool::new(false);
        assert!(transfer(&source,Some(&dest),"",&cancel,&mut |_|{}).is_err());
        assert_eq!(std::fs::read(&dest).unwrap(),b"keep");
        let mut done=0;assert!(transfer(&source,None,"",&cancel,&mut |n|{done+=n;cancel.store(true,Ordering::Release);}).is_err());
        assert_eq!(done,256*1024);
    }
    #[test]
    fn one_job_at_a_time_and_terminal_status(){
        let (job,started)=reserve_pack("voxcpm2").unwrap();assert!(started);
        let (same,started)=reserve_pack("voxcpm2").unwrap();assert!(!started);assert!(Arc::ptr_eq(&job,&same));
        assert!(reserve_pack("kokoro").is_err(),"Different engines must not install concurrently");
        job.phase("copying");assert_eq!(status().state,"copying");cancel_pack("kokoro");assert!(job.check_cancel().is_ok());
        cancel_pack("voxcpm2");assert!(job.check_cancel().is_err());
        job.finish(Err("canceled".into()));assert_eq!(status().state,"canceled");
        let (next,started)=reserve_pack("kokoro").unwrap();assert!(started);next.finish(Ok(()));assert_eq!(status().state,"ready");
    }
}
