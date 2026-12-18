#!/bin/bash
set -euo pipefail

tag=$1
expected=$2
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]
[[ "$expected" =~ ^[0-9a-f]{64}$ ]]
version=${tag#v}
deb=prosto-player_${version}_amd64.deb

# The signing job receives the manifest digest from the build that created the release.
(
    cd downloads
    echo "$expected  SHA256SUMS" | sha256sum --check
    sha256sum prosto-player* | cmp - SHA256SUMS
    test "$(dpkg-deb -f "$deb" Package)" = prosto-player
    test "$(dpkg-deb -f "$deb" Architecture)" = amd64
    test "$(dpkg-deb -f "$deb" Version)" = "$version"
)

packaging/apt/verify-key.sh "$tag"

mkdir site site/ru
cp packaging/apt/{prosto-player.asc,prosto-player.asc.sig,prosto-player.sources} downloads/SHA256SUMS site/
cp assets/icon.png website/{style.css,sitemap.xml,player.jpg,*.webp} site/
cp website/ru/{player.jpg,*.webp} site/ru/
for page in index.html ru/index.html; do
    sed "s/@VERSION@/$version/g" "website/$page" > "site/$page"
done
cd site
dist=dists/stable
index=$dist/main/binary-amd64
mkdir -p "$index" pool/main/p/prosto-player
cp "../downloads/$deb" pool/main/p/prosto-player/
apt-ftparchive packages pool > "$index/Packages"
gzip -n -c "$index/Packages" > "$index/Packages.gz"
apt-ftparchive \
    -o APT::FTPArchive::Release::Origin="Prosto Player" \
    -o APT::FTPArchive::Release::Label="Prosto Player" \
    -o APT::FTPArchive::Release::Suite=stable \
    -o APT::FTPArchive::Release::Codename=stable \
    -o APT::FTPArchive::Release::Architectures=amd64 \
    -o APT::FTPArchive::Release::Components=main \
    release "$dist" > Release
mv Release "$dist/"
