//! Windows' Controlled folder access ("ransomware protection"). With it on, programs
//! that aren't on its allowed list can't save in Videos, Documents, Desktop… (a
//! friend's clips failed with "The system cannot find the file specified"). Instead of
//! sending people to Windows Security, Hindsight asks Windows' OK once (the admin
//! prompt) and adds itself and ffmpeg to that list.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// A save or edit was blocked since Hindsight started (or since the last allow).
static BLOCKED: AtomicBool = AtomicBool::new(false);

pub fn note_blocked() {
    BLOCKED.store(true, Ordering::Relaxed);
}

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Controlled folder access is on (blocking, not audit only).
    pub on: bool,
    /// The clips folder is in one Windows protects (Videos, Documents, Desktop…).
    pub protected_folder: bool,
    /// Hindsight and ffmpeg were allowed from here (Windows doesn't let an ordinary
    /// program read its allowed list, so Hindsight remembers).
    pub allowed: bool,
    /// A save or edit was blocked since then.
    pub blocked: bool,
    /// Set by an administrator's policy: allowing here may not stick.
    pub managed: bool,
    /// Show "Allow Hindsight".
    pub needs_allow: bool,
}

/// What has to be on the allowed list: Hindsight itself and the ffmpeg it runs.
pub fn programs() -> Vec<PathBuf> {
    let me = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("Hindsight.exe"));
    vec![me, crate::ffmpeg::exe("ffmpeg")]
}

pub fn status(clips_dir: &str, allowed: &[String]) -> Status {
    let on = crate::ffmpeg::controlled_folder_access();
    let protected_folder = on && in_any(Path::new(clips_dir), &protected_folders());
    let allowed = covers(allowed, &programs());
    let blocked = BLOCKED.load(Ordering::Relaxed);
    Status { on, protected_folder, allowed, blocked, managed: on && managed(), needs_allow: needs_allow(on, protected_folder, allowed, blocked) }
}

fn needs_allow(on: bool, protected_folder: bool, allowed: bool, blocked: bool) -> bool {
    // Blocked after allowing (a policy put it back): ask again.
    on && (blocked || (protected_folder && !allowed))
}

/// Every program was allowed (paths, any case).
fn covers(allowed: &[String], programs: &[PathBuf]) -> bool {
    programs.iter().all(|p| allowed.iter().any(|a| a.eq_ignore_ascii_case(&p.to_string_lossy())))
}

/// `dir` is `root` or inside it (not just a name that starts the same: "Videos2").
fn in_any(dir: &Path, roots: &[PathBuf]) -> bool {
    let d = dir.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    roots.iter().any(|r| {
        let r = r.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
        !r.is_empty() && (d == r || d.starts_with(&format!("{r}\\")) || d.starts_with(&format!("{r}/")))
    })
}

/// The folders Controlled folder access always protects, wherever they really are
/// (moved to OneDrive or another drive).
#[cfg(windows)]
fn protected_folders() -> Vec<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Favorites, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_PublicDesktop, FOLDERID_PublicDocuments, FOLDERID_PublicMusic,
        FOLDERID_PublicPictures, FOLDERID_PublicVideos, FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    };
    let ids = [
        FOLDERID_Documents,
        FOLDERID_Pictures,
        FOLDERID_Videos,
        FOLDERID_Music,
        FOLDERID_Desktop,
        FOLDERID_Favorites,
        FOLDERID_PublicDocuments,
        FOLDERID_PublicPictures,
        FOLDERID_PublicVideos,
        FOLDERID_PublicMusic,
        FOLDERID_PublicDesktop,
    ];
    ids.iter()
        .filter_map(|id| unsafe {
            let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as _));
            s.map(PathBuf::from)
        })
        .collect()
}
#[cfg(not(windows))]
fn protected_folders() -> Vec<PathBuf> {
    Vec::new()
}

/// Turned on by Group Policy (a work or school PC).
#[cfg(windows)]
fn managed() -> bool {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::HSTRING;
    let (mut v, mut len) = (0u32, 4u32);
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(r"SOFTWARE\Policies\Microsoft\Windows Defender\Windows Defender Exploit Guard\Controlled Folder Access"),
            &HSTRING::from("EnableControlledFolderAccess"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut v as *mut u32).cast()),
            Some(&mut len),
        )
        .is_ok()
    }
}
#[cfg(not(windows))]
fn managed() -> bool {
    false
}

/// The PowerShell that adds the programs and checks they're on the list (exit 3 if not).
fn allow_script(programs: &[PathBuf]) -> String {
    let list = programs.iter().map(|p| format!("'{}'", p.to_string_lossy().replace('\'', "''"))).collect::<Vec<_>>().join(",");
    format!(
        "$ErrorActionPreference='Stop'; $want=@({list}); Add-MpPreference -ControlledFolderAccessAllowedApplications $want; \
         $now=@((Get-MpPreference).ControlledFolderAccessAllowedApplications); foreach($p in $want){{ if($now -notcontains $p){{ exit 3 }} }}; exit 0"
    )
}

