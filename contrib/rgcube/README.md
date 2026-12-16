# Open the apps menu with Start or Super

Both shortcuts send `KEY_PROG1`. Niri maps it to Yami's existing launcher command. A second tap closes the menu. The keyboard and controller pieces can be installed independently.

## Niri

Copy [yami-start.kdl](yami-start.kdl) to `~/.config/niri/`. Add this line to the top level of your personal `~/.config/niri/config.kdl` and run `niri validate`.

```kdl
include "~/.config/niri/yami-start.kdl"
```

This uses the `XF86Launch1` keysym. Check for an existing assignment before installing it. Yami's generated key bindings can be regenerated without removing this include.

## Windows key

On this build of Niri 26.04, keyd handles taps separately from shortcuts. A tap of either Windows key within 300 ms opens the apps menu. Holding Super for another shortcut still works.

The [keyd configuration](yami-start.conf) applies to keyboards system-wide. If you already use keyd, merge the rules into the matching keyboard configuration. On a fresh Debian setup, from this directory run

```sh
sudo apt-get install keyd
sudo install -m644 yami-start.conf /etc/keyd/yami-start.conf
sudo systemctl enable --now keyd
sudo systemctl restart keyd
```

## RG Cube controller

[rgcube-start.patch](rgcube-start.patch) targets the separate RG Cube stick-mouse v2 daemon. It requires the original `rgcube-mouse.c`. Apply it from the directory containing that source after backing up your source and binary.

```sh
patch --dry-run -p1 < /path/to/rgcube-start.patch
patch -p1 < /path/to/rgcube-start.patch
gcc -O2 -Wall -Wextra -pthread rgcube-mouse.c -lm -o rgcube-mouse
sudo install -m755 rgcube-mouse /usr/local/bin/rgcube-mouse
sudo systemctl restart rgcube-mouse
```

A solo Start press of up to 550 ms opens the launcher on release. The existing Select + Start hold still switches mouse mode. The daemon suppresses the launcher when its game detector sees another gamepad client or Steam Big Picture. It ignores keyd's virtual pointer and its handles to unused pads.

If a desktop app also holds the gamepad open, you can set `RGCUBE_DESKTOP_CLIENT` to its process name in the daemon's service environment. This preserves the app's mouse suppression and allows Start while no game is using the pad.
