//! Local montage prompts. The AI server is owned by this request, never shared.
use std::{io::Write, net::{TcpListener, TcpStream}, os::windows::process::CommandExt, path::PathBuf, process::{Command, Stdio}, thread, time::{Duration, Instant}};
use tauri::{AppHandle, Manager};
use crate::{AppState, montage_ai_job::AiJob};

fn paths(app: &AppHandle) -> Result<(PathBuf, PathBuf), String> {
    let root = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("montage-ai");
    let config: serde_json::Value = std::fs::read(root.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let exe = std::env::var_os("HINDSIGHT_AI_RUNTIME").map(PathBuf::from).or_else(|| config.get("runtime").and_then(|x| x.as_str()).map(PathBuf::from)).unwrap_or_else(|| root.join("ollama.exe"));
    let models = std::env::var_os("HINDSIGHT_AI_MODELS").map(PathBuf::from).or_else(|| config.get("models").and_then(|x| x.as_str()).map(PathBuf::from)).unwrap_or_else(|| root.join("models"));
    if !exe.is_file() || !models.join("manifests/registry.ollama.ai/library/qwen3/4b").is_file() {
        return Err("The local montage AI is not set up yet.".into());
    }
    let bundled = root.join("ollama.exe");
    if std::fs::canonicalize(&exe).ok() == std::fs::canonicalize(&bundled).ok() && !root.join("runtime.ready").is_file() {
        return Err("The local montage AI setup was interrupted. Run setup again.".into());
    }
    Ok((exe, models))
}

#[tauri::command]
pub fn montage_ai_ready(app: AppHandle) -> bool { paths(&app).is_ok() }

/// Download the pinned portable runtime and the model only after the user asks.
/// The setup process and all of its children belong to the recording safety job.
#[tauri::command]
pub async fn setup_montage_ai(app: AppHandle) -> Result<(), String> {
    crate::blocking(move || setup(&app)).await
}

pub(crate) fn setup(app: &AppHandle) -> Result<(), String> {
    let root = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("montage-ai");
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let addr = TcpListener::bind("127.0.0.1:0").and_then(|s| s.local_addr()).map_err(|e| e.to_string())?;
    // The initial read prevents the script from starting children before it has joined the job.
    let script = r#"$ErrorActionPreference='Stop'
if ([Console]::ReadLine() -ne 'start') { exit 1 }
$root=$env:HINDSIGHT_AI_SETUP_DIR
$archive=Join-Path $root 'ollama-download.zip'
$exe=Join-Path $root 'ollama.exe'
$marker=Join-Path $root 'runtime.ready'
$env:OLLAMA_MODELS=Join-Path $root 'models'
$env:OLLAMA_HOST=$env:HINDSIGHT_AI_SETUP_HOST
$env:OLLAMA_NO_CLOUD='1'
try {
  if (-not (Test-Path -LiteralPath $exe) -or -not (Test-Path -LiteralPath $marker)) {
    & curl.exe --fail --location --silent --show-error --output $archive 'https://github.com/ollama/ollama/releases/download/v0.40.19/ollama-windows-amd64.zip'
    if ($LASTEXITCODE -ne 0) { throw 'download failed' }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne '0114B9F103D783B96F14390CF7F11D0FA360040B3EE9941F370FDEE503CCA308') { throw 'runtime checksum failed' }
    & tar.exe -xf $archive -C $root
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $exe)) { throw 'unpacking failed' }
    [IO.File]::WriteAllText($marker, 'v0.40.19')
    Remove-Item -LiteralPath $archive -Force
  }
  $server=Start-Process -FilePath $exe -ArgumentList 'serve' -WindowStyle Hidden -PassThru
  try {
    $ready=$false
    for ($i=0; $i -lt 120; $i++) { try { Invoke-WebRequest -UseBasicParsing -Uri $env:OLLAMA_HOST -TimeoutSec 1 | Out-Null; $ready=$true; break } catch { Start-Sleep -Milliseconds 250 } }
    if (-not $ready) { throw 'server did not start' }
    & $exe pull qwen3:4b
    if ($LASTEXITCODE -ne 0) { throw 'model download failed' }
  } finally { if ($server -and -not $server.HasExited) { Stop-Process -Id $server.Id -ErrorAction SilentlyContinue } }
  exit 0
} catch { exit 1 }
"#;
    let st = app.state::<AppState>();
    let (mut child, token) = {
        let mut gate = st.ai_gate.lock().map_err(|_| "AI safety lock failed".to_string())?;
        if st.engine.is_recording() { return Err("AI setup is unavailable while recording.".into()); }
        if crate::games::game_running() { return Err("AI setup is unavailable while a game is detected.".into()); }
        gate.recording_stopped();
        let mut child = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("HINDSIGHT_AI_SETUP_DIR", &root).env("HINDSIGHT_AI_SETUP_HOST", format!("http://{addr}"))
            .creation_flags(0x08000000).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        let job = AiJob::attach(&mut child)?;
        gate.install(job)?;
        let token = gate.token();
        let write = child.stdin.take().ok_or("Could not start AI setup.").and_then(|mut stdin| stdin.write_all(b"start\n").map_err(|_| "Could not start AI setup."));
        if let Err(e) = write { let _ = gate.finish(); let _ = child.wait(); return Err(e.into()); }
        (child, token)
    };
    let status = child.wait().map_err(|e| e.to_string());
    let cleanup = st.ai_gate.lock().map_err(|_| "AI safety lock failed".to_string())?.finish_if_current(token);
    cleanup?;
    if !status?.success() { return Err("AI setup was interrupted or failed. Check your connection and available disk space, then try again.".into()); }
    configure_montage_ai(app.clone(), root.join("ollama.exe").to_string_lossy().into_owned(), root.join("models").to_string_lossy().into_owned())
}

