#!/bin/sh
# Lays an installed veron out: packaging/files.sh <binary> <folder>. The folder
# is a package's /usr, or the one that is packed for other systems. All the
# packages are made with this, so that they have the same in them.
set -eu
binary=$(readlink -f "$1")
to=$(mkdir -p "$2" && cd "$2" && pwd)
cd "$(dirname "$0")/.."
share=$to/share/veron
licenses=$to/share/licenses/veron

install -Dm755 "$binary" "$to/bin/veron"
install -Dm644 -t "$share/actions" actions/*.json
install -Dm644 -t "$share/assets" assets/gsf.ttf assets/gsc.ttf assets/gsc-italic.ttf assets/haptics.json
install -Dm644 -t "$share/assets/ambience" assets/ambience/*.ogg
install -Dm644 -t "$share/assets/steam" assets/steam/*.png
for name in audio capture desktop discord media microphones notices pictures portal sharing steam t3; do
    install -Dm644 -t "$share/services" "services/$name.py"
done
install -Dm644 -t "$share/services" services/cinema.conf services/room.wav
install -dm755 "$share/web"
cp -r --no-preserve=ownership web/dist "$share/web/dist"
install -Dm755 -t "$share/scripts" scripts/steam-install.py scripts/portal.py scripts/speech.py scripts/steam-launch.sh
# Outside of a package, `veron --install` makes the service from it.
install -Dm644 -t "$share/scripts" scripts/veron.service
install -Dm644 LICENSE "$licenses/LICENSE"
install -Dm644 assets/gsf-OFL.txt "$licenses/GoogleSansFlex-OFL.txt"
install -Dm644 assets/gsc-OFL.txt "$licenses/GoogleSansCode-OFL.txt"
install -Dm644 assets/icons/material/LICENSE "$licenses/MaterialSymbols-Apache.txt"
install -Dm644 assets/icons/lucide/LICENSE "$licenses/Lucide-ISC.txt"
