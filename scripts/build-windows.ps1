# Opt-in build wrapper. Standard Tauri outputs are preserved; named release
# copies are staged only after the requested build succeeds.
[CmdletBinding()]
param(
    [ValidateSet('nsis', 'msi')]
    [string[]] $Bundles = @('nsis', 'msi')
)

$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
    throw 'Run this x64 installer build command on Windows x64.'
}
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Push-Location -LiteralPath $repoRoot
try {
    $bundleList = ($Bundles | Select-Object -Unique) -join ','
    & cargo tauri build --bundles $bundleList --ci -- --locked
    if ($LASTEXITCODE -ne 0) { throw 'Windows build failed; no release copies were staged.' }
    & (Join-Path $PSScriptRoot 'package-windows-installers.ps1') -Bundles $Bundles
} finally {
    Pop-Location
}
