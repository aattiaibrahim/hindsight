# Closing Hindsight for a release the way Windows does (release.ps1 uses these).
#
# Ending the process cuts it off while it's recording on the graphics card. Asked to
# close instead, it stops capture and the encoder first (src-tauri/src/session_end.rs).
# Your own Hindsight is never ended by force, and never closed while a game is open.

if (-not ("HindsightWindows" -as [type])) {
    Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class HindsightWindows {
    delegate bool Each(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each d, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", SetLastError = true)] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    // Asks this process' quit window to close (1: and don't install a waiting update).
    public static bool AskToClose(int pid) {
        bool asked = false;
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p != (uint)pid) return true;
            var s = new StringBuilder(64); GetClassName(h, s, 64);
            if (s.ToString() == "HindsightSessionEnd") asked |= PostMessage(h, 0x0010, (IntPtr)1, IntPtr.Zero);
            return true;
        }, IntPtr.Zero);
        return asked;
    }
}
'@
}

# The game that's open, or $null. Also one you've tabbed out of: Hindsight's "game" is
# only the one in front, and versions before 0.1.225 don't report the others.
function Get-OpenGame($status) {
    if ($status.game) { return [string]$status.game }
    if ($status.gameRunning) { return "a game in the background" }
    $steam = (Get-ItemProperty "HKCU:\Software\Valve\Steam" -ErrorAction SilentlyContinue).RunningAppID
    # 431960: Wallpaper Engine, always running
    if ($steam -and $steam -ne 431960) { return "a Steam game" }
    $p = Get-Process -ErrorAction SilentlyContinue | Where-Object {
        $_.Name -in "VALORANT-Win64-Shipping", "League of Legends" -or
        ($_.Path -match '\\steamapps\\common\\' -and $_.Path -notmatch '\\common\\(wallpaper_engine|Steamworks Shared|SteamVR)\\')
    } | Select-Object -First 1
    if ($p) { return $p.Name }
    return $null
}

# Throws unless Hindsight may be closed now.
function Assert-MayClose {
    if (-not (Get-Process -Name Hindsight -ErrorAction SilentlyContinue)) {
        $game = Get-OpenGame $null
        if ($game) { throw "A game is open ($game). Run the release once it's closed." }
        return
    }
    $json = & curl.exe --silent --max-time 4 -H 'X-Rewind: 1' http://127.0.0.1:52371/status
    if ($LASTEXITCODE -ne 0 -or -not $json) { throw "Hindsight is open but doesn't say whether it's recording, so it wasn't closed. Quit it from its tray icon and run the release again." }
    $status = $json | ConvertFrom-Json
    if ($status.recording) { throw "Hindsight is recording. Run the release once it's stopped." }
    if ($status.importing) { throw "Hindsight is importing clips from Medal. Run the release once it's finished." }
    $game = Get-OpenGame $status
    if ($game) { throw "A game is open ($game). Run the release once it's closed." }
}

# Ask it to close and wait until it has. True once it's gone. It may be finishing a clip.
function Close-Gently($process, [int]$Seconds = 100) {
    if ($process.HasExited) { return $true }
    if (-not [HindsightWindows]::AskToClose($process.Id)) { return $process.HasExited }
    return $process.WaitForExit($Seconds * 1000)
}

# The installer of an update that was waiting (versions before 0.1.225 install it when
# they close): let it finish. True if there was one.
function Wait-ForUpdate([string]$folder) {
    $updates = Join-Path $folder "updates"
    $find = { Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($updates, [StringComparison]::OrdinalIgnoreCase) } }
    $seen = $false
    for ($i = 0; $i -lt 180; $i++) {
        if (& $find) { $seen = $true } elseif ($seen -or $i -ge 3) { break }
        Start-Sleep -Seconds 1
    }
    if ($seen) { Start-Sleep -Seconds 5 } # it opens Hindsight again
    return $seen
}
