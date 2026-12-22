#!/bin/bash
# Makes the packages for everything that is not Arch, into packaging/out: a .deb,
# an .rpm and a .tar.gz, all with the same binary. Run it as root in Ubuntu
# 24.04, as in
#   podman run --rm -v "$PWD:/src" -w /src ubuntu:24.04 packaging/portable.sh
# An old system, because a binary runs on newer systems than its own and not on
# older ones. FFmpeg is linked into it, because every distribution has another
# version of it.
set -euo pipefail
cd "$(dirname "$0")/.."
work=${VERON_WORK:-/var/tmp/veron-build}
out=$PWD/packaging/out
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
mkdir -p "$work" "$out"

# Downloads something once, and makes sure that it is what it was.
fetch() {
    local file=$work/$1 url=$2 sum=$3
    [ -f "$file" ] || curl -fsSL --retry 3 -o "$file" "$url"
    echo "$sum  $file" | sha256sum --check --quiet
}

tools() {
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    apt-get install -qy --no-install-recommends build-essential ca-certificates clang cmake curl \
        dpkg-dev git glslc libcairo2-dev libclang-dev libdrm-dev libfontconfig-dev libgdk-pixbuf-2.0-dev \
        libglib2.0-dev libpango1.0-dev libpipewire-0.3-dev libssl-dev libva-dev libvulkan-dev libx264-dev \
        libxkbcommon-dev mesa-vulkan-drivers nasm pkg-config python3 rpm unzip xz-utils
    fetch bun.zip https://github.com/oven-sh/bun/releases/download/bun-v1.5.0/bun-linux-x64.zip \
        a88270d43012c3dd0bf41f1977af753851c383b179c889ae1dba822c43533b8e
    unzip -qoj "$work/bun.zip" -d "$work/bin"
    export PATH="$HOME/.cargo/bin:$work/bin:$PATH"
    command -v cargo >/dev/null ||
        curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.100.1
}

# Only what src/lobby/codec.c asks for.
ffmpeg() {
    local prefix=$work/ffmpeg
    export PKG_CONFIG_PATH=$prefix/lib/pkgconfig
    [ ! -f "$prefix/lib/libavcodec.a" ] || return 0
    fetch ffmpeg.tar.xz https://ffmpeg.org/releases/ffmpeg-9.0.3.tar.xz \
        ca9648b3add91f598ae8fecdddc18d8e58adc210efff22fd14a3ed39664aa7da
    fetch nv.tar.gz https://github.com/FFmpeg/nv-codec-headers/releases/download/n13.1.15.0/nv-codec-headers-13.1.15.0.tar.gz \
        52532ceade3d5c1af62624986f13cf01b63c910576b08c0c278756c5e4b41ad0
    mkdir -p "$work/ffmpeg-src" "$work/nv-src"
    tar -xf "$work/ffmpeg.tar.xz" -C "$work/ffmpeg-src" --strip-components=1
    tar -xf "$work/nv.tar.gz" -C "$work/nv-src" --strip-components=1
    make -C "$work/nv-src" PREFIX="$prefix" install >/dev/null
    (
        cd "$work/ffmpeg-src"
        ./configure --prefix="$prefix" --enable-static --disable-shared --enable-pic --enable-gpl \
            --disable-programs --disable-doc --disable-network --disable-autodetect --disable-everything \
            --disable-avformat --disable-avdevice \
            --enable-libx264 --enable-vaapi --enable-libdrm --enable-ffnvcodec --enable-nvenc \
            --enable-encoder=h264_vaapi,h264_nvenc,libx264 --enable-decoder=h264 --enable-hwaccel=h264_vaapi \
            --enable-filter=buffer,buffersink,scale,scale_vaapi,format,hwmap,hwupload,hwdownload
        make -j"$(nproc)" >/dev/null
        make install >/dev/null
    )
    # The linker takes the first x264 it finds, and beside this one is no shared one.
    cp "$(gcc -print-file-name=libx264.a)" "$prefix/lib/"
}

build() {
    . packaging/env.sh
    # Ubuntu's Vulkan headers are too old for the speech engine.
    [ -d .vulkan-sdk ] || scripts/vulkan-sdk.sh
    export CARGO_TARGET_DIR=$work/target
    VERON_STATIC_FFMPEG=1 cargo build --release --locked
    (
        cd web
        bun install --frozen-lockfile
        bun run sync
        bun run build
    )
}

# What each package has in it, in $1: the files, a cloudflared, and the texts of
# the licenses of what is linked in.
lay() {
    packaging/files.sh "$work/veron" "$1"
    # Few distributions have it, and lobbies need it.
    install -Dm755 "$work/cloudflared" "$1/share/veron/bin/cloudflared"
    local licenses=$1/share/licenses/veron
    install -Dm644 "$work/cloudflared-LICENSE" "$licenses/cloudflared-Apache.txt"
    install -Dm644 "$work/ffmpeg-src/COPYING.GPLv2" "$licenses/FFmpeg-x264-GPL.txt"
}