#[tauri::command]
pub fn configure_montage_ai(app: AppHandle, runtime: String, models: String) -> Result<(), String> {
    let exe = std::fs::canonicalize(&runtime).map_err(|_| "Could not find the selected Ollama executable.")?;
    let model_dir = std::fs::canonicalize(&models).map_err(|_| "Could not find the selected model folder.")?;
    if !exe.is_file() || !exe.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("ollama.exe")) { return Err("Choose the Ollama executable named ollama.exe.".into()); }
    if !model_dir.join("manifests/registry.ollama.ai/library/qwen3/4b").is_file() { return Err("That folder does not contain the downloaded Qwen3 4B model.".into()); }
    let root = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("montage-ai");
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let config = serde_json::json!({"runtime":exe.to_string_lossy(), "models":model_dir.to_string_lossy()});
    std::fs::write(root.join("settings.json"), serde_json::to_vec(&config).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn montage_prompt(app: AppHandle, prompt: String, has_song: bool, song_db: f64, clip_db: f64) -> Result<String, String> {
    crate::blocking(move || run(&app, prompt, has_song, song_db, clip_db)).await
}

#[tauri::command]
pub fn cancel_montage_prompt(app: AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut gate = st.ai_gate.lock().map_err(|_| "AI safety lock failed".to_string())?;
    gate.finish()?;
    gate.token();
    Ok(())
}

pub(crate) fn run(app: &AppHandle, prompt: String, has_song: bool, song_db: f64, clip_db: f64) -> Result<String, String> {
    if prompt.trim().is_empty() || prompt.len() > 1000 { return Err("Enter a request of up to 1,000 characters.".into()); }
    if !song_db.is_finite() || !clip_db.is_finite() || !(-40.0..=10.0).contains(&song_db) || !(-60.0..=10.0).contains(&clip_db) { return Err("Invalid current sound settings.".into()); }
    let (exe, models) = paths(app)?;
    let addr = TcpListener::bind("127.0.0.1:0").and_then(|s| s.local_addr()).map_err(|e| e.to_string())?;
    let host = format!("http://{addr}");
    let st = app.state::<AppState>();
    let (mut server, token) = {
        let mut gate = st.ai_gate.lock().map_err(|_| "AI safety lock failed".to_string())?;
        if st.engine.is_recording() { return Err("Montage AI is unavailable while recording.".into()); }
        if crate::games::game_running() { return Err("Montage AI is unavailable while a game is detected.".into()); }
        gate.recording_stopped();
        // The wrapper waits for our signal before launching Ollama. This ensures
        // its server and worker processes are born inside the safety job.
        let wrapper = "if ([Console]::ReadLine() -ne 'start') { exit 1 }; & $env:HINDSIGHT_AI_EXECUTABLE serve; exit $LASTEXITCODE";
        let mut server = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", wrapper]).env("HINDSIGHT_AI_EXECUTABLE", exe).env("OLLAMA_HOST", &host).env("OLLAMA_MODELS", models).env("OLLAMA_NO_CLOUD", "1")
            .creation_flags(0x08000000).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("Could not start local AI: {e}"))?;
        let job = AiJob::attach(&mut server)?;
        gate.install(job)?;
        let token = gate.token();
        let write = server.stdin.take().ok_or("Could not start local AI.").and_then(|mut stdin| stdin.write_all(b"start\n").map_err(|_| "Could not start local AI."));
        if let Err(e) = write { let _ = gate.finish(); let _ = server.wait(); return Err(e.into()); }
        (server, token)
    };
    let result = (|| -> Result<String, String> {
        let deadline = Instant::now() + Duration::from_secs(30);
        while TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_err() {
            if server.try_wait().map_err(|e| e.to_string())?.is_some() { return Err("The AI stopped before it was ready.".into()); }
            if Instant::now() >= deadline { return Err("The local AI took too long to start.".into()); }
            thread::sleep(Duration::from_millis(100));
        }
        let client = reqwest::blocking::Client::builder().timeout(Duration::from_secs(180)).build().map_err(|e| e.to_string())?;
        let system = "Return one JSON object only. Supported optional fields: transition (cut, fade, crossfade, ramp), songVolumeDb (-40 to 10), clipVolumeDb (-60 to 10). Include only settings the user requests. Music/song volume uses songVolumeDb; gameplay/clip volume uses clipVolumeDb. For quieter subtract 6 dB from the current relevant volume, clamped to the allowed range. For louder add 6 dB. Example: if song is -6 and user requests 'fade and quieter music', output {\"transition\":\"fade\",\"songVolumeDb\":-12,\"explanation\":\"Fade between clips and lower the music.\"}; omit clipVolumeDb. Required explanation: maximum 180 characters; mention unsupported requests. Do not claim to detect kills.";
        let schema = serde_json::json!({"type":"object", "additionalProperties":false, "properties": {"explanation":{"type":"string", "maxLength":180}, "transition":{"type":"string", "enum":["cut","fade","crossfade","ramp"]}, "songVolumeDb":{"type":"number", "minimum":-40, "maximum":10}, "clipVolumeDb":{"type":"number", "minimum":-60, "maximum":10}}, "required":["explanation"]});
        let payload = serde_json::json!({"model":"qwen3:4b", "stream":false, "think":false, "keep_alive":0, "format":schema, "options":{"num_predict":350, "temperature":0}, "messages":[{"role":"system","content":system},{"role":"user","content":format!("Song present: {has_song}. Current song volume: {song_db} dB. Current clip volume: {clip_db} dB. Request: {prompt}")}]});
        let response = client.post(format!("{host}/api/chat")).json(&payload).send().map_err(|_| "AI request stopped or failed.".to_string())?;
        if !response.status().is_success() { return Err("The local AI could not complete this request. Try again after closing other demanding apps.".into()); }
        let response: serde_json::Value = response.json().map_err(|_| "The local AI returned an unreadable response.".to_string())?;
        response.pointer("/message/content").and_then(|v| v.as_str()).filter(|s| s.len() <= 5000).map(str::to_string).ok_or_else(|| "The AI returned an invalid response.".into())
    })();
    let cleanup = st.ai_gate.lock().map_err(|_| "AI safety lock failed".to_string())?.finish_if_current(token);
    let _ = server.wait();
    cleanup?;
    result
}
