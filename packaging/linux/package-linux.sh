#!/usr/bin/env bash
set -euo pipefail

repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd -P)
bin_dir="$repo/bin"
out_dir="$repo/build-work/linux-packaging"
version=0.3.0
arch=x86_64
while (( $# )); do
    if (( $# < 2 )); then printf 'Missing value for %s\n' "$1" >&2; exit 2; fi
    case "$1" in
        --bin-dir) bin_dir=$2 ;;
        --out-dir) out_dir=$2 ;;
        --version) version=$2 ;;
        --arch) arch=$2 ;;
        *) printf 'Unknown argument: %s\n' "$1" >&2; exit 2 ;;
    esac
    shift 2
done
if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    printf 'Expected a numeric major.minor.patch version.\n' >&2
    exit 2
fi
case "$arch" in
    x86_64) deb_arch=amd64 ;;
    aarch64) deb_arch=arm64 ;;
    *) printf 'Expected --arch x86_64 or aarch64.
' >&2; exit 2 ;;
esac
headless=(numera-core numera-core-daemon numera-core-engine-host)
for binary in "${headless[@]}" numera-core-gui; do
    if [[ ! -f "$bin_dir/$binary" || ! -x "$bin_dir/$binary" ]]; then
        printf 'Missing executable: %s\n' "$bin_dir/$binary" >&2
        exit 1
    fi
done
mkdir -p -- "$out_dir"
out_dir=$(cd -- "$out_dir" && pwd -P)
# Build privately, then move the completed outputs into the caller's directory.
work=$(mktemp -d -- "$out_dir/.numera-package.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
assets="$repo/assets/branding"
mkdir -- "$work/cli" "$work/results"
for binary in "${headless[@]}"; do install -m 0755 -- "$bin_dir/$binary" "$work/cli/"; done
install -m 0644 -- "$repo/LICENSE" "$repo/THIRD_PARTY_NOTICES" "$work/cli/"
cli="numera-core-cli-linux-${arch}.tar.gz"
tar -czf "$work/results/$cli" -C "$work/cli" -- "${headless[@]}" LICENSE THIRD_PARTY_NOTICES
artifacts=("$cli")

install_desktop_tree() {
    local dest=$1 size binary
    for binary in "${headless[@]}" numera-core-gui; do
        install -Dm 0755 -- "$bin_dir/$binary" "$dest/usr/bin/$binary"
    done
    install -Dm 0644 -- "$repo/packaging/linux/numera-core.desktop" "$dest/usr/share/applications/numera-core.desktop"
    for size in 256 512; do
        install -Dm 0644 -- "$assets/numera-core-$size.png" "$dest/usr/share/icons/hicolor/${size}x${size}/apps/numera-core.png"
    done
    install -Dm 0644 -- "$assets/logo.svg" "$dest/usr/share/icons/hicolor/scalable/apps/numera-core.svg"
    install -Dm 0644 -- "$repo/LICENSE" "$dest/usr/share/doc/numera-core/LICENSE"
    install -Dm 0644 -- "$repo/THIRD_PARTY_NOTICES" "$dest/usr/share/doc/numera-core/THIRD_PARTY_NOTICES"
}

deb_status=tool_unavailable
if command -v dpkg-deb >/dev/null; then
    deb="$work/deb"
    install_desktop_tree "$deb"
    mkdir -p -- "$deb/DEBIAN"
    printf 'Package: numera-core\nVersion: %s\nArchitecture: %s\nMaintainer: Numera Core Browser maintainers\nSection: web\nPriority: optional\nDescription: Numera Core Browser control plane and desktop launcher\n' "$version" "$deb_arch" > "$deb/DEBIAN/control"
    deb_name="numera-core_${version}_${deb_arch}.deb"
    dpkg-deb --root-owner-group --build "$deb" "$work/results/$deb_name"
    artifacts+=("$deb_name")
    deb_status=built
fi

appimage_status=tool_unavailable
if command -v appimagetool >/dev/null; then
    appdir="$work/NumeraCoreBrowser.AppDir"
    install_desktop_tree "$appdir"
    ln -s -- usr/share/applications/numera-core.desktop "$appdir/numera-core.desktop"
    ln -s -- usr/share/icons/hicolor/256x256/apps/numera-core.png "$appdir/numera-core.png"
    ln -s -- numera-core.png "$appdir/.DirIcon"
    printf '%s\n' '#!/usr/bin/env bash' 'set -euo pipefail' 'here=$(cd -- "$(dirname -- "$0")" && pwd -P)' 'export PATH="$here/usr/bin:$PATH"' 'exec "$here/usr/bin/numera-core-gui" "$@"' > "$appdir/AppRun"
    chmod 0755 -- "$appdir/AppRun"
    appimage="NumeraCoreBrowser-${version}-${arch}.AppImage"
    ARCH="$arch" appimagetool "$appdir" "$work/results/$appimage"
    artifacts+=("$appimage")
    appimage_status=built
fi

(
    cd -- "$work/results"
    sha256sum -- "${artifacts[@]}" > sha256sums.txt
    printf '{\n  "version": "%s",\n  "platform": "linux_%s",\n  "signed": false,\n  "deb": "%s",\n  "appimage": "%s",\n  "artifacts": [' "$version" "$arch" "$deb_status" "$appimage_status"
    separator=''
    for artifact in "${artifacts[@]}"; do
        printf '%s"%s"' "$separator" "$artifact"
        separator=', '
    done
    printf ']\n}\n'
) > "$work/results/package-manifest.json"
for artifact in "${artifacts[@]}" sha256sums.txt package-manifest.json; do
    mv -fT -- "$work/results/$artifact" "$out_dir/$artifact"
done
printf 'Unsigned Linux artifacts: %s\n' "$out_dir"
