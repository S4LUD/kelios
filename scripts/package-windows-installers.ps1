# Stage existing installers with release-friendly names. Never builds the app.
[CmdletBinding()]
param(
    [ValidateSet('nsis', 'msi')]
    [string[]] $Bundles = @('nsis', 'msi'),
    [string] $BundleDirectory,
    [switch] $Plan
)

$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$config = Get-Content -LiteralPath (Join-Path $repoRoot 'src-tauri/tauri.conf.json') -Raw | ConvertFrom-Json
$version = [string] $config.version
$product = [string] $config.productName
if ($version -notmatch '^\d+\.\d+\.\d+$' -or $product -ne 'kelios') {
    throw 'This Windows packaging command expects Kelios with a stable major.minor.patch version.'
}
if (-not $BundleDirectory) {
    $targetRoot = if ($env:CARGO_TARGET_DIR) {
        [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR, $repoRoot)
    } else { Join-Path $repoRoot 'target' }
    $BundleDirectory = Join-Path $targetRoot 'release/bundle'
}
$BundleDirectory = [IO.Path]::GetFullPath($BundleDirectory)
$outputDirectory = Join-Path (Split-Path -Parent $BundleDirectory) 'installers'
$items = @(
    foreach ($bundle in ($Bundles | Select-Object -Unique)) {
        if ($bundle -eq 'nsis') {
            [pscustomobject]@{
                Kind = 'nsis'
                Source = Join-Path $BundleDirectory "nsis/${product}_${version}_x64-setup.exe"
                Destination = Join-Path $outputDirectory "Kelios-Setup-$version-x64.exe"
                Version = $version
            }
        } else {
            [pscustomobject]@{
                Kind = 'msi'
                Source = Join-Path $BundleDirectory "msi/${product}_${version}_x64_en-US.msi"
                Destination = Join-Path $outputDirectory "Kelios-$version-x64.msi"
                Version = $version
            }
        }
    }
)

# Read-only naming preview: does not require installers or create directories.
if ($Plan) { return $items }
if (-not $IsWindows) { throw 'Windows installer metadata must be verified on Windows.' }

function Get-MsiVersion([string] $Path) {
    $installer = $null; $database = $null; $view = $null; $record = $null
    try {
        $installer = New-Object -ComObject WindowsInstaller.Installer
        $database = $installer.OpenDatabase($Path, 0) # Read-only, never install.
        $view = $database.OpenView("SELECT ``Value`` FROM ``Property`` WHERE ``Property`` = 'ProductVersion'")
        $view.Execute()
        $record = $view.Fetch()
        if (-not $record) { throw 'MSI contains no ProductVersion.' }
        return [string] $record.StringData(1)
    } finally {
        foreach ($comObject in @($record, $view, $database, $installer)) {
            if ($null -ne $comObject) {
                [void] [Runtime.InteropServices.Marshal]::FinalReleaseComObject($comObject)
            }
        }
    }
}

# Validate every requested input before staging anything. An older installer is
# never relabelled as a new release just because its filename was changed.
foreach ($item in $items) {
    $file = Get-Item -LiteralPath $item.Source -ErrorAction Stop
    if ($file.PSIsContainer -or $file.Length -eq 0) { throw "Invalid installer: $($item.Source)" }
    $embeddedVersion = if ($item.Kind -eq 'nsis') {
        [Diagnostics.FileVersionInfo]::GetVersionInfo($file.FullName).ProductVersion
    } else { Get-MsiVersion $file.FullName }
    if ($embeddedVersion -ne $version) {
        throw "Installer version '$embeddedVersion' differs from configured '$version': $($item.Source)"
    }
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $item | Add-Member -NotePropertyName SHA256 -NotePropertyValue $hash
    if (Test-Path -LiteralPath $item.Destination) {
        if ((Get-FileHash -LiteralPath $item.Destination -Algorithm SHA256).Hash -ine $hash) {
            throw "A different installer already exists at $($item.Destination). Move it aside explicitly before packaging."
        }
    }
}
New-Item -ItemType Directory -Path $outputDirectory -Force | Out-Null
foreach ($item in $items) {
    if (Test-Path -LiteralPath $item.Destination) { continue }
    $temporary = Join-Path $outputDirectory ('.kelios-package-' + [guid]::NewGuid().ToString('N') + '.tmp')
    try {
        Copy-Item -LiteralPath $item.Source -Destination $temporary
        if ((Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash -ine $item.SHA256) {
            throw 'Installer staging checksum mismatch.'
        }
        Move-Item -LiteralPath $temporary -Destination $item.Destination
    } finally {
        if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary }
    }
}
# Keep Tauri's original outputs intact; only release copies use the new names.
$items | Select-Object Destination, Version, SHA256
