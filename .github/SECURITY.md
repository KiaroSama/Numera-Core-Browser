# Security policy

## Report a vulnerability

Email [the maintainer](mailto:Kiaro.Sama.Dev@gmail.com). Do not open a public issue for an unpatched vulnerability. Include the affected version or commit, operating system, expected and actual behavior, and a minimal example using synthetic data.

Do not send passwords, tokens, proxy credentials, private keys, browser profiles, or unredacted logs. We redact secret values before including evidence in any shared report, issue, or advisory. If a real credential was exposed, revoke or rotate it at the issuer before sharing further evidence.

## Supported scope

This policy covers first-party Numera Core Browser code on `main` and the latest supported release for Windows x64 and Linux x64. In-scope surfaces include the CLI, NCB-2 IPC, profile isolation, engine integration, and the project's distribution and update code. Report flaws in unmodified upstream browser code to the relevant Chromium or Mozilla security team. Report failures in our patches, integration, or update handling here.

## Verify release files

Download release files and verification metadata from the official GitHub Releases page. Verify the signature on `SHA256SUMS` against the project's trusted release key before checking the package hash. On Windows, also verify the Authenticode signature and timestamp and compare the signer certificate with the published fingerprint. Use the verification instructions for the release; do not run or install a file if a signature, signer, or checksum is missing or does not match.
