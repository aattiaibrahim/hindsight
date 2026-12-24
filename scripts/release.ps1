# Builds a signed installer and publishes it as a GitHub release that
# existing installs will auto-update to.
#
#   1. Bump the version in src-tauri/tauri.conf.json (and Cargo.toml / package.json).
#   2. powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Notes "What changed"
#
# With -Test it's a test release: published as a GitHub pre-release (which the
# public update feed, releases/latest, ignores) and put on the test feed, so only
# installs with Settings > Test updates on get it. Once it's been tried, make it
# the public update with scripts\promote.ps1 (no rebuild).
#
# Needs: the private signing key at $env:USERPROFILE\.tauri\rewind-updater.key
# (never commit it; keep a backup, or existing installs can't be updated), and gh logged in.
param(
    [switch]$Test,
    [switch]$Push,
    [string]$Notes = "Bug fixes and improvements.",
    [string]$KeyPath = "$env:USERPROFILE\.tauri\rewind-updater.key"
)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$conf = Get-Content "src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json
$version = $conf.version
$tag = "v$version"
$repo = "aattiaibrahim/hindsight"
if (-not (Test-Path $KeyPath)) { throw "Signing key not found at $KeyPath" }
# Your own Hindsight stays open while it builds. Only for the startup check below is it
# closed (one copy runs at a time); then the test copy closes and yours opens again, on
# the version it had: you update it yourself (Settings > Updates).
$targetDir = Join-Path $root "src-tauri\target"
$installedExe = $null
$uninstall = Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*" -ErrorAction SilentlyContinue |
    Where-Object { $_.DisplayName -eq "Hindsight" } | Select-Object -First 1
if ($uninstall -and $uninstall.DisplayIcon) { $installedExe = $uninstall.DisplayIcon.Trim('"') }
$reopen = $null
. (Join-Path $PSScriptRoot "hindsight-app.ps1")
# Closes it gently, or stops the release: never by force, never while a game is open.
function Close-Hindsight {
    for ($round = 0; $round -lt 3; $round++) {
        Assert-MayClose
        $procs = @(Get-Process -Name Hindsight -ErrorAction SilentlyContinue)
        if (-not $procs.Count) { return }
        foreach ($p in $procs) {
            # Yours (or, from older releases, a test copy left running): reopen the installed one after.
            $exe = if ($p.Path -and -not $p.Path.StartsWith($targetDir, [StringComparison]::OrdinalIgnoreCase)) { $p.Path } else { $installedExe }
            $window = $p.MainWindowHandle -ne 0
            if (-not (Close-Gently $p)) { throw "Hindsight didn't close when asked, so it was left alone. Quit it from its tray icon and run the release again." }
            if (-not $script:reopen -and $exe -and (Test-Path $exe)) { $script:reopen = @{ Exe = $exe; Window = $window } }
        }
        if (-not $installedExe -or -not (Wait-ForUpdate (Split-Path $installedExe))) { return }
    }
    throw "Hindsight keeps opening again. Quit it from its tray icon and run the release again."
}
function Open-Hindsight-Again {
    if (-not $script:reopen) { return }
    Write-Host "Opening your Hindsight again..."
    if ($script:reopen.Window) { Start-Process -FilePath $script:reopen.Exe }
    else { Start-Process -FilePath $script:reopen.Exe -ArgumentList "--minimized" }
}
# A test copy an older release left running locks the file the build replaces.
if (Get-Process -Name Hindsight -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($targetDir, [StringComparison]::OrdinalIgnoreCase) }) {
    Close-Hindsight
}
$ErrorActionPreference = "Continue"
gh release view $tag --repo $repo *> $null
$exists = ($LASTEXITCODE -eq 0)
$ErrorActionPreference = "Stop"
if ($exists) { throw "Release $tag already exists. Bump the version first." }

$testedCommit = $null
if ($Push) {
    $testedCommit = (git rev-parse HEAD).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $testedCommit) { throw "Could not read the commit being built." }
    if (git status --porcelain) { throw "Commit the release changes before building with -Push." }
}

# Known now rather than after the build (which would also slow the game down).
Assert-MayClose

# Never release a laggy app: scrolls and clicks through 3,000 clips in a hidden browser.
Write-Host "Checking for lag..."
pnpm test:lag
if ($LASTEXITCODE -ne 0) { throw "The lag check failed (run: pnpm test:lag). Nothing was built." }

Write-Host "Building Hindsight $version (signed)..."
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content $KeyPath -Raw
# The key has no password. Windows PowerShell can't hold an empty variable
# ($env:X = "" deletes it), so the signer used to stop and ask; with --ci it signs
# with an empty password instead. Set TAURI_SIGNING_PRIVATE_KEY_PASSWORD for a key that has one.
$buildArgs = @("tauri", "build")
if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $buildArgs += "--ci" }
pnpm @buildArgs
if ($LASTEXITCODE -ne 0) { throw "Build failed" }
Remove-Item Env:\TAURI_SIGNING_PRIVATE_KEY, Env:\TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue

