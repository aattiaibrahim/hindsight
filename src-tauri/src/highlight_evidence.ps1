# Model event labels are untrusted. Only explicit evidence can nominate a moment.
function Get-HighlightEvidence([string]$evidence) {
 if(-not [string]::IsNullOrWhiteSpace($evidence) -and $evidence.Length -le 300){
  foreach($clause in ($evidence -split '[.;,]')){
   if($clause -match '(?i)\b(no|not|none|absent|uncertain|unreadable|unclear|without)\b'){continue}
   $kind='none'
   if($clause -match '(?i)\bACE\b' -and $clause -match '(?i)\bbanner\b'){$kind='ace'}
   elseif($clause -match '(?i)\b(VICTORY|ROUND WON|CHAMPION)\b' -and $clause -match '(?i)\b(banner|text)\b'){$kind='win'}
   elseif($clause -match '(?i)\b(ELIMINATED|KNOCKED DOWN)\b'){$kind='elimination'}
   elseif($clause -match '(?i)\bcent(er|re)\b' -and $clause -match '(?i)\b(skull|kill)\b' -and $clause -match '(?i)\b(medal|badge|indicator|confirmation|icon|emblem)\b'){$kind='elimination'}
   if($kind -ne 'none'){return @{kind=$kind;evidence=$clause.Trim()}}
  }
 }
 return @{kind='none';evidence=''}
}
function Get-HighlightKind([string]$evidence){return (Get-HighlightEvidence $evidence).kind}
