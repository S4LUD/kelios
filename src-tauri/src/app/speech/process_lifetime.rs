//! A background worker must stop when Kelios exits, including abnormal exits.
use std::{os::windows::io::AsRawHandle,process::Child};
use windows::{core::PCWSTR,Win32::{Foundation::{CloseHandle,HANDLE},System::JobObjects::*}};

pub(super) struct WorkerLifetime(HANDLE);
impl WorkerLifetime {
    pub(super) fn attach(child:&Child)->Result<Self,String> {
        unsafe {
            let owner=Self(CreateJobObjectW(None,PCWSTR::null()).map_err(|_|"Cannot prepare background voice ownership.")?);
            let mut limits=JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(owner.0,JobObjectExtendedLimitInformation,
                &limits as *const _ as *const _,std::mem::size_of_val(&limits) as u32)
                .map_err(|_|"Cannot protect the background speech worker.")?;
            AssignProcessToJobObject(owner.0,HANDLE(child.as_raw_handle()))
                .map_err(|_|"Cannot attach the background speech worker.")?;
            Ok(owner)
        }
    }
}
impl Drop for WorkerLifetime {fn drop(&mut self){unsafe{let _=CloseHandle(self.0);}}}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn releasing_owner_stops_the_worker() {
        use std::os::windows::process::CommandExt;
        let mut child=std::process::Command::new("cmd.exe").args(["/c","ping -n 30 127.0.0.1 >nul"])
            .creation_flags(0x0800_0000).spawn().unwrap();
        let owner=WorkerLifetime::attach(&child).unwrap();drop(owner);
        let start=std::time::Instant::now();
        while child.try_wait().unwrap().is_none(){assert!(start.elapsed().as_secs()<5);std::thread::sleep(std::time::Duration::from_millis(10));}
    }
}
