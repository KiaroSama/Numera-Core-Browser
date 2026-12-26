#Requires -Version 7.0
<#
.SYNOPSIS
  Google Cloud Spot Runner controller for Numera Core Browser GitHub Actions builds.
.DESCRIPTION
  Selects the lowest-cost qualifying Spot VM across accessible GCP regions/zones, enforces
  $3.00/hr and $25.00 total budget caps, and enforces a 4-layer 5-hour self-destruct:
    1) Compute Engine API scheduling.terminationTime + instanceTerminationAction=DELETE + autoDelete disks
    2) Guest startup-script dead-man's switch (4h55m hard shutdown + immediate exit after ephemeral job)
    3) Controller explicit teardown (GitHub runner deregister + VM delete + absence check)
    4) Sweep verification mode (-VerifyClean) confirming zero VMs, disks, IPs, or GitHub runners remain.
#>
[CmdletBinding()]
param(
    [ValidateSet('linux_x86_64', 'windows_x86_64')] [string] $Target = 'linux_x86_64',
    [string] $Repo = 'KiaroSama/Numera-Core-Browser',
    [string] $RunnerLabel = '',
    [string] $Project = 'project-706634b7-e2ee-49c3-adc',
    [double] $MaxHourlyUsd = 3.00,
    [double] $MaxTotalUsd = 25.00,
    [int] $MaxWallSeconds = 18000,
    [int] $DiskGb = 240,
    [ValidateSet('pd-balanced', 'pd-standard')] [string] $DiskType = 'pd-balanced',
    [int] $MinMemGb = 32,
    [switch] $PlanOnly,
    [switch] $VerifyClean,
    [switch] $LaunchAndWait,
    [string] $WorkflowFile = '',
    [string] $WorkflowInputsJson = '{}',
    [string] $ReceiptPath = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Log-Info([string]$msg) { Write-Host "[$([DateTimeOffset]::UtcNow.ToString('o'))] [INFO] [gcp-runner] $msg" }
function Log-Warn([string]$msg) { Write-Host "[$([DateTimeOffset]::UtcNow.ToString('o'))] [WARNING] [gcp-runner] $msg" }
function Log-Err([string]$msg)  { Write-Host "[$([DateTimeOffset]::UtcNow.ToString('o'))] [ERROR] [gcp-runner] $msg" }

if ($VerifyClean) {
    Log-Info "Running full zero-resource verification on GCP project $Project and GitHub $Repo..."
    $vms = gcloud compute instances list --project=$Project --filter="labels.numera-controller=spot-v1" --format=json | ConvertFrom-Json
    $disks = gcloud compute disks list --project=$Project --filter="labels.numera-controller=spot-v1" --format=json | ConvertFrom-Json
    $addrs = gcloud compute addresses list --project=$Project --filter="labels.numera-controller=spot-v1" --format=json | ConvertFrom-Json
    $runners = (gh api "repos/$Repo/actions/runners" | ConvertFrom-Json).runners | Where-Object { $_.name -like 'numera-gcp-*' }
    $vmCount = @($vms).Count; $diskCount = @($disks).Count; $addrCount = @($addrs).Count; $runCount = @($runners).Count
    Log-Info "Remaining controller resources: VMs=$vmCount Disks=$diskCount Addresses=$addrCount Runners=$runCount"
    if ($vmCount -gt 0 -or $diskCount -gt 0 -or $addrCount -gt 0 -or $runCount -gt 0) {
        Log-Err "CLEANUP_PENDING: Found surviving controller resources!"
        exit 2
    }
    Log-Info "CLEAN: Zero leftover GCP VMs, disks, IPs, or GitHub self-hosted runners."
    exit 0
}

$tok = (gcloud auth print-access-token).Trim()
if (-not $tok) { throw 'Failed to obtain gcloud access token.' }
$hdr = @{ Authorization = "Bearer $tok"; 'Content-Type' = 'application/json' }

# Respect project CPUS_ALL_REGIONS quota dynamically.
$pInfo = Invoke-RestMethod -Uri "https://compute.googleapis.com/compute/v1/projects/$Project" -Headers $hdr -TimeoutSec 20
$cpuQuota = ($pInfo.quotas | Where-Object { $_.metric -eq 'CPUS_ALL_REGIONS' } | Select-Object -First 1)
$maxVcpu = if ($cpuQuota) { [int]($cpuQuota.limit - $cpuQuota.usage) } else { 12 }
Log-Info "Project $Project available CPUS_ALL_REGIONS=$maxVcpu"

$machineCandidates = @()
if ($maxVcpu -ge 16 -and $MinMemGb -le 64) {
    $machineCandidates += @{ type = 'n2-standard-16'; vcpus = 16; mem_gb = 64 }
    $machineCandidates += @{ type = 'n4-standard-16'; vcpus = 16; mem_gb = 64 }
}
if ($maxVcpu -ge 8) {
    $machineCandidates += @{ type = 'n2-highmem-8'; vcpus = 8; mem_gb = 64 }
    if ($MinMemGb -le 32) {
        $machineCandidates += @{ type = 'n2-standard-8'; vcpus = 8; mem_gb = 32 }
    }
} else {
    throw "Insufficient CPUS_ALL_REGIONS quota ($maxVcpu)."
}

# Scan accessible high-availability GCP regions (cost-effective tiers worldwide)
$regions = @('europe-west4','europe-north1','europe-west1','europe-west2','europe-west3','europe-central2','us-central1','us-east1','us-east4','us-west1','us-west4','us-south1','northamerica-northeast1','northamerica-northeast2','asia-east1','asia-northeast1','asia-southeast1')
$workItems = foreach ($mc in $machineCandidates) {
    foreach ($reg in $regions) {
        [PSCustomObject]@{ mc = $mc; reg = $reg }
    }
}

# Pre-check regional SSD_TOTAL_GB headroom when using pd-balanced so we never pick an over-committed region.
$regionFreeSsd = @{}
if ($DiskType -eq 'pd-balanced') {
    foreach ($reg in $regions) {
        try {
            $regInfo = Invoke-RestMethod -Uri "https://compute.googleapis.com/compute/v1/projects/$Project/regions/$reg" -Headers $hdr -TimeoutSec 10
            $ssdQ = $regInfo.quotas | Where-Object { $_.metric -eq 'SSD_TOTAL_GB' } | Select-Object -First 1
            if ($ssdQ) { $regionFreeSsd[$reg] = [double]($ssdQ.limit - $ssdQ.usage) }
        } catch {}
    }
}

$scanResults = $workItems | ForEach-Object -ThrottleLimit 8 -Parallel {
    $mc = $_.mc
    $reg = $_.reg
    $hdr = $using:hdr
    $Project = $using:Project
    $Target = $using:Target
    $DiskGb = $using:DiskGb
    $DiskType = $using:DiskType
    $regionFreeSsd = $using:regionFreeSsd
    $MaxHourlyUsd = $using:MaxHourlyUsd
    $localCands = @()
    $localRej = @()
    if ($DiskType -eq 'pd-balanced' -and $regionFreeSsd.ContainsKey($reg) -and $regionFreeSsd[$reg] -lt $DiskGb) {
        $localRej += "$reg/$($mc.type): ssd_quota ($($regionFreeSsd[$reg]) < $DiskGb)"
        return [PSCustomObject]@{ cands = $localCands; rej = $localRej }
    }
    try {
        $bPrice = @{ instanceProperties = @{ machineType = $mc.type; scheduling = @{ provisioningModel = 'SPOT' } }; types = @('PRICE') } | ConvertTo-Json -Depth 5 -Compress
        $rp = Invoke-RestMethod -Method POST -Uri "https://compute.googleapis.com/compute/beta/projects/$Project/regions/$reg/advice/capacityHistory" -Headers $hdr -Body $bPrice -TimeoutSec 10
        $lp = $rp.priceHistory[-1].listPrice
        $units = if ($lp.PSObject.Properties['units']) { [double]$lp.units } else { 0.0 }
        $nanos = if ($lp.PSObject.Properties['nanos']) { [double]$lp.nanos } else { 0.0 }
        $computeUsd = $units + ($nanos / 1e9)
        $osUsd = if ($Target -eq 'windows_x86_64') { $mc.vcpus * 0.046 } else { 0.0 }
        $diskRate = if ($DiskType -eq 'pd-standard') { 0.04 } else { 0.10 }
        $diskUsd = ($DiskGb * $diskRate) / 730.0
        $allInUsd = [math]::Round($computeUsd + $osUsd + $diskUsd, 4)

        if ($allInUsd -gt $MaxHourlyUsd) {
            $localRej += "$reg/$($mc.type): hourly_cap ($allInUsd > $MaxHourlyUsd)"
            return [PSCustomObject]@{ cands = $localCands; rej = $localRej }
        }

        foreach ($suffix in @('a','b','c')) {
            $zone = "$reg-$suffix"
            try {
                $bHist = @{ instanceProperties = @{ machineType = $mc.type; scheduling = @{ provisioningModel = 'SPOT' } }; locationPolicy = @{ location = "zones/$zone" }; types = @('PREEMPTION') } | ConvertTo-Json -Depth 5 -Compress
                $rh = Invoke-RestMethod -Method POST -Uri "https://compute.googleapis.com/compute/beta/projects/$Project/regions/$reg/advice/capacityHistory" -Headers $hdr -Body $bHist -TimeoutSec 8
                $nowUtc = [DateTimeOffset]::UtcNow
                $complete = New-Object System.Collections.Generic.List[double]
                foreach ($item in $rh.preemptionHistory) {
                    $sTime = [DateTimeOffset]::Parse($item.interval.startTime)
                    $eTime = [DateTimeOffset]::Parse($item.interval.endTime)
                    if ($eTime -gt $nowUtc) { continue }
                    $days = [Math]::Max(1, [int][Math]::Round(($eTime - $sTime).TotalDays))
                    $rate = [double]$item.preemptionRate
                    for ($d = 0; $d -lt $days; $d++) { $complete.Add($rate) }
                }
                if ($complete.Count -lt 2) { continue }
                $meanFull = ($complete | Measure-Object -Average).Average
                $last7Start = [Math]::Max(0, $complete.Count - 7)
                $last7 = @($complete[$last7Start..($complete.Count - 1)])
                $mean7 = ($last7 | Measure-Object -Average).Average
                $peak7 = ($last7 | Measure-Object -Maximum).Maximum
                if ($complete.Count -lt 27 -or $meanFull -gt 0.05 -or $mean7 -gt 0.05 -or $peak7 -gt 0.15) {
                    $localRej += "$zone/$($mc.type): risk (days=$($complete.Count) m30=$([math]::Round($meanFull*100,1))% m7=$([math]::Round($mean7*100,1))% p7=$([math]::Round($peak7*100,1))%)"
                    continue
                }

                $bCap = @{
                    instanceProperties = @{ scheduling = @{ provisioningModel = 'SPOT' } }
                    instanceFlexibilityPolicy = @{ instanceSelections = @{ build = @{ machineTypes = @($mc.type) } } }
                    distributionPolicy = @{ targetShape = 'ANY_SINGLE_ZONE'; zones = @(@{ zone = "zones/$zone" }) }
                    size = 1
                } | ConvertTo-Json -Depth 6 -Compress
                $rc = Invoke-RestMethod -Method POST -Uri "https://compute.googleapis.com/compute/beta/projects/$Project/regions/$reg/advice/capacity" -Headers $hdr -Body $bCap -TimeoutSec 8
                $rec = $rc.recommendations | Select-Object -First 1
                if (-not $rec) { continue }
                $obt = [double]$rec.scores.obtainability
                $upt = [int](($rec.scores.estimatedUptime) -replace 's$','')
                if ($obt -lt 0.70 -or $upt -lt 3600) {
                    $localRej += "$zone/$($mc.type): capacity (obt=$obt upt=${upt}s)"
                    continue
                }

                $localCands += [PSCustomObject]@{
                    region = $reg
                    zone = $zone
                    machine_type = $mc.type
                    vcpus = $mc.vcpus
                    mem_gb = $mc.mem_gb
                    all_in_hourly_usd = $allInUsd
                    compute_usd = [math]::Round($computeUsd, 4)
                    os_usd = [math]::Round($osUsd, 4)
                    disk_usd = [math]::Round($diskUsd, 4)
                    complete_days = $complete.Count
                    mean_30d_pct = [math]::Round($meanFull * 100, 2)
                    mean_7d_pct = [math]::Round($mean7 * 100, 2)
                    peak_7d_pct = [math]::Round($peak7 * 100, 2)
                    obtainability = $obt
                    estimated_uptime_s = $upt
                }
            } catch {}
        }
    } catch {}
    [PSCustomObject]@{ cands = $localCands; rej = $localRej }
}

$candidates = @($scanResults | ForEach-Object { $_.cands })
$rejected = @($scanResults | ForEach-Object { $_.rej })

$ranked = @($candidates | Sort-Object all_in_hourly_usd, mean_7d_pct, mean_30d_pct, @{Expression='obtainability';Descending=$true})
$winner = $ranked | Select-Object -First 1
$report = [ordered]@{
    timestamp_utc = [DateTimeOffset]::UtcNow.ToString('o')
    project = $Project
    target = $Target
    max_hourly_usd = $MaxHourlyUsd
    max_total_usd = $MaxTotalUsd
    max_wall_seconds = $MaxWallSeconds
    available_vcpus = $maxVcpu
    qualifying_count = $ranked.Count
    rejected_count = $rejected.Count
    top_5 = @($ranked | Select-Object -First 5)
    selected = $winner
}
$reportJson = $report | ConvertTo-Json -Depth 6
if ($PlanOnly -or -not $LaunchAndWait) {
    Write-Output $reportJson
    if (-not $winner) { Log-Warn 'No candidate satisfied strict 27d/5%/15%/0.7/3600s filters.'; exit 3 }
    exit 0
}

if (-not $winner) { throw 'No qualifying Spot VM candidate found within policy limits.' }
if (-not $WorkflowFile) { throw '-WorkflowFile is required with -LaunchAndWait.' }

$attempt = [Guid]::NewGuid().ToString('N').Substring(0, 8)
if (-not $RunnerLabel) { $RunnerLabel = "gcp-spot-$attempt" }
$vmName = "numera-gcp-$attempt"
$termTime = [DateTimeOffset]::UtcNow.AddSeconds($MaxWallSeconds).ToString('o')
$labels = "numera-controller=spot-v1,numera-attempt=$attempt,numera-target=$($Target.Replace('_','-'))"

Log-Info "Selected $($winner.zone) / $($winner.machine_type) at `$$($winner.all_in_hourly_usd)/hr (TTL=$termTime)"

# Generate single-use ephemeral GitHub JIT runner config
$jitPayload = @{
    name = $vmName
    runner_group_id = 1
    labels = @($RunnerLabel)
    work_folder = '_work'
} | ConvertTo-Json -Compress
$jitResp = $jitPayload | gh api --method POST "repos/$Repo/actions/runners/generate-jitconfig" --input - | ConvertFrom-Json
$runnerId = $jitResp.runner.id
$encodedJit = $jitResp.encoded_jit_config
Log-Info "Registered ephemeral GitHub JIT runner id=$runnerId label=$RunnerLabel"

# Upload single-use JIT payload to project bootstrap bucket (never embedded in instance metadata).
$bootstrapBucket = 'numera-spot-bootstrap-706634b7'
$jitObject = "numera-core-browser/$attempt/jit.b64"
$jitObjectEnc = [Uri]::EscapeDataString($jitObject)
$workerSa = "numera-spot-worker@$Project.iam.gserviceaccount.com"
$jitBytes = [Text.Encoding]::UTF8.GetBytes($encodedJit)
$null = Invoke-RestMethod -Method POST -Uri "https://storage.googleapis.com/upload/storage/v1/b/$bootstrapBucket/o?uploadType=media&name=$jitObjectEnc" -Headers @{ Authorization = "Bearer $tok"; 'Content-Type' = 'text/plain' } -Body $jitBytes -TimeoutSec 30
Log-Info "Uploaded single-use JIT config to gs://$bootstrapBucket/$jitObject"

# Dynamically resolve latest actions/runner release (fallback v2.339.1).
$runnerTag = 'v2.339.1'
try {
    $resolvedTag = (gh api repos/actions/runner/releases/latest --jq '.tag_name' 2>$null).Trim()
    if ($resolvedTag -match '^v\d+\.\d+\.\d+$') { $runnerTag = $resolvedTag }
} catch {}
$runnerVer = $runnerTag.TrimStart('v')
Log-Info "Using actions/runner release $runnerTag"

$imageFamily = if ($Target -eq 'windows_x86_64') { 'windows-2025' } else { 'ubuntu-2404-lts-amd64' }
$imageProject = if ($Target -eq 'windows_x86_64') { 'windows-cloud' } else { 'ubuntu-os-cloud' }

$startupPath = Join-Path ([IO.Path]::GetTempPath()) "numera-gcp-startup-$attempt.$(if ($Target -eq 'windows_x86_64') {'ps1'} else {'sh'})"
if ($Target -eq 'windows_x86_64') {
    @"
`$ErrorActionPreference = 'Continue'
Start-Process -FilePath shutdown.exe -ArgumentList '/s','/t','17700','/c','Numera dead-man switch' -WindowStyle Hidden
New-Item -ItemType Directory -Force -Path 'C:\gha' | Out-Null
function Log-Step([string]`$m) {
    `$line = "[`$([DateTime]::UtcNow.ToString('o'))] `$m"
    Write-Output `$line
    Add-Content -LiteralPath 'C:\gha\bootstrap.log' -Value `$line -ErrorAction SilentlyContinue
}
Log-Step 'STEP 1: resize C:'
try {
    `$cMax = (Get-PartitionSupportedSize -DriveLetter C).SizeMax
    Resize-Partition -DriveLetter C -Size `$cMax -ErrorAction Stop
    Log-Step "C: resized to `$([math]::Round(`$cMax/1GB,1)) GB"
} catch { Log-Step "C: resize skipped: `$(`$_.Exception.Message)" }
Log-Step 'STEP 2: install Chocolatey + build tools'
Set-ExecutionPolicy Bypass -Scope Process -Force
[System.Net.ServicePointManager]::SecurityProtocol = [System.Net.ServicePointManager]::SecurityProtocol -bor 3072
Invoke-Expression ((New-Object System.Net.WebClient).DownloadString('https://community.chocolatey.org/install.ps1'))
`$env:PATH = "`$env:ALLUSERSPROFILE\chocolatey\bin;`$env:PATH"
choco install -y --no-progress pwsh git nodejs-lts python3 nasm 7zip make | Out-Null
Log-Step "STEP 2 done choco_exit=`$LASTEXITCODE"
Log-Step 'STEP 2b: bundle verified xz-5.8.5 into Git usr/bin'
`$xzZip = 'C:\gha\xz-5.8.5-windows.zip'
`$xzUrl = 'https://github.com/tukaani-project/xz/releases/download/v5.8.5/xz-5.8.5-windows.zip'
`$xzSha = 'af1b1e7a2fab7bece9ea8d3d65e8d944de572db079253ed0ce356fa95b2e4264'
try {
    & curl.exe -fsSL -o `$xzZip `$xzUrl
    if (`$LASTEXITCODE -ne 0) { throw "xz-5.8.5 download failed exit=`$LASTEXITCODE" }
    `$actualXzSha = (Get-FileHash -LiteralPath `$xzZip -Algorithm SHA256).Hash.ToLowerInvariant()
    if (`$actualXzSha -cne `$xzSha) { throw "xz-5.8.5 SHA-256 mismatch: `$actualXzSha" }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    `$gitUsrBin = 'C:\Program Files\Git\usr\bin'
    if (-not (Test-Path -LiteralPath `$gitUsrBin -PathType Container)) { throw "Missing `$gitUsrBin" }
    `$arch = [IO.Compression.ZipFile]::OpenRead(`$xzZip)
    try {
        foreach (`$name in @('bin_x86-64/xz.exe', 'bin_x86-64/liblzma.dll')) {
            `$entry = `$arch.GetEntry(`$name)
            if (-not `$entry) { throw "Missing `$name in xz-5.8.5-windows.zip" }
            `$dest = Join-Path `$gitUsrBin (Split-Path `$name -Leaf)
            [IO.Compression.ZipFileExtensions]::ExtractToFile(`$entry, `$dest, `$true)
        }
    } finally { `$arch.Dispose() }
    `$xzVer = (& 'C:\Program Files\Git\usr\bin\xz.exe' --version 2>&1 | Select-Object -First 1)
    Log-Step "STEP 2b done xz=`$xzVer"
} catch {
    Log-Step "STEP 2b ERROR: `$(`$_.Exception.Message)"
} finally {
    Remove-Item -LiteralPath `$xzZip -Force -ErrorAction SilentlyContinue
}
Log-Step 'STEP 3: install rustup'
[System.Environment]::SetEnvironmentVariable('CARGO_HOME','C:\rust\cargo','Machine')
[System.Environment]::SetEnvironmentVariable('RUSTUP_HOME','C:\rust\rustup','Machine')
`$env:CARGO_HOME = 'C:\rust\cargo'
`$env:RUSTUP_HOME = 'C:\rust\rustup'
& curl.exe -fsSL -o 'C:\gha\rustup-init.exe' 'https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe'
& 'C:\gha\rustup-init.exe' -y --default-toolchain none --profile minimal --no-modify-path
Remove-Item -LiteralPath 'C:\gha\rustup-init.exe' -Force -ErrorAction SilentlyContinue
`$machinePath = [System.Environment]::GetEnvironmentVariable('Path','Machine')
if (`$machinePath -notlike '*C:\rust\cargo\bin*') {
    `$machinePath = "`$machinePath;C:\rust\cargo\bin"
}
if (`$machinePath -notlike '*C:\Program Files\Git\usr\bin*') {
    `$machinePath = "`$machinePath;C:\Program Files\Git\usr\bin"
}
if (`$machinePath -notlike '*C:\Program Files\Git\mingw64\bin*') {
    `$machinePath = "`$machinePath;C:\Program Files\Git\mingw64\bin"
}
[System.Environment]::SetEnvironmentVariable('Path', `$machinePath, 'Machine')
& 'C:\Program Files\Git\cmd\git.exe' config --system core.longpaths true
Log-Step 'STEP 4: install VS2022 Build Tools'
& curl.exe -fsSL -o 'C:\gha\vs_buildtools.exe' 'https://aka.ms/vs/17/release/vs_buildtools.exe'
Start-Process -FilePath 'C:\gha\vs_buildtools.exe' -ArgumentList '--quiet','--wait','--norestart','--nocache','--add','Microsoft.VisualStudio.Workload.VCTools','--add','Microsoft.VisualStudio.Component.VC.Tools.x86.x64','--add','Microsoft.VisualStudio.Component.VC.ATLMFC','--add','Microsoft.VisualStudio.Component.Windows11SDK.26100','--includeRecommended' -Wait -NoNewWindow
Remove-Item -LiteralPath 'C:\gha\vs_buildtools.exe' -Force -ErrorAction SilentlyContinue
`$env:PATH = [System.Environment]::GetEnvironmentVariable('Path','Machine') + ';' + [System.Environment]::GetEnvironmentVariable('Path','User')
Log-Step 'STEP 5: download actions/runner'
& curl.exe -fsSL -o 'C:\gha\runner.zip' 'https://github.com/actions/runner/releases/download/$runnerTag/actions-runner-win-x64-$runnerVer.zip'
& tar.exe -xf 'C:\gha\runner.zip' -C 'C:\gha'
Remove-Item -LiteralPath 'C:\gha\runner.zip' -Force -ErrorAction SilentlyContinue
Log-Step 'STEP 6: fetch single-use JIT config'
`$metaTok = (Invoke-RestMethod -Headers @{ 'Metadata-Flavor' = 'Google' } -Uri 'http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token').access_token
`$objUrl = 'https://storage.googleapis.com/storage/v1/b/$bootstrapBucket/o/$jitObjectEnc'
`$jitOut = 'C:\gha\.jit.b64'
& curl.exe -fsSL -H "Authorization: Bearer `$metaTok" -o `$jitOut "`${objUrl}?alt=media"
`$fetchExit = `$LASTEXITCODE
try { Invoke-RestMethod -Method DELETE -Headers @{ Authorization = "Bearer `$metaTok" } -Uri `$objUrl | Out-Null } catch {}
`$metaTok = `$null
if (`$fetchExit -ne 0 -or -not (Test-Path -LiteralPath `$jitOut)) {
    Log-Step "FATAL: JIT fetch failed exit=`$fetchExit"
    shutdown.exe /s /t 15 /c 'Numera JIT fetch failed'
    exit 1
}
`$jitArg = ([System.IO.File]::ReadAllText(`$jitOut)).Trim()
Remove-Item -LiteralPath `$jitOut -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path 'C:\gha\home\AppData\Local','C:\gha\home\AppData\Roaming','C:\gha\tmp' | Out-Null
`$env:USERPROFILE = 'C:\gha\home'
`$env:HOME = 'C:\gha\home'
`$env:LOCALAPPDATA = 'C:\gha\home\AppData\Local'
`$env:APPDATA = 'C:\gha\home\AppData\Roaming'
`$env:TEMP = 'C:\gha\tmp'
`$env:TMP = 'C:\gha\tmp'
Log-Step "STEP 7: launch Runner.Listener len=`$(`$jitArg.Length)"
& 'C:\gha\bin\Runner.Listener.exe' run --jitconfig `$jitArg
`$runExit = `$LASTEXITCODE
`$jitArg = `$null
Log-Step "STEP 8: Runner exited code=`$runExit"
shutdown.exe /s /t 15 /c 'Numera job completed'
"@ | Set-Content -LiteralPath $startupPath -Encoding utf8NoBOM
} else {
    @"
#!/usr/bin/env bash
set -euo pipefail
(sleep 17700; shutdown -h now 'Numera dead-man switch') &
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends ca-certificates curl git jq xz-utils zstd unzip build-essential python3 python3-pip nodejs apt-transport-https software-properties-common sudo
source /etc/os-release
curl -sSL -o /tmp/packages-microsoft-prod.deb "https://packages.microsoft.com/config/ubuntu/`${VERSION_ID}/packages-microsoft-prod.deb"
dpkg -i /tmp/packages-microsoft-prod.deb && rm -f /tmp/packages-microsoft-prod.deb
apt-get update
apt-get install -y --no-install-recommends powershell
id -u runner >/dev/null 2>&1 || useradd -m -s /bin/bash runner
printf 'runner ALL=(ALL) NOPASSWD:ALL\n' > /etc/sudoers.d/runner
chmod 0440 /etc/sudoers.d/runner
sudo -u runner -H bash -lc 'curl -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none --profile minimal'
mkdir -p /opt/gha && cd /opt/gha
curl -sSL -o runner.tgz 'https://github.com/actions/runner/releases/download/$runnerTag/actions-runner-linux-x64-$runnerVer.tar.gz'
tar xzf runner.tgz && rm -f runner.tgz
chown -R runner:runner /opt/gha
TOKEN="`$(curl -fsS -H 'Metadata-Flavor: Google' 'http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token' | python3 -c 'import json,sys; print(json.load(sys.stdin)["access_token"])')"
OBJ_URL='https://storage.googleapis.com/storage/v1/b/$bootstrapBucket/o/$jitObjectEnc'
JIT_B64="`$(curl -fsS -H "Authorization: Bearer `$TOKEN" "`${OBJ_URL}?alt=media")"
curl -fsS -X DELETE -H "Authorization: Bearer `$TOKEN" "`$OBJ_URL" || true
unset TOKEN
printf '%s' "`$JIT_B64" > /opt/gha/.jit.b64
chown runner:runner /opt/gha/.jit.b64
chmod 0600 /opt/gha/.jit.b64
unset JIT_B64
sudo -u runner -H env HOME=/home/runner PATH="/home/runner/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin" bash -lc 'set +x; cd /opt/gha; JIT="`$(cat .jit.b64)"; rm -f .jit.b64; ./run.sh --jitconfig "`$JIT"' || true
shutdown -h now 'Numera job completed'
"@ | Set-Content -LiteralPath $startupPath -Encoding utf8NoBOM
}

