#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Ensure bind mounts are writable by the container `repeater` user (often uid != host).
mkdir -p docs artifacts
chmod a+rwx docs artifacts
docker compose build
docker compose run --rm sim all
