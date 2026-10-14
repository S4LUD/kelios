param([string]$ModelArchive)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or -not [Environment]::Is64BitProcess) { throw 'Voice generation requires Windows x64.' }
$voiceRepo = Split-Path $PSScriptRoot -Parent
$voiceDestination = Join-Path $voiceRepo 'src-tauri/resources/voice'
$voiceLock = Get-Content (Join-Path $PSScriptRoot 'local-voice.lock.json') -Raw | ConvertFrom-Json
$voiceStage = Join-Path ([IO.Path]::GetTempPath()) ('kelios-voice-' + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $voiceStage | Out-Null
function Get-VerifiedVoiceFile($url,$hash,$path) {
    New-Item -ItemType Directory -Path (Split-Path $path -Parent) -Force | Out-Null
    if ($voiceBundle -and $path.StartsWith($voiceBundle,[StringComparison]::OrdinalIgnoreCase)) {
        $cached = Join-Path $voiceDestination $path.Substring($voiceBundle.Length + 1)
        if ((Test-Path -LiteralPath $cached -PathType Leaf) -and (Get-FileHash -LiteralPath $cached).Hash.ToLowerInvariant() -eq $hash) {
            Copy-Item -LiteralPath $cached -Destination $path
            return
        }
    }
    Invoke-WebRequest -Uri $url -OutFile $path
    if ((Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant() -ne $hash) {throw "Voice asset checksum mismatch: $url"}
}
try {
    $archive = Join-Path $voiceStage 'runtime.tar.bz2'
    Get-VerifiedVoiceFile $voiceLock.runtime.url $voiceLock.runtime.sha256 $archive
    & tar -xf $archive -C $voiceStage
    if ($LASTEXITCODE -ne 0) {throw 'Voice runtime extraction failed.'}
    $runtime = Join-Path $voiceStage $voiceLock.runtime.directory
    $voiceBundle = Join-Path $voiceStage 'bundle'
    New-Item -ItemType Directory -Path "$voiceBundle/runtime","$voiceBundle/model","$voiceBundle/sources","$voiceBundle/licenses" | Out-Null
    Copy-Item -LiteralPath "$runtime/bin/sherpa-onnx-offline-tts.exe" -Destination "$voiceBundle/runtime/"
    Get-ChildItem -LiteralPath "$runtime/lib" -Filter '*.dll' | Copy-Item -Destination "$voiceBundle/runtime/"
    $modelArchivePath = Join-Path $voiceStage 'model.tar.bz2'
    if ($ModelArchive) {
        if ((Get-FileHash -LiteralPath $ModelArchive).Hash.ToLowerInvariant() -ne $voiceLock.model.sha256) {throw 'Voice model archive checksum mismatch.'}
        Copy-Item -LiteralPath $ModelArchive -Destination $modelArchivePath
    } else {Get-VerifiedVoiceFile $voiceLock.model.url $voiceLock.model.sha256 $modelArchivePath}
    & tar -xf $modelArchivePath -C $voiceStage
    if ($LASTEXITCODE -ne 0) {throw 'Voice model extraction failed.'}
    $voiceModel = Join-Path $voiceStage $voiceLock.model.directory
    foreach ($file in $voiceLock.model.files) {
        if ((Get-FileHash -LiteralPath (Join-Path $voiceModel $file.name)).Hash.ToLowerInvariant() -ne $file.sha256) {throw "Voice model checksum mismatch: $($file.name)"}
    }
    Copy-Item -LiteralPath "$voiceModel/model.onnx","$voiceModel/voices.bin","$voiceModel/tokens.txt" -Destination "$voiceBundle/model/"
    Copy-Item -LiteralPath "$voiceModel/espeak-ng-data" -Destination "$voiceBundle/model/" -Recurse
    Copy-Item -LiteralPath "$voiceModel/LICENSE" -Destination "$voiceBundle/licenses/Kokoro-LICENSE.txt"
    Copy-Item -LiteralPath "$voiceModel/README.md" -Destination "$voiceBundle/licenses/Voice-model-card.txt"
    foreach ($source in $voiceLock.sources) {
        Get-VerifiedVoiceFile $source.url $source.sha256 (Join-Path "$voiceBundle/sources" $source.name)
    }
    # Source archives contain complete upstream notices and build scripts.
    # Never replace delivery of corresponding sources with a guessed URL/offer.
    Get-VerifiedVoiceFile 'https://raw.githubusercontent.com/csukuangfj/espeak-ng/ed530aa113046142eb5115cf2fc9157854d0ffe1/COPYING' '8ceb4b9ee5adedde47b31e975c1d90c73ad27b6b165a1dcd80c7c545eb65b903' "$voiceBundle/licenses/GPL-3.0.txt"
    Copy-Item -LiteralPath (Join-Path $voiceRepo 'docs/local-voice.md') -Destination "$voiceBundle/licenses/Distribution-and-build-information.md"
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'local-voice.lock.json') -Destination "$voiceBundle/sources/asset-inventory.json"
    $manifest = @{version=1;engine='sherpa-onnx-1.13.8';model='kokoro-en-v0_19';files=@()}
    Get-ChildItem -LiteralPath $voiceBundle -Recurse -File | ForEach-Object {
        $manifest.files += @{path=$_.FullName.Substring($voiceBundle.Length+1).Replace('\','/');sha256=(Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()}
    }
    $manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath "$voiceBundle/bundle.json" -Encoding utf8
    New-Item -ItemType Directory -Path $voiceDestination -Force | Out-Null
    Copy-Item -Path "$voiceBundle/*" -Destination $voiceDestination -Recurse -Force
    # These exact generated files belong to the retired single-voice pack.
    # Never touch project media or recursively remove the resource directory.
    foreach ($obsolete in @('model/vits-ljs.int8.onnx','model/lexicon.txt','licenses/CMU-dictionary-LICENSE.txt')) {
        $obsoletePath = [IO.Path]::GetFullPath((Join-Path $voiceDestination $obsolete))
        $voiceRootPrefix = [IO.Path]::GetFullPath($voiceDestination) + [IO.Path]::DirectorySeparatorChar
        if (-not $obsoletePath.StartsWith($voiceRootPrefix,[StringComparison]::OrdinalIgnoreCase)) {throw 'Unsafe obsolete voice resource path.'}
        if (Test-Path -LiteralPath $obsoletePath -PathType Leaf) {Remove-Item -LiteralPath $obsoletePath -Force}
    }
    Write-Output "Verified offline English voice pack and source archives prepared."
} finally {
    if ([IO.Path]::GetFullPath($voiceStage).StartsWith([IO.Path]::GetFullPath([IO.Path]::GetTempPath()),[StringComparison]::OrdinalIgnoreCase)) {
        Remove-Item -LiteralPath $voiceStage -Recurse -Force
    }
}
