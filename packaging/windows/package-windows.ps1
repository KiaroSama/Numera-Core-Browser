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
$files = @('numera-core.exe', 'numera-core-daemon.exe', 'numera-core-engine-host.exe', 'numera-core-gui.exe', 'uninstall.exe')
foreach ($name in $files) {
    if (-not (Test-Path -LiteralPath (Join-Path $bin $name) -PathType Leaf)) {
        throw "Missing Windows binary: $name"
    }
}
$output = [IO.Path]::GetFullPath($OutputDir)
if ($output -eq $bin) { throw 'OutputDir must differ from BinDir.' }
$null = [IO.Directory]::CreateDirectory($output)
$base = "numera-core-$Version-windows-$Arch"
$zip = "$base.zip"
$msi = "$base.msi"
foreach ($name in @($zip, $msi, 'sha256sums.txt', 'package-manifest.json')) {
    if (Test-Path -LiteralPath (Join-Path $output $name)) { throw "Output already exists: $name" }
}
$work = Join-Path $output ('.numera-package-' + [Guid]::NewGuid().ToString('N'))
$stage = Join-Path $work 'stage'
$null = [IO.Directory]::CreateDirectory($stage)
try {
    foreach ($name in $files) {
        Copy-Item -LiteralPath (Join-Path $bin $name) -Destination (Join-Path $stage $name)
    }
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, (Join-Path $work $zip))
    $artifacts = @($zip)
    $wix = Get-Command wix -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -ne $wix) {
        & $wix.Source build (Join-Path $PSScriptRoot 'numera-core.wxs') -arch $Arch `
            -d "StageDir=$stage" -d "BrandingDir=$branding" -d "PackageVersion=$Version" -o (Join-Path $work $msi)
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath (Join-Path $work $msi) -PathType Leaf)) {
            throw 'WiX did not produce a Windows installer.'
        }
        $artifacts += $msi
    } else {
        Write-Warning 'WiX is not installed. Only the portable ZIP will be packaged.'
    }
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
