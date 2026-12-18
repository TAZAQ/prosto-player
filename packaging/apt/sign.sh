#!/bin/bash
set -euo pipefail
export GNUPGHOME
GNUPGHOME=$(mktemp -d)
trap 'gpgconf --kill gpg-agent; rm -rf "$GNUPGHOME"' EXIT
printf '%s' "${APT_SIGNING_SUBKEY:?}" | base64 --decode | gpg --batch --import
unset APT_SIGNING_SUBKEY

cd site
key=$(gpg --batch --show-keys --with-colons prosto-player.asc | awk -F: '$1=="fpr" && !key {key=$10} END {print key}')
test -n "$key"
sign=(gpg --batch --local-user "$key" --digest-algo SHA256)
if [ -f ../downloads/SHA256SUMS.asc ]; then
    cp ../downloads/SHA256SUMS.asc .
else
    "${sign[@]}" --armor --detach-sign SHA256SUMS
fi
cd dists/stable
"${sign[@]}" --clearsign --output InRelease Release
"${sign[@]}" --armor --detach-sign --output Release.gpg Release
