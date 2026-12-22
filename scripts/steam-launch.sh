#!/bin/sh
# What the SteamVR library entry runs. veron itself is a service
# of the desktop session: this starts it if it is not running, asks it to
# come into the headset, and ends. Closing the entry closes nothing.
set -eu
# Steam injects its overlay and runtime libraries into games it launches.
unset LD_PRELOAD LD_LIBRARY_PATH
here=$(dirname "$(readlink -f "$0")")
systemctl --user start veron.service
# In a checkout, or as it is installed.
veron=$here/../target/release/veron
[ -x "$veron" ] || veron=$here/../../../bin/veron
exec "$veron" --attach
