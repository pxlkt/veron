<p align="center"><img src="assets/steam/wide.png" alt="Veron" width="400"></p>

Veron is a desktop environment for VR. My agent told me it was a "Wayland compositor with no monitor", but I decided it's a desktop environment.

This is a vibe-coded personal project - main could break, it could be buggy, and I'm not planning for a massive open source community (though if one wants to spawn in here, I'd be happy to adapt.)
If you come across this and have suggestions or issues though? I'll be happy to fix or accept PRs.

![VS Code, Discord and T3 Code side by side in a window group, above the taskbar](docs/screenshot.jpg)

Implementations of VR desktops like the SteamVR menu [and even Apple's](https://support.apple.com/en-us/118521) rely on a 2D screen being placed into your environment. I don't like this, but I loved Horizon OS's implementation of multiple windows. With Veron, rather than getting a screen recording of your desktop, you can move your windows separately, anywhere in 3D space and experience them in the way you want to.

## Features

- **Speech to text with just a button:** Press A on your controller to start an STT model that works in real time in any text box.
- **Theater mode:** Full-screen windows get a cinematic experience with 3D environments. Pick a seat and enjoy.
- **Game mode:** Double tap your controllers together in the theater mode to switch your VR controllers into a gamepad without needing a separate controller.
- **The "now bar" (sorry):** View Discord calls, media, and T3 threads in their active states below the taskbar.
- **Passthrough:** On supported configurations (tested with Steam Link Public Beta 2.1 on a Quest 3), open a window to view your real environment through your headset's passthrough camera. Now you never have to leave!

There's more to discover.

**Controller guide:**

- Trigger to click, use the grab button briefly to right-click.
- Grip to grab and move windows.
- **A** triggers dictation.
- holding **B** triggers the radial menu.
- holding **Y** recenters the view
- **X** toggles the visibility of the taskbar

## Installation

Right now, Veron is tied to x86-64 and SteamVR, plus it shall forever only work on Linux. How well it works on NVIDIA GPUs is untested. Here's the install command:

```sh
curl -fsSL https://raw.githubusercontent.com/pxlkt/veron/main/packaging/install.sh | sh
```

There are also release packages in the Releases tab.

## Compiling

```zsh
sudo pacman -S --needed base-devel git rust cmake clang shaderc vulkan-headers spirv-headers \
  pango gdk-pixbuf2 libxkbcommon xorg-xwayland python-gobject pipewire-audio pipewire-pulse libpulse swh-plugins ffmpeg
git clone https://github.com/pxlkt/veron && cd veron
scripts/build.sh
scripts/steam-install.py
```

You also need [Bun](https://bun.sh), which builds the page that friends without Veron join lobbies in. Close SteamVR before that last step, then open Veron from your SteamVR library. Keep the folder, since Veron runs from it.

## License

[MIT](LICENSE). Yay !!
