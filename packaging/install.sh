#!/bin/sh
# Installs veron's latest release, or updates to it:
#   curl -fsSL https://raw.githubusercontent.com/pxlkt/veron/main/packaging/install.sh | sh
# It is a pacman package, so `sudo pacman -R veron` removes it.
set -eu
REPO=${VERON_REPO:-pxlkt/veron}
PACKAGE=veron-x86_64.pkg.tar.zst

fail() { echo "veron: $*" >&2; exit 1; }

# All of it is read before any of it runs, so a download cut short does nothing.
main() {
    command -v pacman >/dev/null || fail "only Arch Linux is supported for now"
    [ "$(uname -m)" = x86_64 ] || fail "only x86-64 is supported"
    [ "$(id -u)" != 0 ] || fail "run this as yourself; it asks for sudo when it needs it"
    pacman -Si steam >/dev/null 2>&1 || pacman -Q steam >/dev/null 2>&1 ||
        fail "Steam comes from the multilib repository; enable it in /etc/pacman.conf first"
    ! pgrep -x 'vrserver|vrmonitor' >/dev/null || fail "SteamVR is running; close it first"

    work=$(mktemp -d)
    trap 'rm -r "$work"' EXIT
    cd "$work"
    for file in "$PACKAGE" "$PACKAGE.sha256"; do
        curl -fL --progress-bar -O "https://github.com/$REPO/releases/latest/download/$file" ||
            fail "$file did not download"
    done
    sha256sum --check --quiet "$PACKAGE.sha256" || fail "the download is damaged"
    # Under `curl | sh` the script itself is standard input.
    sudo pacman -U "$PACKAGE" </dev/tty
    # Its library entry, and the speech model (730 MB).
    veron --install
    echo
    echo 'Done. Open veron from your SteamVR library.'
}
main
