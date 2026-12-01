//! Prototype: track a dedicated AI server and all child workers in a Windows job.
use std::{ffi::c_void, os::windows::io::AsRawHandle, process::Child, thread, time::{Duration, Instant}};
use windows::{core::PCWSTR, Win32::{Foundation::{CloseHandle, HANDLE}, System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject}}};

pub struct AiJob { handle: HANDLE }
// The handle is exclusively owned; the kernel supports access from any thread.
unsafe impl Send for AiJob {}

impl AiJob {
    pub fn attach(child: &mut Child) -> Result<Self, String> {
        unsafe {
            let handle = match CreateJobObjectW(None, PCWSTR::null()) {
                Ok(handle) => handle,
                Err(e) => { let _ = child.kill(); let _ = child.wait(); return Err(e.to_string()); }
            };
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if let Err(e) = SetInformationJobObject(handle, JobObjectExtendedLimitInformation, &info as *const _ as *const c_void, std::mem::size_of_val(&info) as u32) {
                let _ = CloseHandle(handle); let _ = child.kill(); let _ = child.wait(); return Err(e.to_string());
            }
            if let Err(e) = AssignProcessToJobObject(handle, HANDLE(child.as_raw_handle() as *mut c_void)) {
                let _ = CloseHandle(handle); let _ = child.kill(); let _ = child.wait(); return Err(e.to_string());
            }
            Ok(Self { handle })
        }
    }
    pub fn active(&self) -> Result<u32, String> {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        unsafe { QueryInformationJobObject(Some(self.handle), JobObjectBasicAccountingInformation, &mut info as *mut _ as *mut c_void, std::mem::size_of_val(&info) as u32, None).map_err(|e| e.to_string())?; }
        Ok(info.ActiveProcesses)
    }
    pub fn stop(&self) -> Result<(), String> {
        unsafe { TerminateJobObject(self.handle, 1).map_err(|e| e.to_string())?; }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if self.active()? == 0 { return Ok(()); }
            if Instant::now() >= deadline { return Err("AI processes did not stop in time".into()); }
            thread::sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for AiJob { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.handle); } } }

/// The recording start and AI startup must use the same gate. In production,
/// the gate must remain held until the recording engine reports it has started.
pub struct Gate { active: Option<AiJob>, recording: bool, serial: u64 }
impl Gate {
    pub fn new() -> Self { Self { active: None, recording: false, serial: 0 } }
    pub fn install(&mut self, job: AiJob) -> Result<(), String> {
        if self.recording || self.active.is_some() { job.stop()?; return Err("AI is unavailable while recording or another request is running".into()); }
        self.active = Some(job); Ok(())
    }
    pub fn recording_starting(&mut self) -> Result<(), String> {
        if let Some(job) = &self.active { job.stop()?; }
        self.active = None;
        self.recording = true;
        Ok(())
    }
    pub fn recording_stopped(&mut self) { self.recording = false; }
    pub fn finish(&mut self) -> Result<(), String> {
        if let Some(job) = &self.active { job.stop()?; }
        self.active = None;
        Ok(())
    }
    pub fn token(&mut self) -> u64 { self.serial = self.serial.wrapping_add(1); self.serial }
    pub fn active_processes(&self) -> Result<u32,String> { self.active.as_ref().map_or(Ok(0), |job| job.active()) }
    pub fn busy(&self) -> bool { self.active.is_some() }
    pub fn finish_if_current(&mut self, serial: u64) -> Result<(), String> {
        if self.serial == serial { self.finish()?; }
        Ok(())
    }
}
impl Default for Gate { fn default() -> Self { Self::new() } }

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::windows::process::CommandExt, process::{Command, Stdio}};
    #[test]
    fn stops_server_and_spawned_worker() {
        // Delay the worker until after the parent joins the job, like the AI server:
        // it cannot start a model worker until Hindsight sends a request.
        let mut child = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", "Start-Sleep -Milliseconds 800; Start-Process -WindowStyle Hidden -FilePath ping.exe -ArgumentList '-t','127.0.0.1'; Start-Sleep -Seconds 30"]).creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let job = AiJob::attach(&mut child).unwrap();
        thread::sleep(Duration::from_secs(2));
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.active().unwrap() < 2 && Instant::now() < deadline { thread::sleep(Duration::from_millis(30)); }
        assert!(job.active().unwrap() >= 2, "worker must be in the same job");
        job.stop().unwrap();
        assert_eq!(job.active().unwrap(), 0);
        let _ = child.wait();
    }
    #[test]
    fn recording_gate_stops_active_and_rejects_new_work() {
        fn spawn() -> (Child, AiJob) {
            let mut child = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", "Start-Sleep -Seconds 30"]).creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            let job = AiJob::attach(&mut child).unwrap(); (child, job)
        }
        let (mut first, job) = spawn();
        let mut gate = Gate::new(); gate.install(job).unwrap();
        gate.recording_starting().unwrap();
        assert!(first.wait().is_ok());
        let (mut second, job) = spawn();
        assert!(gate.install(job).is_err());
        assert!(second.wait().is_ok());
        gate.recording_stopped();
        let (mut third, job) = spawn();
        gate.install(job).unwrap(); gate.finish().unwrap();
        assert!(third.wait().is_ok());
    }
    #[test]
    #[ignore = "downloads and loads a real model; run explicitly"]
    fn real_ollama_stops_during_generation() {
        use std::io::Write;
        use std::net::{TcpListener, TcpStream};
        let exe = std::env::var("HINDSIGHT_TEST_OLLAMA").expect("runtime path");
        let models = std::env::var("HINDSIGHT_TEST_MODELS").expect("models path");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap(); drop(listener);
        let host = format!("http://{addr}");
        let mut server = Command::new(&exe).arg("serve").env("OLLAMA_HOST", &host).env("OLLAMA_MODELS", &models).env("OLLAMA_NO_CLOUD", "1").creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let job = AiJob::attach(&mut server).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while TcpStream::connect(addr).is_err() { assert!(Instant::now() < deadline, "server did not start"); thread::sleep(Duration::from_millis(100)); }
        let status = Command::new(&exe).args(["pull", "qwen3:4b"]).env("OLLAMA_HOST", &host).env("OLLAMA_MODELS", &models).env("OLLAMA_NO_CLOUD", "1").creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap();
        assert!(status.success(), "model download failed");
        let mut stream = TcpStream::connect(addr).unwrap();
        let body = r#"{"model":"qwen3:4b","prompt":"Write a long description of an action montage.","stream":false,"keep_alive":0}"#;
        write!(stream, "POST /api/generate HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        let deadline = Instant::now() + Duration::from_secs(90);
        while job.active().unwrap() < 2 && Instant::now() < deadline { thread::sleep(Duration::from_millis(100)); }
        assert!(job.active().unwrap() >= 2, "model worker did not start");
        job.stop().unwrap();
        assert_eq!(job.active().unwrap(), 0);
        let _ = server.wait();
    }
}
