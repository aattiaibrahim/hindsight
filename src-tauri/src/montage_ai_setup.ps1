$ErrorActionPreference='Stop'
if ([Console]::ReadLine() -ne 'start') { exit 1 }
$cfg=$env:HINDSIGHT_WORKER_CONFIG | ConvertFrom-Json
$root=$cfg.root
$exe=$cfg.exe
$env:OLLAMA_MODELS=$cfg.models
$env:OLLAMA_HOST=$cfg.host
$env:OLLAMA_NO_CLOUD='1'
function Emit($value){[Console]::WriteLine(($value | ConvertTo-Json -Depth 8 -Compress))}
function Progress($stage,$completed,$total){Emit @{type='progress';stage=$stage;completed=$completed;total=$total;unit='bytes'}}
try{
 Add-Type -AssemblyName System.Net.Http
 if(-not (Test-Path -LiteralPath $exe) -or ($exe -eq (Join-Path $root 'ollama.exe') -and -not (Test-Path -LiteralPath (Join-Path $root 'runtime.ready')))){
  New-Item -ItemType Directory -Path $root -Force | Out-Null
  $archive=Join-Path $root 'ollama-download.zip'
  Progress 'Downloading AI runtime' 0 0
  $http=[Net.Http.HttpClient]::new();$http.Timeout=[TimeSpan]::FromHours(2)
  $response=$http.GetAsync('https://github.com/ollama/ollama/releases/download/v0.40.19/ollama-windows-amd64.zip',[Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
  $response.EnsureSuccessStatusCode() | Out-Null
  $total=[long]$response.Content.Headers.ContentLength
  $stream=$response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
  $file=[IO.File]::Create($archive);$buffer=New-Object byte[] 262144;$completed=0L;$clock=[Diagnostics.Stopwatch]::StartNew();$last=0L
  try{while(($n=$stream.Read($buffer,0,$buffer.Length)) -gt 0){$file.Write($buffer,0,$n);$completed+=$n;if($clock.ElapsedMilliseconds-$last -gt 300){Progress 'Downloading AI runtime' $completed $total;$last=$clock.ElapsedMilliseconds}}}finally{$file.Dispose();$stream.Dispose();$response.Dispose();$http.Dispose()}
  Progress 'Verifying runtime' $completed $total
  if((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne '0114B9F103D783B96F14390CF7F11D0FA360040B3EE9941F370FDEE503CCA308'){throw 'Runtime checksum failed. Please retry setup.'}
  Progress 'Unpacking runtime' 0 0
  & tar.exe -xf $archive -C $root
  if($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $exe)){throw 'Could not unpack the AI runtime.'}
  [IO.File]::WriteAllText((Join-Path $root 'runtime.ready'),'v0.40.19')
  Remove-Item -LiteralPath $archive -Force
 }
 $server=Start-Process -FilePath $exe -ArgumentList 'serve' -WindowStyle Hidden -PassThru
 $ready=$false
 for($i=0;$i -lt 120;$i++){try{Invoke-RestMethod -Uri ($cfg.host+'/api/version') -TimeoutSec 1 | Out-Null;$ready=$true;break}catch{Start-Sleep -Milliseconds 250}}
 if(-not $ready){throw 'Local AI server did not start.'}
 Progress 'Downloading model' 0 0
 $modelParts=$cfg.model.Split(':');$expected=0L
 # The manifest supplies the full model size, including the vision projector.
 try{$manifest=Invoke-RestMethod -Uri ('https://registry.ollama.ai/v2/library/'+$modelParts[0]+'/manifests/'+$modelParts[1]) -TimeoutSec 20;$expected=[long](($manifest.layers | Measure-Object -Property size -Sum).Sum)}catch{$expected=0L}
 # A dropped connection tries again: Ollama keeps what it already downloaded and carries on from there.
 $success=$false
 for($attempt=1;$attempt -le 4 -and -not $success;$attempt++){
 try{
 $http=[Net.Http.HttpClient]::new();$http.Timeout=[TimeSpan]::FromHours(2)
 $request=[Net.Http.HttpRequestMessage]::new([Net.Http.HttpMethod]::Post,($cfg.host+'/api/pull'))
 $request.Content=[Net.Http.StringContent]::new((@{model=$cfg.model;stream=$true}|ConvertTo-Json),[Text.Encoding]::UTF8,'application/json')
 $response=$http.SendAsync($request,[Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult();$response.EnsureSuccessStatusCode()|Out-Null
 $reader=[IO.StreamReader]::new($response.Content.ReadAsStreamAsync().GetAwaiter().GetResult())
 $sizes=@{};$done=@{};$clock=[Diagnostics.Stopwatch]::StartNew();$last=0L
 try{while(-not $reader.EndOfStream){
  $line=$reader.ReadLine();if(-not $line){continue};$item=$line|ConvertFrom-Json
  if($item.error){throw [string]$item.error}
  if($item.digest -and $item.total){$sizes[$item.digest]=[long]$item.total;$done[$item.digest]=[long]$item.completed}
  if($clock.ElapsedMilliseconds-$last -gt 300 -or $item.status -eq 'success'){
   $downloaded=[long](($done.Values | Measure-Object -Sum).Sum)
   $known=[long](($sizes.Values | Measure-Object -Sum).Sum)
   $total=if($expected -gt 0){[Math]::Max($expected,$known)}else{0}
   Progress 'Downloading model' $downloaded $total;$last=$clock.ElapsedMilliseconds
  }
  if($item.status -eq 'success'){$success=$true}
 }}finally{$reader.Dispose();$response.Dispose();$request.Dispose();$http.Dispose()}
 }catch{if($attempt -ge 4){throw}}
 if(-not $success -and $attempt -lt 4){Progress 'Connection dropped, trying again' 0 0;Start-Sleep -Seconds (5*$attempt)}
 }
 if(-not $success){throw 'Model download was interrupted. Run setup again to carry on from where it stopped.'}
 Progress 'Setup complete' 1 1
 Emit @{type='result';data=@{ready=$true}}
}catch{Emit @{type='error';message=$_.Exception.Message};exit 1}
finally{if($server -and -not $server.HasExited){Stop-Process -Id $server.Id -ErrorAction SilentlyContinue}}