deb() {
    local root=$work/deb
    rm -rf "$root"
    lay "$root/usr"
    unit "$root/usr"
    install -Dm644 LICENSE "$root/usr/share/doc/veron/copyright"
    mkdir -p "$root/DEBIAN" "$work/shlibs/debian"
    printf 'Source: veron\n\nPackage: veron\nArchitecture: amd64\n' >"$work/shlibs/debian/control"
    local libraries
    libraries=$(cd "$work/shlibs" && dpkg-shlibdeps -O "$root/usr/bin/veron" 2>/dev/null | sed 's/^shlibs:Depends=//')
    cat >"$root/DEBIAN/control" <<CONTROL
Package: veron
Version: $version
Architecture: amd64
Maintainer: Pxl <pxlkt@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Section: x11
Priority: optional
Homepage: https://github.com/pxlkt/veron
Depends: $libraries, curl, gir1.2-glib-2.0, pipewire, pipewire-bin, pipewire-pulse, procps, pulseaudio-utils, python3, python3-gi, xdg-utils, xwayland
Recommends: mesa-vulkan-drivers, mpv, steam-launcher | steam-installer, swh-plugins
Description: A desktop environment for VR
 Your windows, games and films in the headset, alone or with friends. It runs
 with SteamVR.
CONTROL
    cat >"$root/DEBIAN/postinst" <<'POST'
#!/bin/sh
set -e
if [ "$1" = configure ] && [ -z "$2" ]; then
    echo 'Close SteamVR, then run "veron --install" to put veron in its library'
    echo 'and download the speech model for dictation (730 MB).'
fi
POST
    chmod 755 "$root/DEBIAN/postinst"
    dpkg-deb --root-owner-group -Zxz --build "$root" "$out/veron-amd64.deb"
}

rpm_() {
    local root=$work/rpm
    rm -rf "$root"
    mkdir -p "$root/tree"
    lay "$root/tree/usr"
    unit "$root/tree/usr"
    cat >"$root/veron.spec" <<SPEC
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
%global __requires_exclude_from ^/usr/share/veron/bin/.*\$
Name: veron
Version: $version
Release: 1
Summary: A desktop environment for VR
License: MIT AND GPL-2.0-or-later AND Apache-2.0 AND ISC AND OFL-1.1
URL: https://github.com/pxlkt/veron
# Files, as Fedora and openSUSE call the packages they are in differently.
Requires: /usr/bin/Xwayland /usr/bin/pw-cat /usr/bin/pactl /usr/bin/curl /usr/bin/xdg-open /usr/bin/pgrep
Requires: (python3-gobject-base or python3-gobject)
Recommends: ladspa-swh-plugins mpv steam mesa-vulkan-drivers
%description
Your windows, games and films in the headset, alone or with friends. It runs
with SteamVR.
%install
cp -a $root/tree/. %{buildroot}/
%files
/usr/bin/veron
/usr/share/veron
/usr/share/licenses/veron
/usr/lib/systemd/user/veron.service
%post
if [ "\$1" = 1 ]; then
    echo 'Close SteamVR, then run "veron --install" to put veron in its library'
    echo 'and download the speech model for dictation (730 MB).'
fi
SPEC
    rpmbuild -bb --quiet --define "_topdir $root/build" --define "_rpmdir $root" --define '_binary_payload w9.xzdio' \
        --define "_rpmfilename veron-x86_64.rpm" "$root/veron.spec"
    mv "$root/veron-x86_64.rpm" "$out/"
}

tarball() {
    local root=$work/tar
    rm -rf "$root"
    lay "$root/veron"
    tar -C "$root" --owner=0 --group=0 -czf "$out/veron-x86_64.tar.gz" veron
}

# The service of a package. The .tar.gz has it made by `veron --install`.
unit() {
    install -dm755 "$1/lib/systemd/user"
    sed 's|@VERON@|/usr/bin/veron|' scripts/veron.service >"$1/lib/systemd/user/veron.service"
    chmod 644 "$1/lib/systemd/user/veron.service"
}

tools
ffmpeg
build
strip -o "$work/veron" "$work/target/release/veron"
fetch cloudflared https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-linux-amd64 \
    758796d8fdea3c095a6899865e50a7a80b99d12d63a6e0e881ac14dcb1da51c2
[ -f "$work/cloudflared-LICENSE" ] ||
    curl -fsSL -o "$work/cloudflared-LICENSE" https://raw.githubusercontent.com/cloudflare/cloudflared/2026.12.2/LICENSE
deb
rpm_
tarball
ls -l "$out"
