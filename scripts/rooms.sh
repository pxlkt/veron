#!/bin/sh
# Lights the rooms again, after a change to what is in them, what that is made
# of or what lights it: see src/environment/world/bake.rs. It takes some
# minutes, and its files in rooms/ are checked in.
#
#     scripts/rooms.sh [cinema|penthouse|cabin|wave-pool] [share of all rays]
set -e
cd "$(dirname "$0")/.."
work=$(mktemp -d)
VERON_BAKE_OUT=$work VERON_BAKE_ROOM=$1 VERON_BAKE_DETAIL=${2:-1} \
    cargo test --release world::bake::bake -- --ignored --nocapture
for room in "$work"/*/; do
    out=rooms/$(basename "$room")
    mkdir -p "$out"
    for picture in "$room"*.ppm; do
        [ -e "$picture" ] || continue
        case $picture in
            */way-*) quality=80 ;;
            *) quality=88 ;;
        esac
        cjpeg -quality $quality -sample 1x1 -optimize \
            -outfile "$out/$(basename "$picture" .ppm).jpg" "$picture"
    done
    gzip -9nc "$room/mesh.bin" >"$out/mesh.gz"
    rm -f "$room"* && rmdir "$room"
done
rmdir "$work"