/// PowerShell's -EncodedCommand: the script as UTF-16LE in base64 (no quoting to get wrong).
fn encode_command(script: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Run a PowerShell script as administrator, hidden: Windows asks first. The process, to
/// wait on and close, or ERROR_CANCELLED when they chose No.
#[cfg(windows)]
pub(crate) fn run_as_admin(script: &str) -> windows::core::Result<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::{HSTRING, PCWSTR};
    let params = HSTRING::from(format!("-NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand {}", encode_command(script)));
    let (verb, file) = (HSTRING::from("runas"), HSTRING::from("powershell.exe"));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }?;
    Ok(info.hProcess)
}

/// Ask Windows (the admin prompt) to allow Hindsight and ffmpeg. Returns the paths
/// allowed, for the settings to remember.
#[cfg(windows)]
pub fn allow() -> Result<Vec<String>, String> {
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    let programs = programs();
    let process = run_as_admin(&allow_script(&programs)).map_err(|e| {
        if e.code() == ERROR_CANCELLED.to_hresult() {
            "You chose No, so Windows still blocks Hindsight from saving in this folder.".to_string()
        } else {
            format!("Windows didn't let Hindsight ask: {}", e.message())
        }
    })?;
    if process.is_invalid() {
        return Err("Windows didn't start the change.".into());
    }
    let code = unsafe {
        let waited = WaitForSingleObject(process, 120_000);
        let mut code = 1u32;
        let got = GetExitCodeProcess(process, &mut code).is_ok();
        let _ = CloseHandle(process);
        if waited != WAIT_OBJECT_0 || !got { u32::MAX } else { code }
    };
    match code {
        0 => {
            BLOCKED.store(false, Ordering::Relaxed);
            crate::log!("[rewind] Controlled folder access: allowed {}", programs.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", "));
            Ok(programs.iter().map(|p| p.to_string_lossy().into_owned()).collect())
        }
        3 => Err("Windows didn't keep the change. Your PC's administrator may manage this setting: choose a clips folder outside Videos, Documents and Desktop in Settings instead.".into()),
        u32::MAX => Err("Windows took too long to make the change. Try again.".into()),
        c => Err(format!("Windows couldn't make the change (code {c}). Try again, or allow Hindsight in Windows Security.")),
    }
}
#[cfg(not(windows))]
pub fn allow() -> Result<Vec<String>, String> {
    Err("Only on Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_inside_videos_is_protected_but_a_lookalike_is_not() {
        let roots = [PathBuf::from(r"C:\Users\x\Videos"), PathBuf::from(r"D:\OneDrive\Documents\")];
        assert!(in_any(Path::new(r"C:\Users\x\Videos"), &roots));
        assert!(in_any(Path::new(r"c:\users\x\videos\Hindsight\Desktop"), &roots));
        assert!(in_any(Path::new(r"D:\OneDrive\Documents\Clips"), &roots));
        assert!(!in_any(Path::new(r"C:\Users\x\Videos2\Hindsight"), &roots));
        assert!(!in_any(Path::new(r"C:\Users\x\Hindsight Clips"), &roots));
        assert!(!in_any(Path::new(r"E:\Clips"), &roots));
    }

    #[test]
    fn asks_only_when_it_would_help() {
        assert!(!needs_allow(false, true, false, true)); // protection off: never
        assert!(needs_allow(true, true, false, false)); // Videos, not allowed yet
        assert!(!needs_allow(true, true, true, false)); // allowed
        assert!(!needs_allow(true, false, false, false)); // clips on D:\Clips
        assert!(needs_allow(true, true, true, true)); // allowed, but blocked anyway
    }

    #[test]
    fn remembers_both_programs() {
        let progs = [PathBuf::from(r"C:\App\Hindsight.exe"), PathBuf::from(r"C:\App\ffmpeg.exe")];
        assert!(covers(&[r"c:\app\hindsight.exe".into(), r"C:\App\ffmpeg.exe".into()], &progs));
        assert!(!covers(&[r"C:\App\ffmpeg.exe".into()], &progs));
        assert!(!covers(&[], &progs));
    }

    #[test]
    fn the_script_survives_quotes_and_encodes_like_powershell() {
        let s = allow_script(&[PathBuf::from(r"C:\Users\o'neil\Hindsight.exe")]);
        assert!(s.contains(r"'C:\Users\o''neil\Hindsight.exe'"), "{s}");
        // PowerShell's own encoding of "exit 0".
        assert_eq!(encode_command("exit 0"), "ZQB4AGkAdAAgADAA");
    }

    #[cfg(windows)]
    #[test]
    fn finds_the_real_protected_folders() {
        let f = protected_folders();
        assert!(f.len() >= 8, "{f:?}");
        let videos = f.iter().find(|p| p.to_string_lossy().to_lowercase().ends_with("videos")).expect("Videos");
        assert!(in_any(&videos.join("Hindsight"), &f));
    }

    /// The script really runs in PowerShell (without the admin part: Add-MpPreference
    /// fails without admin, which is the error path).
    #[cfg(windows)]
    #[test]
    fn the_encoded_script_runs() {
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encode_command("Write-Output ('o''k' + [int][char]0x00e9)")])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "o'k233");
    }
}