$vmCreated = $false
$wfConclusion = 'unknown'
$deleteOk = $false
try {
    $metaKey = if ($Target -eq 'windows_x86_64') { 'windows-startup-script-ps1' } else { 'startup-script' }
    Log-Info "Creating disposable Spot VM $vmName in $($winner.zone) (instanceTerminationAction=DELETE, terminationTime=$termTime)..."
    gcloud compute instances create $vmName `
        --project=$Project `
        --zone=$($winner.zone) `
        --machine-type=$($winner.machine_type) `
        --provisioning-model=SPOT `
        --instance-termination-action=DELETE `
        --max-run-duration="${MaxWallSeconds}s" `
        --no-restart-on-failure `
        --maintenance-policy=TERMINATE `
        --no-deletion-protection `
        --boot-disk-size="${DiskGb}GB" `
        --boot-disk-type=$DiskType `
        --boot-disk-auto-delete `
        --image-family=$imageFamily `
        --image-project=$imageProject `
        --network-tier=STANDARD `
        --service-account=$workerSa `
        --scopes="https://www.googleapis.com/auth/devstorage.read_write,https://www.googleapis.com/auth/logging.write" `
        --tags=numera-spot-worker `
        --labels=$labels `
        --metadata="enable-oslogin=FALSE" `
        --metadata-from-file="${metaKey}=${startupPath}" `
        --quiet | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "gcloud compute instances create failed with exit code $LASTEXITCODE"
    }
    $vmCreated = $true
    Remove-Item -LiteralPath $startupPath -Force -ErrorAction SilentlyContinue

    # Dispatch workflow targeting this exact single-use JIT runner label
    $beforeIds = @((gh api "repos/$Repo/actions/workflows/$WorkflowFile/runs?event=workflow_dispatch&per_page=15" | ConvertFrom-Json).workflow_runs | ForEach-Object { [string]$_.id })
    $inputsObj = $WorkflowInputsJson | ConvertFrom-Json -AsHashtable
    $inputsObj['runner'] = $RunnerLabel
    $dispatchBody = @{ ref = 'main'; inputs = $inputsObj } | ConvertTo-Json -Depth 6 -Compress
    $null = $dispatchBody | gh api --method POST "repos/$Repo/actions/workflows/$WorkflowFile/dispatches" --input -
    $runId = $null
    for ($i = 0; $i -lt 15 -and -not $runId; $i++) {
        Start-Sleep -Seconds 4
        $runs = (gh api "repos/$Repo/actions/workflows/$WorkflowFile/runs?event=workflow_dispatch&per_page=15" | ConvertFrom-Json).workflow_runs
        $match = $runs | Where-Object { ([string]$_.id) -notin $beforeIds } | Sort-Object { [long]$_.id } -Descending | Select-Object -First 1
        if ($match) { $runId = [string]$match.id }
    }
    if (-not $runId) { throw "Could not locate newly dispatched workflow run for $WorkflowFile" }
    Log-Info "Dispatched workflow $WorkflowFile run_id=$runId targeting label=$RunnerLabel"

    $deadline = [DateTimeOffset]::UtcNow.AddSeconds($MaxWallSeconds)
    while ([DateTimeOffset]::UtcNow -lt $deadline) {
        $runInfo = gh api "repos/$Repo/actions/runs/$runId" --jq '{status:.status, conclusion:.conclusion}' | ConvertFrom-Json
        if ($runInfo.status -eq 'completed') {
            $wfConclusion = $runInfo.conclusion
            Log-Info "Workflow run $runId completed with conclusion=$wfConclusion"
            break
        }
        $vmState = (gcloud compute instances describe $vmName --project=$Project --zone=$($winner.zone) --format="value(status)" 2>$null)
        if ($LASTEXITCODE -ne 0 -or $vmState -in @('TERMINATED', 'STOPPED', 'STOPPING', 'SUSPENDED')) {
            Log-Err "Spot VM $vmName is no longer running (status=$vmState) while workflow run $runId is $($runInfo.status). Cancelling run and aborting wait."
            try { gh run cancel $runId 2>$null | Out-Null } catch {}
            $wfConclusion = 'vm_terminated'
            break
        }
        Start-Sleep -Seconds 25
    }
} finally {
    if (Test-Path -LiteralPath $startupPath) { Remove-Item -LiteralPath $startupPath -Force -ErrorAction SilentlyContinue }
    try {
        $cleanTok = (gcloud auth print-access-token).Trim()
        Invoke-RestMethod -Method DELETE -Uri "https://storage.googleapis.com/storage/v1/b/$bootstrapBucket/o/$jitObjectEnc" -Headers @{ Authorization = "Bearer $cleanTok" } -TimeoutSec 15 | Out-Null
    } catch {}
    Log-Info "Teardown: deleting GitHub runner id=$runnerId and GCP VM $vmName..."
    try { gh api --method DELETE "repos/$Repo/actions/runners/$runnerId" 2>$null | Out-Null } catch {}
    if ($vmCreated) {
        gcloud compute instances delete $vmName --project=$Project --zone=$($winner.zone) --quiet 2>$null | Out-Null
    }
    $check = gcloud compute instances describe $vmName --project=$Project --zone=$($winner.zone) 2>&1
    $deleteOk = ($LASTEXITCODE -ne 0)
    $receipt = [ordered]@{
        attempt = $attempt
        vm_name = $vmName
        zone = $winner.zone
        machine_type = $winner.machine_type
        hourly_usd = $winner.all_in_hourly_usd
        termination_time_utc = $termTime
        workflow_conclusion = $wfConclusion
        vm_deleted_verified = $deleteOk
        closed_at_utc = [DateTimeOffset]::UtcNow.ToString('o')
    }
    if ($ReceiptPath) {
        $receipt | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $ReceiptPath -Encoding utf8NoBOM
    }
    Log-Info "Receipt: $($receipt | ConvertTo-Json -Compress)"
}
if (-not $deleteOk) { Log-Err 'CLEANUP_PENDING: VM absence could not be verified!'; exit 5 }
if ($wfConclusion -ne 'success') { exit 1 }
