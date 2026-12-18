#!/bin/bash
# Exercise the generated repository with isolated APT state, without installing anything.
set -euo pipefail

url=$1
version=$2
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GNUPGHOME=$tmp APT_CONFIG=$tmp/apt.conf
cp packaging/apt/prosto-player.asc "$tmp/"
sed -e "s|^URIs: .*|URIs: $url|" -e "s|/etc/apt/keyrings/|$tmp/|" \
    packaging/apt/prosto-player.sources > "$tmp/prosto-player.sources"
cd "$tmp"
gpg --batch --dearmor prosto-player.asc
for file in SHA256SUMS SHA256SUMS.asc dists/stable/Release dists/stable/Release.gpg; do
    curl -fsSL "$url/$file" -o "${file##*/}"
done
gpgv --keyring "$tmp/prosto-player.asc.gpg" SHA256SUMS.asc SHA256SUMS
gpgv --keyring "$tmp/prosto-player.asc.gpg" Release.gpg Release

mkdir -p lists/partial archives/partial empty
cat > apt.conf <<CONFIG
Dir::Etc::parts "$tmp/empty";
Dir::Etc::main "/dev/null";
Dir::Etc::sourcelist "$tmp/prosto-player.sources";
Dir::Etc::sourceparts "$tmp/empty";
Dir::State::lists "$tmp/lists";
Dir::Cache "$tmp";
Dir::Cache::archives "$tmp/archives";
Acquire::Languages "none";
APT::Update::Error-Mode "any";
CONFIG
apt-get update
apt-cache policy prosto-player
apt-get download "prosto-player=$version"
sha256sum --check --ignore-missing SHA256SUMS
