# Verify a signed release

GitHub Actions signs releases in the protected `numera-signing` deployment environment. The environment allows `main` and `v*` tags only. The signing job uses a dedicated, self-signed RSA-3072 Code Signing certificate. It is not issued by a commercial public CA.

- Subject: `CN=KiaroSama, OU=Numera Core Browser`
- Certificate SHA-1 thumbprint: `D0D3BB48576544064D44E1175106027BCF29875A`
- Certificate SHA-256: `BECB495C2F1C857E1359F8006BE0787E07BFF47AA7426C16EF75454297391838`
- Public key and validity dates: [publisher.json](signing/publisher.json)

The release workflow signs the Windows x64 and Windows arm64 executables and MSI installers with Authenticode and DigiCert RFC 3161 timestamps. The Windows MSI and ZIP packages and the Linux x64 and Linux arm64 DEB packages and CLI tarballs all have detached CMS signatures and checksums.

## 1. Pin the publisher and verify checksums and CMS signatures

Run the blocks in order in the same PowerShell 7 session, starting from an independently trusted checkout. Use that checkout's `publisher.json` as the pin. A copy downloaded alongside the binaries does not establish who signed them. Put the downloads in a separate, empty directory and set `$releaseDir` to its path. Download `publisher.cer`, `sha256sums.txt`, `sha256sums.txt.sig`, and each package with its matching `.sig` (for example, `example.zip.sig`). Stop if a check fails. Do not install or run a package until all applicable checks pass.

```powershell
$ErrorActionPreference = 'Stop'
$releaseDir = (Resolve-Path -LiteralPath './release-files').Path
$pin = Get-Content -Raw -LiteralPath './docs/signing/publisher.json' | ConvertFrom-Json
$certPath = Join-Path $releaseDir 'publisher.cer'
$cert = [Security.Cryptography.X509Certificates.X509Certificate2]::new($certPath)
$certSha256 = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($cert.RawData))
if ($cert.Thumbprint -cne $pin.certificate_thumbprint -or $certSha256 -cne $pin.certificate_sha256) {
    throw 'Publisher certificate does not match the tracked pins.'
}
$rsa = [Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPublicKey($cert)
if ($null -eq $rsa) { throw 'Publisher certificate has no RSA public key.' }
try {
    $pinnedSpki = $pin.public_key_pem -replace '-----BEGIN PUBLIC KEY-----|-----END PUBLIC KEY-----|\s', ''
    if ($rsa.KeySize -ne $pin.key_bits -or [Convert]::ToBase64String($rsa.ExportSubjectPublicKeyInfo()) -cne $pinnedSpki) {
        throw 'Publisher public key does not match the tracked pin.'
    }
} finally {
    $rsa.Dispose()
}

Add-Type -AssemblyName System.Security.Cryptography.Pkcs
function Confirm-ReleaseCms([string] $File) {
    $content = [Security.Cryptography.Pkcs.ContentInfo]::new([IO.File]::ReadAllBytes($File))
    $cms = [Security.Cryptography.Pkcs.SignedCms]::new($content, $true)
    $cms.Decode([IO.File]::ReadAllBytes("$File.sig"))
    $cms.CheckSignature($true)
    if ($cms.SignerInfos.Count -ne 1) { throw "Expected one CMS signer: $File" }
    $signer = $cms.SignerInfos[0]
    if ($null -eq $signer.Certificate -or
        [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($signer.Certificate.RawData)) -cne $pin.certificate_sha256 -or
        $signer.DigestAlgorithm.Value -cne '2.16.840.1.101.3.4.2.1') {
        throw "Unexpected CMS signer or digest algorithm: $File"
    }
}

$checksums = Join-Path $releaseDir 'sha256sums.txt'
Confirm-ReleaseCms $checksums
$expected = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($line in Get-Content -LiteralPath $checksums -Encoding utf8) {
    if ($line -cnotmatch '^([0-9a-f]{64})  ([A-Za-z0-9][A-Za-z0-9._-]*)$') {
        throw 'Invalid checksum entry.'
    }
    $expected.Add($Matches[2], $Matches[1])
}

# Match the published release version and Windows architecture (x64 or arm64).
# For Linux, replace $assets with the exact DEB and tarball filenames.
$version = '0.9.2'
$arch = 'x64'
$zipName = "numera-core-$version-windows-$arch-portable.zip"
$msiName = "numera-core-$version-windows-$arch.msi"
$cliName = "Numera-Browser-core-cli-$version-windows-$arch.exe"
$assets = @($zipName, $msiName, $cliName)
foreach ($name in $assets) {
    if (-not $expected.ContainsKey($name)) { throw "Missing checksum: $name" }
    $file = Join-Path $releaseDir $name
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant() -cne $expected[$name]) {
        throw "SHA-256 mismatch: $name"
    }
    Confirm-ReleaseCms $file
}
```

`CheckSignature($true)` verifies the CMS signature without trusting the self-signed certificate as a root. The explicit certificate and public-key pins identify the publisher. A checksum by itself only checks the bytes against the checksum list.

## 2. Verify Windows Authenticode and timestamp

For Windows x64 or Windows arm64, verify the two executables inside the signed portable ZIP plus the MSI (which also bundles signed `uninstall.exe`) for the same architecture. In a disposable Windows VM, run the following from an elevated PowerShell 7 session with Windows SDK SignTool on `PATH`. Run section 1 in that session first. The block temporarily trusts only the already pinned certificate and removes the entry in `finally`. If cleanup fails, discard the VM. Do not install this certificate into the root store on a daily-use machine.

