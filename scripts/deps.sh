#!/bin/sh
# Installs what veron is built with and what it runs with, on Arch, Debian,
# Ubuntu, Fedora, openSUSE and what is made from them. It asks for sudo. Rust,
# Bun and cloudflared come from their makers where there are none: distributions
# have them too old, or not at all.
set -eu
cd "$(dirname "$0")/.."
has() { command -v "$1" >/dev/null; }
root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }

if has pacman; then
    root pacman -S --needed base-devel cairo clang cloudflared cmake curl ffmpeg gdk-pixbuf2 git libpulse \
        libxkbcommon openssl pango pipewire-audio pipewire-pulse python-gobject shaderc spirv-headers \
        swh-plugins unzip vulkan-headers vulkan-icd-loader xdg-utils xorg-xwayland
elif has apt-get; then
    root apt-get update
    root apt-get install build-essential ca-certificates clang cmake curl gir1.2-glib-2.0 git glslc \
        libavcodec-dev libavfilter-dev libavutil-dev libcairo2-dev libclang-dev libdrm-dev libgdk-pixbuf-2.0-dev \
        libpango1.0-dev libpipewire-0.3-dev libssl-dev libswscale-dev libvulkan-dev libxkbcommon-dev \
        mesa-vulkan-drivers pipewire pipewire-bin pipewire-pulse pkg-config procps pulseaudio-utils python3 \
        python3-gi swh-plugins unzip xdg-utils xwayland
elif has dnf || has zypper; then
    # By what is in them, as the two call their packages differently.
    set -- gcc-c++ clang-devel cmake curl git unzip /usr/bin/glslc /usr/bin/pkg-config /usr/bin/Xwayland \
        /usr/bin/pw-cat /usr/bin/pactl /usr/bin/pgrep /usr/bin/xdg-open
    for library in gdk-pixbuf-2.0 libavcodec libavfilter libavutil libdrm libpipewire-0.3 libswscale openssl \
        pangocairo vulkan xkbcommon; do
        set -- "$@" "pkgconfig($library)"
    done
    if has dnf; then
        root dnf install "$@" ladspa-swh-plugins mesa-vulkan-drivers pipewire-pulseaudio python3-gobject-base
    else
        root zypper install "$@" ladspa-swh-plugins pipewire-pulseaudio python3-gobject
    fi
else
    echo 'No package manager here that this knows. docs/ARCHITECTURE.md, under Run, says what veron needs.' >&2
    exit 1
fi

if ! has cargo && [ ! -x "$HOME/.cargo/bin/cargo" ]; then
    curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
if ! has bun && [ ! -x "$HOME/.bun/bin/bun" ]; then
    curl -fsSL https://bun.sh/install | bash
fi
if ! has pacman; then
    # Theirs are often too old for the speech engine.
    [ -d .vulkan-sdk ] || scripts/vulkan-sdk.sh
    # Only lobbies need it. The same one as in packaging/portable.sh.
    if ! has cloudflared && [ ! -x bin/cloudflared ]; then
        mkdir -p bin
        curl -fsSL -o bin/cloudflared.new \
            https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-linux-amd64
        echo '758796d8fdea3c095a6899865e50a7a80b99d12d63a6e0e881ac14dcb1da51c2  bin/cloudflared.new' |
            sha256sum --check --quiet
        chmod 755 bin/cloudflared.new
        mv bin/cloudflared.new bin/cloudflared
    fi
fi
echo 'Done. Now run scripts/build.sh.'
