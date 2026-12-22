#!/bin/sh
# Builds veron and the page that lobbies hand to browsers, which are always of
# the same version. Veron reads the page when a lobby opens, so build before that.
set -eu
cd "$(dirname "$0")/.."
(
    cd web
    bun install --frozen-lockfile
    bun run sync
    bun run build
)
cargo build --release