# Build success alone does not mean the app starts. Run the actual newly built
# app, wait for its interface to trigger startup work, and fail closed if it
# exits or reports a panic. Then it closes, and your own Hindsight opens again.
Write-Host "Checking the built app starts and stays running (your Hindsight closes for this)..."
$appExe = Join-Path $root "src-tauri\target\release\Hindsight.exe"
$app = $null
try {
Close-Hindsight
$app = Start-Process -FilePath $appExe -WindowStyle Hidden -PassThru
Start-Sleep -Seconds 15
$app.Refresh()
$startupLog = Join-Path $env:APPDATA "com.rewind.app\logs\startup.log"
$lines = @(Get-Content -LiteralPath $startupLog -Tail 120 -ErrorAction SilentlyContinue)
$startLine = -1
for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($lines[$i].Contains("starting Hindsight $version (pid $($app.Id),")) { $startLine = $i }
}
if ($startLine -lt 0) { throw "Startup check failed: the new app did not write its startup entry." }
$sessionLines = $lines[$startLine..($lines.Count - 1)]
if ($app.HasExited -or -not ($sessionLines | Where-Object { $_ -match ' ready$' }) -or
    ($sessionLines | Where-Object { $_ -match 'stopped with an error|couldn.t start:' })) {
    throw "Startup check failed: the newly built app exited or reported a startup error. Release was not published."
}
Write-Host "Startup check passed."
} finally {
    if ($app -and -not (Close-Gently $app 30)) {
        # Only ever the test copy, and only if it's stuck.
        Write-Warning "The test copy didn't close when asked: ending it."
        Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
        $app.WaitForExit(10000) | Out-Null
    }
    Open-Hindsight-Again
}

# The build is "Hindsight_<ver>_x64-setup.exe" (builds before 0.1.32 were
# named "Rewind_…" and are copied to the new name; the signature covers the
# contents, so the name doesn't matter to it).
$exeName = "Hindsight_${version}_x64-setup.exe"
$exe = "src-tauri\target\release\bundle\nsis\$exeName"
$built = $exe
$old = "src-tauri\target\release\bundle\nsis\Rewind_${version}_x64-setup.exe"
if (-not (Test-Path $exe) -and (Test-Path $old)) { $built = $old; Copy-Item $old $exe -Force }
$sig = Get-Content "$built.sig" -Raw
$manifest = [ordered]@{
    version   = $version
    notes     = $Notes
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = [ordered]@{
        "windows-x86_64" = [ordered]@{
            signature = $sig.Trim()
            url       = "https://github.com/$repo/releases/download/$tag/$exeName"
        }
    }
}
$latest = "src-tauri\target\release\bundle\nsis\latest.json"
[IO.File]::WriteAllText((Join-Path $root $latest), ($manifest | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding $false))

$notesFile = New-TemporaryFile
# UTF-8: Set-Content's own encoding broke dashes and dots in the notes.
$body = @"
$Notes

### Install
Download **$exeName** below and run it. Already have Hindsight? It updates itself.
Windows SmartScreen may warn because the app isn't code-signed yet: click **More info $([char]0x2192) Run anyway**.
"@
[IO.File]::WriteAllText($notesFile.FullName, $body, (New-Object Text.UTF8Encoding $false))

& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "package-streamdeck.ps1")
$plugin = "streamdeck\dist\Hindsight.streamDeckPlugin"
if (-not (Test-Path $plugin)) { throw "Stream Deck plugin wasn't built at $plugin" }

$channel = if ($Test) { "--prerelease" } else { "--latest" }
Write-Host "Publishing $tag$(if ($Test) { ' as a test release' })..."
$target = @()
if ($Push) {
    if ((git rev-parse HEAD).Trim() -ne $testedCommit -or (git status --porcelain)) {
        throw "The source changed during the build. Run the release checks again."
    }
    git push origin ($testedCommit + ':refs/heads/main')
    if ($LASTEXITCODE -ne 0) { throw "Push failed; the release was not published." }
    $target = @("--target", $testedCommit)
}
gh release create $tag $exe $latest $plugin --repo $repo --title "Hindsight $version" --notes-file $notesFile $channel @target
$published = $LASTEXITCODE -eq 0
Remove-Item $notesFile
# GitHub sometimes answers 500: don't claim success, and say how to retry without rebuilding.
if (-not $published) {
    throw "Publishing failed (GitHub error). The build is fine; retry with: gh release create $tag $exe $latest $plugin --repo $repo --title `"Hindsight $version`" $channel"
}
if ($Test) {
    # The test feed: one fixed pre-release whose latest.json always points at the
    # newest test build (the app's updater reads it when Test updates is on).
    $ErrorActionPreference = "Continue"
    gh release view test-channel --repo $repo *> $null
    $feedExists = ($LASTEXITCODE -eq 0)
    $ErrorActionPreference = "Stop"
    if (-not $feedExists) {
        gh release create test-channel --repo $repo --prerelease --target main --title "Test channel" --notes "The update feed for installs with Test updates on. Not a version to download: each test build is its own release."
        if ($LASTEXITCODE -ne 0) { throw "Couldn't create the test feed release." }
    }
    gh release upload test-channel $latest --repo $repo --clobber
    if ($LASTEXITCODE -ne 0) { throw "$tag is published, but the test feed couldn't be updated. Retry: gh release upload test-channel $latest --repo $repo --clobber" }
    Write-Host "Done (test): https://github.com/$repo/releases/tag/$tag. Make it public with scripts\promote.ps1 -Version $version"
} else {
    Write-Host "Done: https://github.com/$repo/releases/tag/$tag"
}
