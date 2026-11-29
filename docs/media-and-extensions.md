# Media, fonts, and extensions

## Media support

Source-built Chromium and Firefox can support AV1, VP9, Opus, Vorbis, and FLAC. Codec availability depends on the build, container, platform, and playback path. Test the actual package with a sample file. Browser capability queries are useful hints, but they do not prove playback or hardware decoding. Report each codec as supported, unavailable, or unverified based on that evidence.

Numera Core Browser does not bundle or redistribute H.264/AVC, AAC, HEVC, or the Widevine CDM without explicit license rights. An engine or system decoder found at runtime does not grant redistribution rights. Report detected support separately from what a package ships. Do not infer DRM support from successful playback of unencrypted media.

## System fonts

Use fonts installed on the host. Do not redistribute commercial fonts or assume they are present. If a preferred font is missing, use the system fallback and report the substitution when it affects a test. For Persian and other right-to-left text, prefer Vazirmatn when available. Check shaping, combining marks, and mixed-direction text with real samples; font selection alone does not establish correct rendering.

## Extensions

Chromium accepts supported unpacked extensions and CRX3 packages. Firefox uses XPI packages. Use a trusted source and record the extension ID, version, source, and expected SHA-256. Verify package bytes before installation. For unpacked extensions, verify the approved file inventory and its hashes. A checksum proves a byte match, not publisher identity or permission to distribute. Keep the engine's signature and permission checks in place.

Remove an extension by its recorded ID from the owning profile. Do not remove another profile's files or silently convert between formats. If the build does not support the requested format or cannot verify the necessary provenance, stop before changing the profile. Return `UnsupportedCapability` for unsupported formats.
