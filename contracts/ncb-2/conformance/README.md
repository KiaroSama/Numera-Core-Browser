# NCB-2 conformance bundle

[`bundle.json`](bundle.json) pins the schemas, positive and negative wire fixtures, and theme tokens for `numera.core` wire major 2, schema revision 1. The client compatibility value `2.1` means wire major 2 and schema revision 1.

Each file digest covers its exact UTF-8 bytes, including line endings. The bundle digest is SHA-256 over `path:sha256\n` lines sorted by repository-relative path. These checksums detect drift against a trusted checkout. They do not authenticate the checkout or authorize a package.

Run `cargo run --locked -p xtask -- conformance-bundle` to verify the checked-in bundle. After an intentional contract change, run the same command with `--write`, review the file list and digests, then run `cargo run --locked -p xtask -- contracts-check`.
