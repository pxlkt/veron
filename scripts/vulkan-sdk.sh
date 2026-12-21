#!/bin/sh
# The speech engine's Vulkan backend needs the Vulkan and SPIR-V headers at
# build time. Distributions package them (Arch: vulkan-headers spirv-headers);
# where they are not installed this fetches the same headers into
# .vulkan-sdk, which .cargo/config.toml points the build at.
set -eu
TAG=vulkan-sdk-1.4.363.0
root=$(cd "$(dirname "$0")/.." && pwd)
prefix=$root/.vulkan-sdk
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for name in Vulkan-Headers SPIRV-Headers; do
    git clone --quiet --depth 1 --branch "$TAG" "https://github.com/KhronosGroup/$name" "$work/$name"
    cmake -S "$work/$name" -B "$work/$name/build" --no-warn-unused-cli -DCMAKE_INSTALL_PREFIX="$prefix" \
        -DVULKAN_HEADERS_ENABLE_TESTS=OFF -DVULKAN_HEADERS_ENABLE_MODULE=OFF \
        -DSPIRV_HEADERS_ENABLE_TESTS=OFF >/dev/null
    cmake --install "$work/$name/build" >/dev/null
done
echo "Vulkan headers $TAG installed in $prefix"
