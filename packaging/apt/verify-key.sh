#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# Trust just the maintainer's pinned Git key, not every key on the GitHub account.
maintainer=52DBBE5FA377F91248EECD0627C4701B86DD4098
export GNUPGHOME
GNUPGHOME=$(mktemp -d)
trap 'rm -rf "$GNUPGHOME"' EXIT
curl -fsSL https://github.com/TAZAQ.gpg | gpg --batch --quiet --import
gpg --export "$maintainer" > "$GNUPGHOME/maintainer.gpg"
gpgv --keyring "$GNUPGHOME/maintainer.gpg" prosto-player.asc.sig prosto-player.asc
if [ "$#" -gt 0 ]; then
    git verify-tag --raw "$1" 2>&1 | grep -F "[GNUPG:] VALIDSIG $maintainer "
fi
