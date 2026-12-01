# Makes a tested test release the public update ("ship it"): the same signed
# build, nothing rebuilt. Installs check releases/latest, which then serves it.
#
#   powershell -ExecutionPolicy Bypass -File scripts\promote.ps1 -Version 0.1.138
#
# Without -Version it promotes the version in src-tauri/tauri.conf.json.
param([string]$Version)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$repo = "aattiaibrahim/hindsight"
if (-not $Version) { $Version = (Get-Content "src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json).version }
$tag = "v$Version"

$info = gh release view $tag --repo $repo --json isPrerelease,assets | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or -not $info) { throw "There's no release $tag to promote." }
if (-not ($info.assets | Where-Object name -eq "latest.json")) { throw "$tag has no latest.json: it can't be an update." }
if (-not $info.isPrerelease) { Write-Host "$tag is already public." }

Write-Host "Making $tag the public update..."
gh release edit $tag --repo $repo --prerelease=false --latest | Out-Null
if ($LASTEXITCODE -ne 0) { throw "GitHub refused to promote $tag. Nothing changed for installs." }

# Check what installs will actually be offered now.
Start-Sleep -Seconds 3
$feed = Invoke-RestMethod "https://github.com/$repo/releases/latest/download/latest.json" -Headers @{ "Cache-Control" = "no-cache" }
if ($feed.version -ne $Version) { throw "Promoted, but the public feed still offers $($feed.version). Check https://github.com/$repo/releases" }
Write-Host "Done: everyone now updates to $Version."