```powershell
if ($zipName -cnotin $assets -or $msiName -cnotin $assets) {
    throw 'Verify both the ZIP and MSI in section 1 first.'
}
$zip = Join-Path $releaseDir $zipName
$msi = Join-Path $releaseDir $msiName
$expanded = Join-Path $releaseDir ('verified-windows-' + [Guid]::NewGuid().ToString('N'))
Expand-Archive -LiteralPath $zip -DestinationPath $expanded
$signTool = (Get-Command signtool.exe -CommandType Application -ErrorAction Stop).Source
$trustPath = "Cert:\LocalMachine\Root\$($cert.Thumbprint)"
if (Test-Path -LiteralPath $trustPath) { throw 'Use a VM with no existing publisher trust entry.' }
$exeNames = @('Numera core Browser.exe', 'Numera-Browser-core-cli.exe')
$windowsFiles = @($exeNames | ForEach-Object { Join-Path $expanded $_ }) + @($msi)
try {
    Import-Certificate -FilePath $certPath -CertStoreLocation 'Cert:\LocalMachine\Root' | Out-Null
    foreach ($file in $windowsFiles) {
        $signature = Get-AuthenticodeSignature -LiteralPath $file
        if ($signature.Status -ne 'Valid' -or
            $null -eq $signature.SignerCertificate -or
            [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($signature.SignerCertificate.RawData)) -cne $pin.certificate_sha256 -or
            $null -eq $signature.TimeStamperCertificate -or
            $signature.TimeStamperCertificate.Subject -notmatch 'DigiCert') {
            throw "Invalid Authenticode signature, publisher, or DigiCert timestamp: $file"
        }
        & $signTool verify /pa /tw /v $file
        if ($LASTEXITCODE -ne 0) { throw "SignTool verification failed: $file" }
    }
} finally {
    if (Test-Path -LiteralPath $trustPath) { Remove-Item -LiteralPath $trustPath -ErrorAction Stop }
}
```

The workflow requests an RFC 3161 SHA-256 timestamp from `http://timestamp.digicert.com`. The DigiCert timestamp identifies the timestamp authority. It does not make the publisher certificate a DigiCert-issued certificate.

## 3. Verify GitHub build provenance

Run the GitHub CLI check on each downloaded release asset. For the Windows executables, verify provenance on the ZIP that contains them and use Authenticode on the extracted files. The workflow does not attest detached `.sig` files.

```powershell
foreach ($name in $assets) {
    $file = Join-Path $releaseDir $name
    gh attestation verify $file --repo KiaroSama/Numera-Core-Browser
    if ($LASTEXITCODE -ne 0) { throw "GitHub provenance verification failed: $name" }
}
```

An attestation ties the downloaded bytes to the GitHub build. It does not verify the publisher's Authenticode or CMS signatures. Release signatures and attestations do not authorize updates under TUF.

## TUF v1.0.37 update metadata verification

Use [docs/signing/tuf-root.json](signing/tuf-root.json) from an independently trusted checkout as the public trust root. Do not use the downloaded `tuf-root.json` as the pin. The four roles use distinct Ed25519 keys. The release workflow gets the private role keys only from secrets in the protected GitHub `numera-signing` environment. No private role keys belong in Git.

| Role | Public key ID |
| --- | --- |
| `root` | `26dea6f4cbe591ab798fd5373e5ab6ecc09b83990f3b576ce78307b3e167912e` |
| `targets` | `45464587ee336757f13dd36717f310335d1a1687363971cc4accd140d0c3e620` |
| `snapshot` | `8a4d904fc257ec9a46cb108e4673335fcd7d7b380d9e6b51889e0608b32f80d1` |
| `timestamp` | `cf69c17a974b01997f6e81bcc8e8e4b9aad046a31e7db373a43e40923efc138f` |

Run this PowerShell 7 block from the trusted checkout root in a GitHub Actions job with `gh`, a `GH_TOKEN` with read access to the release, and the pinned Rust toolchain. Set `$tag` to a published release that includes TUF metadata. The download goes into a new directory outside the checkout and includes all four metadata files (`tuf-root.json`, `tuf-targets.json`, `tuf-snapshot.json`, and `tuf-timestamp.json`) along with the release artifacts. Run the verifier from the checkout, not the download directory.

```powershell
$ErrorActionPreference = 'Stop'
$tag = 'v0.9.2'
$bundleDir = Join-Path ([IO.Path]::GetTempPath()) ('numera-tuf-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $bundleDir | Out-Null
gh release download $tag --repo KiaroSama/Numera-Core-Browser --dir $bundleDir
if ($LASTEXITCODE -ne 0) { throw "Release download failed: $tag" }

cargo run --locked -p xtask -- tuf-verify --root-metadata docs/signing/tuf-root.json --metadata-dir $bundleDir --artifacts-dir $bundleDir
if ($LASTEXITCODE -ne 0) { throw "TUF verification failed: $tag" }
```

`tuf-verify` needs no private keys. It uses canonical JSON to check the Ed25519 signatures in the trust chain, checks expiration dates for `tuf-targets.json`, `tuf-snapshot.json`, and `tuf-timestamp.json`, and verifies each listed artifact's exact byte length and SHA-256 digest. Its in-memory tests exercise rejection of bad signatures, digest mismatches, and metadata below the trusted version floor. They do not compare this download with a previously verified release. Stop if any check fails.

The release metadata started at version `1` for `v0.2.0`, moved to `2` for `v0.3.0`, moved to `3` for `v0.4.0`, moved to `4` for `v0.5.0`, moved to `5` for `v0.6.0`, moved to `6` for `v0.6.1`, moved to `7` for `v0.7.0`, moved to `8` for `v0.8.0`, moved to `9` for `v0.8.1`, version `10` for `v0.9.0`, version `11` for `v0.9.1`, and increments monotonically to version `12` for `v0.9.2`. Later releases must continue increasing the metadata versions monotonically.
