# Prepare the pinned, reviewed binary for CI builds and media tests only.
# This does not certify public redistribution or create a release package.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$provenance = Get-Content -LiteralPath (Join-Path $repoRoot 'src-tauri/resources/licenses/FFmpeg-Windows-PROVENANCE.json') -Raw | ConvertFrom-Json
$binaryPath = Join-Path $repoRoot 'src-tauri/binaries/ffmpeg-x86_64-pc-windows-msvc.exe'
$archiveUrl = 'https://github.com/GyanD/codexffmpeg/releases/download/8.1.1/ffmpeg-8.1.1-full_build.7z'
if ($provenance.schema -ne 1 -or $provenance.platform -ne 'windows-x64' -or
    $provenance.binary -ne 'src-tauri/binaries/ffmpeg-x86_64-pc-windows-msvc.exe' -or
    $provenance.providerArchive -ne $archiveUrl -or
    $provenance.providerArchiveSha256 -notmatch '^[0-9a-f]{64}$' -or
    $provenance.binarySha256 -notmatch '^[0-9a-f]{64}$') {
    throw 'Unsupported FFmpeg provenance; update preparation and provenance together.'
}

function Test-ArtifactHash([string] $ArtifactPath, [string] $ExpectedHash) {
    return (Test-Path -LiteralPath $ArtifactPath -PathType Leaf) -and
        ((Get-FileHash -LiteralPath $ArtifactPath -Algorithm SHA256).Hash -ieq $ExpectedHash)
}

if (-not (Test-ArtifactHash $binaryPath $provenance.binarySha256)) {
    $preparationRoot = Join-Path $repoRoot 'target/ci-ffmpeg'
    New-Item -ItemType Directory -Path $preparationRoot -Force | Out-Null
    $archivePath = Join-Path $preparationRoot 'ffmpeg-8.1.1-full_build.7z'
    if (-not (Test-ArtifactHash $archivePath $provenance.providerArchiveSha256)) {
        # curl is included in Windows runners. Retry transient download errors;
        # a successful HTTP response still must pass the pinned SHA-256 check.
        & curl.exe --fail --location --silent --show-error --retry 3 --connect-timeout 30 --max-time 600 --output $archivePath $archiveUrl
        if ($LASTEXITCODE -ne 0) { throw 'FFmpeg download failed.' }
        if (-not (Test-ArtifactHash $archivePath $provenance.providerArchiveSha256)) {
            throw 'FFmpeg archive checksum mismatch; refusing to extract it.'
        }
    }
    $extractor = (Get-Command 7z.exe -ErrorAction SilentlyContinue).Source
    if (-not $extractor) {
        $extractor = Join-Path $env:ProgramFiles '7-Zip/7z.exe'
    }
    if (-not (Test-Path -LiteralPath $extractor -PathType Leaf)) { throw '7-Zip is required to prepare FFmpeg.' }
    & $extractor e $archivePath 'ffmpeg-8.1.1-full_build/bin/ffmpeg.exe' "-o$preparationRoot" -y
    if ($LASTEXITCODE -ne 0) { throw 'FFmpeg extraction failed.' }
    $extractedBinary = Join-Path $preparationRoot 'ffmpeg.exe'
    if (-not (Test-ArtifactHash $extractedBinary $provenance.binarySha256)) {
        throw 'FFmpeg executable checksum mismatch; refusing to use it.'
    }
    New-Item -ItemType Directory -Path (Split-Path -Parent $binaryPath) -Force | Out-Null
    Copy-Item -LiteralPath $extractedBinary -Destination $binaryPath -Force
}

if (-not (Test-ArtifactHash $binaryPath $provenance.binarySha256)) { throw 'Prepared FFmpeg verification failed.' }
& $binaryPath -version
if ($LASTEXITCODE -ne 0) { throw 'Prepared FFmpeg cannot run.' }
$env:KELIOS_FFMPEG = $binaryPath
if ($env:GITHUB_ENV) {
    Add-Content -LiteralPath $env:GITHUB_ENV -Value "KELIOS_FFMPEG=$binaryPath" -Encoding utf8
}
Write-Host 'Pinned FFmpeg is ready for native compilation and media tests.'
