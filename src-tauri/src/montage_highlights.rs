//! On-demand visual analysis. All decoding, networking and inference happen in
//! one child job, so recording-start cannot leave a decoder or model behind.
use std::{io::{BufRead, BufReader, Write}, path::PathBuf, process::{Command, Stdio}, os::windows::process::CommandExt};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use crate::{AppState, montage_ai_job::AiJob};

struct WorkerCleanup { app: AppHandle, token: u64 }
impl Drop for WorkerCleanup { fn drop(&mut self) { { let _ = self.app.state::<AppState>().ai_gate.lock().unwrap_or_else(|e| e.into_inner()).finish_if_current(self.token); } } }
struct FramesDir(PathBuf);
impl Drop for FramesDir { fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);} }

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all="camelCase")]
pub struct InputPiece { pub path: String, pub start: f64, pub end: f64 }
#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(rename_all="camelCase")]
pub struct Highlight { pub index: usize, pub moment: f64, pub kind: String, pub evidence: String }

pub(crate) fn model_paths(app: &AppHandle) -> Result<(PathBuf, PathBuf), String> {
    let root=app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("montage-ai");
    let config: serde_json::Value=std::fs::read(root.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let exe=std::env::var_os("HINDSIGHT_AI_RUNTIME").map(PathBuf::from).or_else(|| config["runtime"].as_str().map(PathBuf::from)).unwrap_or_else(|| root.join("ollama.exe"));
    let models=std::env::var_os("HINDSIGHT_AI_MODELS").map(PathBuf::from).or_else(|| config["models"].as_str().map(PathBuf::from)).unwrap_or_else(|| root.join("models"));
    if !exe.is_file() { return Err("Set up local AI first.".into()); }
    if exe == root.join("ollama.exe") && !root.join("runtime.ready").is_file() { return Err("Local AI setup was interrupted. Run setup again.".into()); }
    Ok((exe,models))
}
#[tauri::command]
pub fn montage_vision_ready(app:AppHandle)->bool {
    model_paths(&app).is_ok_and(|(_,models)| models.join("manifests/registry.ollama.ai/library/qwen3-vl/4b-instruct").is_file())
}

/// The request wrapper belongs to the safety job before it can launch children.
/// Shown when a game is open; the app offers "Run anyway" on this exact text.
pub const GAME_OPEN: &str = "A game is open. Running the AI now can lower your FPS for a minute or two.";

pub(crate) fn worker(app:&AppHandle, script:&str, config:serde_json::Value, allow_game:bool)->Result<serde_json::Value,String> {
    let st=app.state::<AppState>();
    let (mut child,token)={
        let mut gate=st.ai_gate.lock().unwrap_or_else(|e| e.into_inner());
        if st.engine.is_recording() { return Err("Analysis stopped for recording. Try again after recording finishes.".into()); }
        if !allow_game && crate::games::game_running() { return Err(GAME_OPEN.into()); }
        gate.recording_stopped();
        let mut child=Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-Command",script])
            .env("HINDSIGHT_WORKER_CONFIG",config.to_string()).creation_flags(0x08004000)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e|e.to_string())?;
        let job=AiJob::attach(&mut child)?; gate.install(job)?;
        let token=gate.token();
        if child.stdin.take().ok_or("Could not start analysis")?.write_all(b"start\n").is_err(){let _=gate.finish();let _=child.wait();return Err("Could not start analysis".into());}
        (child,token)
    };
    let _cleanup=WorkerCleanup{app:app.clone(),token};
    let mut result=None;
    let mut error=None;
    if let Some(stdout)=child.stdout.take(){
        for line in BufReader::new(stdout).lines(){
            let Ok(line)=line else {break};
            if line.len()>1_000_000 {error=Some("AI returned too much data.".into());break;}
            if let Ok(event)=serde_json::from_str::<serde_json::Value>(&line){
                #[cfg(debug_assertions)]
                if let Some(path)=std::env::var_os("HINDSIGHT_AI_TEST_LOG") {
                    if let Ok(mut log)=std::fs::OpenOptions::new().create(true).append(true).open(path) { let _=writeln!(log,"{}",line); }
                }
                match event["type"].as_str(){
                    Some("progress")=>{let _=app.emit("montage-ai-progress",&event);},
                    Some("result")=>result=Some(event["data"].clone()),
                    Some("error")=>error=Some(event["message"].as_str().unwrap_or("Analysis failed").chars().take(500).collect::<String>()),
                    _=>{}
                }
            }
        }
    }
    // Close the job even after a malformed response. No model stays warm at idle.
    let exited=child.try_wait().map_err(|e|e.to_string())?;
    st.ai_gate.lock().unwrap_or_else(|e| e.into_inner()).finish_if_current(token)?;
    let status=match exited {Some(status)=>status,None=>child.wait().map_err(|e|e.to_string())?};
    if let Some(error)=error{return Err(error)}
    // A result is emitted only after completion. Cancellation kills the pipe before it.
    if result.is_none(){return Err(if !status.success(){"Analysis stopped or failed. Recording takes priority; retry when idle."}else{"Analysis returned no result."}.into())}
    Ok(result.unwrap())
}

