#Requires -Version 7.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $BinDir,
    [Parameter(Mandatory)] [string] $OutputDir,
    [Parameter(Mandatory)] [ValidatePattern('^\d+\.\d+\.\d+$')] [string] $Version,
    [ValidateSet('x64', 'arm64')] [string] $Arch = 'x64'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'Windows packaging must run on Windows.' }
$bin = (Get-Item -LiteralPath $BinDir).FullName
$repo = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..\..')).FullName
$branding = Join-Path $repo 'assets\branding'

$guiStagedName = 'Numera core Browser.exe'
$cliName = 'Numera-Browser-core-cli.exe'
$guiSourceName = if (Test-Path -LiteralPath (Join-Path $bin 'numera-core-gui.exe') -PathType Leaf) {
    'numera-core-gui.exe'
} elseif (Test-Path -LiteralPath (Join-Path $bin $guiStagedName) -PathType Leaf) {
    $guiStagedName
} else {
    throw "Missing Windows binary: numera-core-gui.exe (or $guiStagedName)"
}

$msiCopyMap = @(
    @{ Source = $guiSourceName; Dest = $guiStagedName },
    @{ Source = $cliName; Dest = $cliName },
    @{ Source = 'uninstall.exe'; Dest = 'uninstall.exe' }
)
$portableCopyMap = @(
    @{ Source = $guiSourceName; Dest = $guiStagedName },
    @{ Source = $cliName; Dest = $cliName },
    @{ Source = 'uninstall.exe'; Dest = 'uninstall.exe' }
)
foreach ($entry in $msiCopyMap) {
    if (-not (Test-Path -LiteralPath (Join-Path $bin $entry.Source) -PathType Leaf)) {
        throw "Missing Windows binary: $($entry.Source)"
    }
}

$output = [IO.Path]::GetFullPath($OutputDir)
if ($output -eq $bin) { throw 'OutputDir must differ from BinDir.' }
$null = [IO.Directory]::CreateDirectory($output)
$base = "numera-core-$Version-windows-$Arch"
$zip = "$base-portable.zip"
$msi = "$base.msi"
$cliStandalone = "Numera-Browser-core-cli-$Version-windows-$Arch.exe"
foreach ($name in @($zip, $msi, $cliStandalone, 'sha256sums.txt', 'package-manifest.json')) {
    if (Test-Path -LiteralPath (Join-Path $output $name)) { throw "Output already exists: $name" }
}

$wix = Get-Command wix -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -eq $wix) {
    throw 'WiX is not installed. Cannot build Windows MSI installer.'
}

$work = Join-Path $output ('.numera-package-' + [Guid]::NewGuid().ToString('N'))
$msiStage = Join-Path $work 'msi-stage'
$portableStage = Join-Path $work 'portable-stage'
$null = [IO.Directory]::CreateDirectory($msiStage)
$null = [IO.Directory]::CreateDirectory($portableStage)
try {
    foreach ($entry in $msiCopyMap) {
        Copy-Item -LiteralPath (Join-Path $bin $entry.Source) -Destination (Join-Path $msiStage $entry.Dest)
    }
    foreach ($entry in $portableCopyMap) {
        Copy-Item -LiteralPath (Join-Path $bin $entry.Source) -Destination (Join-Path $portableStage $entry.Dest)
    }
    [IO.Compression.ZipFile]::CreateFromDirectory($portableStage, (Join-Path $work $zip))
    & $wix.Source build (Join-Path $PSScriptRoot 'numera-core.wxs') -arch $Arch `
        -d "StageDir=$msiStage" -d "BrandingDir=$branding" -d "PackageVersion=$Version" -o (Join-Path $work $msi)
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath (Join-Path $work $msi) -PathType Leaf)) {
        throw 'WiX did not produce a Windows installer.'
    }
    Copy-Item -LiteralPath (Join-Path $msiStage $cliName) -Destination (Join-Path $work $cliStandalone)
    $artifacts = @($zip, $msi, $cliStandalone)
    $entries = foreach ($name in $artifacts) {
        $file = Get-Item -LiteralPath (Join-Path $work $name)
        [ordered]@{ name = $name; length = $file.Length; sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName).Hash.ToLowerInvariant() }
    }
    $sums = @($entries | ForEach-Object { "$($_.sha256)  $($_.name)" })
    Set-Content -LiteralPath (Join-Path $work 'sha256sums.txt') -Value $sums -Encoding utf8NoBOM
    $manifest = [ordered]@{
        schema_version = 1
        version = $Version
        target = if ($Arch -eq 'arm64') { 'windows_aarch64' } else { 'windows_x86_64' }
        signed = $false
        artifacts = @($entries)
    }
    $manifest | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $work 'package-manifest.json') -Encoding utf8NoBOM
    foreach ($name in ($artifacts + @('sha256sums.txt', 'package-manifest.json'))) {
        [IO.File]::Move((Join-Path $work $name), (Join-Path $output $name))
    }
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
