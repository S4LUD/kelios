# Explicit developer asset generation, never invoked by the installed app.
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) {throw 'Generate voice samples on Windows with the verified voice pack.'}
$previewRepo = Split-Path $PSScriptRoot -Parent
$previewRoot = Join-Path $previewRepo 'src-tauri/resources/voice'
$previewOutput = Join-Path $previewRepo 'assets/voice-previews'
$previewBundle = Get-Content -LiteralPath (Join-Path $previewRoot 'bundle.json') -Raw | ConvertFrom-Json
if ($previewBundle.model -ne 'kokoro-en-v0_19' -or $previewBundle.engine -ne 'sherpa-onnx-1.13.8') {throw 'Prepare the pinned Kokoro English voice pack first.'}
foreach ($required in @('runtime/sherpa-onnx-offline-tts.exe','model/model.onnx','model/voices.bin','model/tokens.txt','model/espeak-ng-data/phontab','model/espeak-ng-data/phondata','model/espeak-ng-data/phonindex','model/espeak-ng-data/en_dict')) {
    $entry = $previewBundle.files | Where-Object path -eq $required
    if (-not $entry -or (Get-FileHash -LiteralPath (Join-Path $previewRoot $required)).Hash.ToLowerInvariant() -ne $entry.sha256) {throw "Voice sample input failed verification: $required"}
}
$previewVoices = @('af','af_bella','af_nicole','af_sarah','af_sky','am_adam','am_michael','bf_emma','bf_isabella','bm_george','bm_lewis')
$previewText = "Hello! I'm your narrator. This is how your voiceover will sound."
New-Item -ItemType Directory -Path $previewOutput -Force | Out-Null
$previewManifest = @{version=1;model=$previewBundle.model;engine=$previewBundle.engine;speed_percent=100;text=$previewText;files=@()}
for ($speaker = 0; $speaker -lt $previewVoices.Count; $speaker++) {
    $id = $previewVoices[$speaker]
    $file = Join-Path $previewOutput "$id.wav"
    $startInfo = [Diagnostics.ProcessStartInfo]::new()
    $startInfo.FileName = Join-Path $previewRoot 'runtime/sherpa-onnx-offline-tts.exe'
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $true
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
    foreach ($argument in @("--kokoro-model=$previewRoot/model/model.onnx","--kokoro-tokens=$previewRoot/model/tokens.txt","--kokoro-voices=$previewRoot/model/voices.bin","--kokoro-data-dir=$previewRoot/model/espeak-ng-data","--sid=$speaker",'--speed=1','--provider=cpu','--num-threads=2','--debug=false',"--output-filename=$file",$previewText)) {$startInfo.ArgumentList.Add($argument)}
    $process = [Diagnostics.Process]::Start($startInfo)
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    $process.WaitForExit()
    if ($process.ExitCode -ne 0) {throw "Voice preview generation failed for $id : $($stderr.Result)"}
    $process.Dispose()
    $previewManifest.files += @{voice_id=$id;speaker=$speaker;file="$id.wav";bytes=(Get-Item -LiteralPath $file).Length;sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()}
    Write-Output "Prepared normal-speed preview: $id"
}
$previewManifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $previewOutput 'manifest.json') -Encoding utf8
Write-Output 'Voice previews prepared. Review and commit the WAVs and manifest together; do not regenerate them at app startup.'