fn validate(pieces:&[InputPiece])->Result<(),String>{
    if pieces.is_empty()||pieces.len()>20{return Err("Choose between 1 and 20 clips to analyze.".into())}
    let mut seconds=0.;
    for p in pieces {
        if !p.start.is_finite()||!p.end.is_finite()||p.start<0.||p.end<=p.start{return Err("Invalid clip range.".into())}
        seconds+=p.end-p.start;
    }
    if seconds>600.{return Err("Analyze up to 10 minutes of selected footage at a time.".into())}
    Ok(())
}
#[tauri::command]
pub async fn montage_highlights(app:AppHandle,pieces:Vec<InputPiece>,allow_game:Option<bool>)->Result<Vec<Highlight>,String>{
    crate::blocking(move||analyze(&app,pieces,allow_game.unwrap_or(false))).await
}
pub(crate) fn analyze(app:&AppHandle,pieces:Vec<InputPiece>,allow_game:bool)->Result<Vec<Highlight>,String>{
    validate(&pieces)?;
    if !montage_vision_ready(app.clone()){return Err("Download the highlight model first.".into())}
    let (exe,models)=model_paths(app)?;
    static SEQUENCE: std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
    let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
    let folder=std::env::temp_dir().join(format!("hindsight-vision-{}-{stamp}-{}",std::process::id(),SEQUENCE.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir(&folder).map_err(|e|e.to_string())?;
    let frames=FramesDir(folder);
    let addr=std::net::TcpListener::bind("127.0.0.1:0").and_then(|s|s.local_addr()).map_err(|e|e.to_string())?;
    let config=serde_json::json!({"exe":exe,"models":models,"host":format!("http://{addr}"),"work":frames.0,"ffmpeg":crate::ffmpeg::exe("ffmpeg"),"ffprobe":crate::ffmpeg::exe("ffprobe"),"pieces":pieces});
    let result=worker(app,&format!("{}\n{}", include_str!("highlight_evidence.ps1"), include_str!("montage_highlights.ps1")),config,allow_game)?;
    let items:Vec<Highlight>=serde_json::from_value(result).map_err(|_|"Invalid highlight suggestions")?;
    if items.len()>160 || items.iter().any(|h|pieces.get(h.index).is_none_or(|p|!h.moment.is_finite()||h.moment<p.start||h.moment>=p.end)||h.evidence.len()>500||!["elimination","ace","win"].contains(&h.kind.as_str())){return Err("Invalid highlight suggestions".into())}
    Ok(items)
}
#[cfg(test)] mod tests{
    use super::*;
    #[test]fn rejects_unsafe_ranges(){for (start,end) in [(f64::NAN,3.),(-1.,3.),(2.,1.),(0.,601.)]{assert!(validate(&[InputPiece{path:"clip".into(),start,end}]).is_err());}assert!(validate(&[]).is_err());}
    #[test]fn accepts_bounded_ranges(){assert!(validate(&[InputPiece{path:"clip".into(),start:10.,end:30.}]).is_ok());}
}
