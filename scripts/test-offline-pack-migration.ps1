param([string]$MakeNsis)
$ErrorActionPreference = 'Stop'
$migrationRepo = Split-Path $PSScriptRoot -Parent
if (-not $MakeNsis) { $MakeNsis = Join-Path $env:LOCALAPPDATA 'tauri/NSIS/makensis.exe' }
if (-not (Test-Path -LiteralPath $MakeNsis -PathType Leaf)) { throw 'Pass the path to an existing makensis.exe. No app installer is built by this test.' }
$migrationTargetRoot = [IO.Path]::GetFullPath((Join-Path $migrationRepo 'target'))
$migrationTestRoot = [IO.Path]::GetFullPath((Join-Path $migrationTargetRoot ('pack-migration-test-' + [Guid]::NewGuid())))
if (-not $migrationTestRoot.StartsWith($migrationTargetRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Unsafe migration fixture path' }
New-Item -ItemType Directory -Path $migrationTestRoot | Out-Null
$migrationExe = Join-Path $migrationTestRoot 'migration-fixture.exe'
& $MakeNsis "/DKELIOS_TEST_OUTPUT=$migrationExe" (Join-Path $PSScriptRoot 'fixtures/offline-pack-migration.nsi')
if ($LASTEXITCODE -ne 0) { throw 'NSIS fixture compilation failed' }
$migrationFixture = Join-Path $PSScriptRoot 'fixtures/offline-pack-files'
foreach ($migrationPack in @('voice','speech')) {
    $migrationLegacy = Join-Path $migrationTestRoot "legacy/resources/$migrationPack"
    New-Item -ItemType Directory -Path $migrationLegacy -Force | Out-Null
    Copy-Item -Path "$migrationFixture/*" -Destination $migrationLegacy -Recurse
}
$migrationProcess = Start-Process -FilePath $migrationExe -WindowStyle Hidden -Wait -PassThru
if ($migrationProcess.ExitCode -ne 0) { throw 'Migration fixture returned an error' }
foreach ($migrationMapping in @(@('voice','kokoro'),@('speech','captions'))) {
    foreach ($migrationRelative in @('bundle.json','model/fixture.txt')) {
        $migrationSource = Join-Path $migrationTestRoot "legacy/resources/$($migrationMapping[0])/$migrationRelative"
        $migrationCopy = Join-Path $migrationTestRoot "data/$($migrationMapping[1])/$migrationRelative"
        if ((Get-FileHash -LiteralPath $migrationSource).Hash -ne (Get-FileHash -LiteralPath $migrationCopy).Hash) { throw 'Preserved resource mismatch' }
    }
}
$migrationOriginalTime = (Get-Item -LiteralPath (Join-Path $migrationTestRoot 'data/kokoro/bundle.json')).LastWriteTimeUtc
$migrationProcess = Start-Process -FilePath $migrationExe -WindowStyle Hidden -Wait -PassThru
if ($migrationProcess.ExitCode -ne 0) { throw 'Repeated migration failed' }
if ((Get-Item -LiteralPath (Join-Path $migrationTestRoot 'data/kokoro/bundle.json')).LastWriteTimeUtc -ne $migrationOriginalTime) { throw 'Existing installed pack was overwritten' }
Write-Output "PASS: real NSIS fixture preserves nested legacy packs, retains originals, and does not overwrite installed packs. Artifacts: $migrationTestRoot"
