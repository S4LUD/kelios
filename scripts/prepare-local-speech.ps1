param([string]$Destination = '')
$ErrorActionPreference = 'Stop'
if (-not [Environment]::Is64BitProcess -or -not $IsWindows) { throw 'The pinned speech bundle requires Windows x64.' }
$speechRepo = Split-Path $PSScriptRoot -Parent
if (-not $Destination) { $Destination = Join-Path $speechRepo 'src-tauri/resources/speech' }
$Destination = [IO.Path]::GetFullPath($Destination)
$speechLock = Get-Content (Join-Path $PSScriptRoot 'local-speech.lock.json') -Raw | ConvertFrom-Json
$speechStage = Join-Path ([IO.Path]::GetTempPath()) ('kelios-speech-' + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $speechStage | Out-Null
function Get-VerifiedSpeechFile($url, $hash, $path) {
    if ($bundle -and $path.StartsWith($bundle, [StringComparison]::OrdinalIgnoreCase)) {
        $cached = Join-Path $Destination $path.Substring($bundle.Length + 1)
        if ((Test-Path -LiteralPath $cached -PathType Leaf) -and
            (Get-FileHash -LiteralPath $cached -Algorithm SHA256).Hash.ToLowerInvariant() -eq $hash) {
            Copy-Item -LiteralPath $cached -Destination $path
            return
        }
    }
    Invoke-WebRequest -Uri $url -OutFile $path
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $hash) { throw "Speech asset checksum mismatch: $url" }
}
try {
    $archive = Join-Path $speechStage 'runtime.tar.bz2'
    Get-VerifiedSpeechFile $speechLock.runtime.url $speechLock.runtime.sha256 $archive
    & tar -xf $archive -C $speechStage
    if ($LASTEXITCODE -ne 0) { throw 'Speech runtime extraction failed.' }
    $runtime = Join-Path $speechStage $speechLock.runtime.directory
    $bundle = Join-Path $speechStage 'bundle'
    New-Item -ItemType Directory -Path "$bundle/runtime", "$bundle/model", "$bundle/licenses" | Out-Null
    Copy-Item -LiteralPath "$runtime/bin/sherpa-onnx-offline.exe" -Destination "$bundle/runtime/"
    Copy-Item -LiteralPath "$runtime/bin/sherpa-onnx-vad.exe" -Destination "$bundle/runtime/"
    Get-ChildItem -LiteralPath "$runtime/lib" -Filter '*.dll' | Copy-Item -Destination "$bundle/runtime/"
    foreach ($file in $speechLock.model.files) {
        $modelDestination = Join-Path "$bundle/model" $file.name
        New-Item -ItemType Directory -Path (Split-Path $modelDestination -Parent) -Force | Out-Null
        Get-VerifiedSpeechFile ($speechLock.model.base_url + '/' + $file.name) $file.sha256 $modelDestination
    }
    Get-VerifiedSpeechFile $speechLock.vad.url $speechLock.vad.sha256 "$bundle/model/silero_vad.onnx"
    # Keep the runtime's complete notices, in addition to the upstream project,
    # model and ONNX Runtime licenses. No TTS/eSpeak binary is in this bundle.
    Get-ChildItem -LiteralPath $runtime -Recurse -File | Where-Object { $_.Name -match '^(LICENSE|COPYING|NOTICE)' } | ForEach-Object {
        $noticeName = $_.FullName.Substring($runtime.Length + 1).Replace('\', '_').Replace('/', '_')
        Copy-Item -LiteralPath $_.FullName -Destination (Join-Path "$bundle/licenses" $noticeName)
    }
    foreach ($notice in $speechLock.notices) {
        Get-VerifiedSpeechFile $notice.url $notice.sha256 (Join-Path "$bundle/licenses" $notice.name)
    }
    Copy-Item -LiteralPath (Join-Path $speechRepo 'docs/local-speech.md') -Destination "$bundle/licenses/Distribution-and-source-information.md"
    $manifest = @{ version = 1; engine = 'sherpa-onnx-1.13.8'; model = 'parakeet-tdt-0.6b-v2-int8'; files = @() }
    Get-ChildItem -LiteralPath $bundle -Recurse -File | ForEach-Object {
        $manifest.files += @{ path = $_.FullName.Substring($bundle.Length + 1).Replace('\', '/'); sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant() }
    }
    # Generated deployment artifact, not hand-authored source code.
    $manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath "$bundle/bundle.json" -Encoding utf8
    New-Item -ItemType Directory -Path $Destination -Force | Out-Null
    # Remove only known obsolete generated model files, never source recordings
    # or the destination directory. They are recoverable from upstream downloads.
    foreach ($obsolete in @('model/encoder-epoch-99-avg-1.int8.onnx', 'model/decoder-epoch-99-avg-1.int8.onnx',
        'model/joiner-epoch-99-avg-1.int8.onnx', 'model/encoder.fp16.onnx', 'model/decoder.fp16.onnx',
        'model/joiner.fp16.onnx', 'model/README.md', 'licenses/English-model-card.txt')) {
        $obsoletePath = [IO.Path]::GetFullPath((Join-Path $Destination $obsolete))
        if (-not $obsoletePath.StartsWith($Destination + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Unsafe generated asset cleanup path.' }
        if (Test-Path -LiteralPath $obsoletePath -PathType Leaf) { Remove-Item -LiteralPath $obsoletePath }
    }
    Copy-Item -Path "$bundle/*" -Destination $Destination -Recurse -Force
    Write-Output "Verified English offline caption bundle prepared at $Destination"
} finally {
    # This exact directory was created above; never delete a caller's destination.
    if ([IO.Path]::GetFullPath($speechStage).StartsWith([IO.Path]::GetFullPath([IO.Path]::GetTempPath()), [StringComparison]::OrdinalIgnoreCase)) {
        Remove-Item -LiteralPath $speechStage -Recurse -Force
    }
}
