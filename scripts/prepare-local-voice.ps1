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
    foreach ($file in $voiceLock.model.files) {
        Get-VerifiedVoiceFile ($voiceLock.model.base_url+'/'+$file.name) $file.sha256 (Join-Path "$voiceBundle/model" $file.name)
    }
    foreach ($source in $voiceLock.sources) {
        Get-VerifiedVoiceFile $source.url $source.sha256 (Join-Path "$voiceBundle/sources" $source.name)
    }
    # Source archives contain complete upstream notices and build scripts.
    # Never replace delivery of corresponding sources with a guessed URL/offer.
    Get-VerifiedVoiceFile 'https://raw.githubusercontent.com/csukuangfj/espeak-ng/ed530aa113046142eb5115cf2fc9157854d0ffe1/COPYING' '8ceb4b9ee5adedde47b31e975c1d90c73ad27b6b165a1dcd80c7c545eb65b903' "$voiceBundle/licenses/GPL-3.0.txt"
    Get-VerifiedVoiceFile ($voiceLock.model.base_url+'/README.md') '26711a83b9cfccab716b482512ee95f53de9aaf68c3a3c4400c789ab52892a3c' "$voiceBundle/licenses/Voice-model-card.txt"
    Get-VerifiedVoiceFile 'https://raw.githubusercontent.com/cmusphinx/cmudict/master/LICENSE' 'bd4ce8e44170a5f9f481310ca85c51de3c4f851a65e679b40e603b143bd3542a' "$voiceBundle/licenses/CMU-dictionary-LICENSE.txt"
    Copy-Item -LiteralPath (Join-Path $voiceRepo 'docs/local-voice.md') -Destination "$voiceBundle/licenses/Distribution-and-build-information.md"
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'local-voice.lock.json') -Destination "$voiceBundle/sources/asset-inventory.json"
    $manifest = @{version=1;engine='sherpa-onnx-1.13.8';model='vits-ljs-int8';files=@()}
    Get-ChildItem -LiteralPath $voiceBundle -Recurse -File | ForEach-Object {
        $manifest.files += @{path=$_.FullName.Substring($voiceBundle.Length+1).Replace('\','/');sha256=(Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()}
    }
    $manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath "$voiceBundle/bundle.json" -Encoding utf8
    New-Item -ItemType Directory -Path $voiceDestination -Force | Out-Null
    Copy-Item -Path "$voiceBundle/*" -Destination $voiceDestination -Recurse -Force
    Write-Output "Verified offline English voice pack and source archives prepared."
} finally {
    if ([IO.Path]::GetFullPath($voiceStage).StartsWith([IO.Path]::GetFullPath([IO.Path]::GetTempPath()),[StringComparison]::OrdinalIgnoreCase)) {
        Remove-Item -LiteralPath $voiceStage -Recurse -Force
    }
}
