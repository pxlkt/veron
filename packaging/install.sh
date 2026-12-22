#!/bin/sh
# Installs veron's latest release, or updates to it:
#   curl -fsSL https://raw.githubusercontent.com/pxlkt/veron/main/packaging/install.sh | sh
# It is a package of your system's, which removes it as it does any other.
set -eu
FROM=${VERON_FROM:-https://github.com/pxlkt/veron/releases/latest/download}

fail() { echo "veron: $*" >&2; exit 1; }
has() { command -v "$1" >/dev/null; }

# All of it is read before any of it runs, so a download cut short does nothing.
main() {
    [ "$(uname -m)" = x86_64 ] || fail "only x86-64 is supported"
    [ "$(id -u)" != 0 ] || fail "run this as yourself; it asks for sudo when it needs it"
    if has pacman; then
        package=veron-x86_64.pkg.tar.zst install='pacman -U'
        pacman -Si steam >/dev/null 2>&1 || pacman -Q steam >/dev/null 2>&1 ||
            fail "Steam comes from the multilib repository; enable it in /etc/pacman.conf first"
    elif has apt-get; then
        package=veron-amd64.deb install='apt-get install'
    elif has dnf; then
        package=veron-x86_64.rpm install='dnf install'
    elif has zypper; then
        package=veron-x86_64.rpm install='zypper install --allow-unsigned-rpm'
    else
        fail "there is no package for this system; $FROM/veron-x86_64.tar.gz runs from any folder"
    fi
    ! pgrep -x 'vrserver|vrmonitor' >/dev/null || fail "SteamVR is running; close it first"

    work=$(mktemp -d)
    trap 'rm -r "$work"' EXIT
    # apt reads it as another user.
    chmod 755 "$work"
    cd "$work"
    for file in "$package" "$package.sha256"; do
        curl -fL --progress-bar -O "$FROM/$file" || fail "$file did not download"
    done
    sha256sum --check --quiet "$package.sha256" || fail "the download is damaged"
    # Under `curl | sh` the script itself is standard input.
    sudo $install "./$package" </dev/tty
    # Its library entry, and the speech model (730 MB).
    veron --install
    echo
    echo 'Done. Open veron from your SteamVR library.'
}
main
