#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
./verify-key.sh
sudo install -Dm644 prosto-player.asc /etc/apt/keyrings/prosto-player.asc
sudo install -Dm644 prosto-player.sources /etc/apt/sources.list.d/prosto-player.sources
sudo apt-get update
sudo apt-get install --no-install-recommends prosto-player
