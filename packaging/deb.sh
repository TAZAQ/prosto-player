#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
desktop-file-validate packaging/prosto-player.desktop
cargo build --locked --release

version=$(cargo pkgid --locked | sed 's/.*[#@]//')
arch=$(dpkg --print-architecture)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

install -Dm755 "${CARGO_TARGET_DIR:-target}/release/prosto-player" "$stage/usr/bin/prosto-player"
install -Dm644 packaging/prosto-player.desktop "$stage/usr/share/applications/prosto-player.desktop"
install -Dm644 assets/icon.png "$stage/usr/share/icons/hicolor/256x256/apps/prosto-player.png"
install -Dm644 LICENSE "$stage/usr/share/doc/prosto-player/copyright"
mkdir -p "$stage/DEBIAN" dist
cat > "$stage/DEBIAN/control" <<CONTROL
Package: prosto-player
Version: $version
Architecture: $arch
Section: video
Priority: optional
Maintainer: Prosto Player <prosto-player@localhost>
Depends: libmpv2, libgtk-3-0t64 | libgtk-3-0, libgl1, libegl1, libxkbcommon-x11-0, libc6 (>= 2.35), libgcc-s1
Installed-Size: $(du -sk "$stage/usr" | cut -f1)
Description: Lightweight local audio and video player based on libmpv
CONTROL
chmod 755 "$stage"
dpkg-deb --root-owner-group --build "$stage" "dist/prosto-player_${version}_${arch}.deb"
