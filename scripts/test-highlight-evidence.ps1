$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '..\src-tauri\src\highlight_evidence.ps1')
$cases=@(
 @('Enemy Shield Broken - Wraith','none'),
 @('Broadcast: Me spotted multiple ENEMIES','none'),
 @('Me - kill feed; center skull medal; 100 health','elimination'),
 @('Center skull medal visible, indicating local player kill. No kill feed entries.','elimination'),
 @('ELIMINATED opponent','elimination'),
 @('KNOCKED DOWN opponent','elimination'),
 @('ACE banner visible, no elimination text, no skull medal','ace'),
 @('No ACE banner is visible','none'),
 @('ACE banner is not visible','none'),
 @('VICTORY text in center','win'),
 @('Player named ace_0_hz spotted enemy','none'),
 @('SIGNATURE ABILITY CHARGED','none'),
 @('No kill confirmation text, skull, or kill feed entry visible. No elimination event.','none')
)
foreach($case in $cases){$actual=Get-HighlightKind $case[0];if($actual -ne $case[1]){throw "Evidence rule failed: $($case[0]): expected $($case[1]), got $actual"}}
Write-Output "$($cases.Count) highlight evidence checks passed."
