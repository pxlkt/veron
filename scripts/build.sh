#!/bin/sh
# Builds veron and the page that lobbies hand to browsers, which are always of
# the same version. Veron reads the page when a lobby opens, so build before that.
set -eu
cd "$(dirname "$0")/.."
# Where scripts/deps.sh has put them, for a shell that was open before.
PATH=$PATH:$HOME/.cargo/bin:$HOME/.bun/bin
(
    cd web
    bun install --frozen-lockfile
    bun run sync
    bun run build
)
cargo build --release
