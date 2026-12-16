<div align="center">

<img src=".github/assets/yami-coco.gif" width="100%" alt="Yami Coco at sunset. The bar folds into an arrow with a swirl of sparks, then opens again. The clock stays at 8:42 PM.">

**Yami Coco** is a pixel-art Wayland desktop for the RG Cube, built on [Trendorin’s Yami](https://github.com/Trendorin/yami).

[What changed](#what-changed) · [Set up the bar](#set-up-the-bar) · [Start buttons](#start-buttons) · [Build from source](#build-from-source)

</div>

## What changed

On a 720 × 720 screen, every icon takes up space. Tap the arrow to tuck the status icons away, open the apps menu to find an app, then hold its icon and drag it straight to the dock.

| Area | What Coco adds to Yami |
| --- | --- |
| **Bar & clock** | A movable **Hide left** arrow with a reversible slide and a trail of hot sparks. The drawer stays open or closed across restarts. A separate **12-hour clock** switch adds AM/PM. |
| **Touch** | Swipe through apps, settings, shortcuts and wallpapers. Swipe vertically over a settings slider to scroll the page, or drag horizontally to adjust the value. |
| **Apps menu** | Browse the entire app list, past the original 80-result limit. Exact app names and desktop IDs take priority over partial action matches. Use `?` for settings, `/` for files and the clear button to start over. |
| **Dock** | Pin or unpin from the app row or right-click menu. On touch, hold for **350 ms** and drag. A hidden dock slides out and shows the insertion gap. Labels fit short and vertical layouts. Scroll over a focused app to cycle its windows. |
| **Keyboards** | A built-in lock-screen keyboard fits the square display, with Shift, numbers and symbols. The launcher can also sit above an external keyboard and leave it open if you started it yourself. |
| **Volume** | Sound settings, Control Center and the on-screen meter share a **0–150%** output scale. A warning color marks levels above 100% on the bar and meter. Small stick movements add up for finer adjustments. |
| **UI icons** | Import, preview and apply a folder or archive in **Settings → Look → UI icons**. Replace just a few glyphs and the rest keep their built-in artwork. |
| **Windows on Niri** | In desk mode, regular windows open maximized. Move to the top edge to reveal the title bar, then drag down to restore a floating window. True fullscreen stays untouched. |
| **Physical controls** | Optional Niri bindings let either Windows key and the RG Cube’s Start button toggle the same apps menu as the taskbar icon. |

[Browse the full source diff against upstream](https://github.com/coocoodoo/yami-coco/compare/d220812b6b41fd0aa8992471e1d9688f611e368c...main)

## Set up the bar

1. Open **Settings → Bar → Modules** and drag **Hide left** just before **Clock**.
2. Put the modules you want to hide before the arrow **in the same group**. On a vertical bar, the arrow hides the modules above it.
3. In **Settings → Bar → Look**, turn on **12-hour clock**. Choose seconds and date independently.

With this layout, the clock and power button stay within reach even while the drawer is closed.

```text
Open     Wi-Fi   Volume   Brightness   ›   8:42 PM   Power
Closed                                 ‹   8:42 PM   Power
```

<details>
<summary>Configure the same layout in shell.json</summary>

Merge these keys into `~/.config/yami/shell.json`. The order in `barRight` determines which modules slide away. Set `barDrawerClosed` to `true` to start with the group folded.

```json
{
  "barRight": ["net", "vol", "bright", "sep", "drawer", "clock", "power"],
  "barDrawerClosed": false,
  "clockTwelveHour": true
}
```

The drawer follows Yami’s animation settings. The banner uses Coco’s bar renderer with sample values against an illustrated backdrop.

</details>

## Start buttons

The taskbar icon works out of the box. For physical buttons, follow the [Niri and RG Cube setup guide](contrib/rgcube/README.md). You can enable either input independently.

| Input | Action |
| --- | --- |
| Tap <kbd>Super</kbd> | Either Windows key toggles the apps menu on a tap of up to 300 ms. Hold it for your usual shortcuts. Requires [keyd configuration](contrib/rgcube/yami-start.conf). |
| Tap <kbd>Start</kbd> | Release within 550 ms to toggle the menu on the desktop. The controller helper skips this action when it detects a game or Steam Big Picture. |
| Hold <kbd>Select</kbd> + <kbd>Start</kbd> | Keeps the controller’s mouse-mode toggle. |

Both taps send `KEY_PROG1`, which [Niri maps to the launcher](contrib/rgcube/yami-start.kdl). The controller option needs the separate `rgcube-mouse` v2 source to apply the [included patch](contrib/rgcube/rgcube-start.patch).

## Build from source

> [!IMPORTANT]
> Build from this fork to get the Coco changes. The inherited installer and release updater target upstream Yami and can replace your custom build.

Use Linux with Git, Rust 1.89 or newer, Cargo, a C toolchain, pkg-config and the development files for libxkbcommon and PAM.

```sh
git clone https://github.com/coocoodoo/yami-coco.git
cd yami-coco/shell
cargo build --release --locked --bin yami-shell
```

Preview the bar, launcher and boosted volume meter as PNGs without starting a desktop session.

```sh
./target/release/yami-shell shot bar launcher osd:boost --defaults -o ./preview
```

<details>
<summary>Install over an existing per-user Yami shell</summary>

If your session runs `~/.local/bin/yami-shell`, run these commands from the same `shell` directory. They save a timestamped copy of your current binary before restarting the shell.

```sh
bin="$HOME/.local/bin/yami-shell"
cp -p "$bin" "$bin.backup-$(date +%Y%m%d-%H%M%S)" &&
  install -m755 target/release/yami-shell "$bin.new" &&
  mv "$bin.new" "$bin" &&
  "$bin" restart
```

</details>

<details>
<summary>Keyboard helpers, icon packs and window behavior</summary>

- **Keyboard** — The launcher button appears when both `/usr/local/bin/rgcube-osk-toggle` and `/usr/bin/wvkbd-mobintl` are installed separately. The lock screen has its own **KB** key and supports `yami-shell msg lock-osk` and `yami-shell msg lock-osk-off`.
- **Icon packs** — Put a pack in `~/.config/yami/ui-icons/<pack>/`. Use square grids from 4 × 4 to 32 × 32 in `icons.json`, PNGs up to 64 × 64, or SVGs in builds with SVG support. Add a display name and description in `pack.json`. See the [icon loader](shell/px/src/ui_icons.rs) for the formats.
- **Windows** — In **Settings → Windows**, adjust the maximized title bar’s hover delay from 0 to 5 seconds in half-second steps. Coco also keeps the title bar in sync during fast drags and resizes.
- **Other fixes** — Search ignores late results from older queries, deleting selected search text preserves clipboard history, and terminal recoloring supports cursor settings across versions of foot.

</details>

## Project notes

`main` combines the RG Cube changes, subsequent upstream fixes and the optional Start bindings. The [rgcube branch](https://github.com/coocoodoo/yami-coco/tree/rgcube) preserves the customized v3.1.0 snapshot.

[Configuration](docs/CONFIG.md) · [Upstream guide and screenshots](https://github.com/Trendorin/yami/blob/d220812b6b41fd0aa8992471e1d9688f611e368c/README.md) · [Upstream changelog](CHANGELOG.md) · [Русский · Yami](README.ru.md)

Yami Coco is an independent fork. Thanks to [Trendorin](https://github.com/Trendorin) and the [Yami contributors](https://github.com/Trendorin/yami/graphs/contributors) for the original shell, and to [Minish777](https://github.com/Minish777) for testing and bug reports. The code uses the [MIT license](LICENSE). Bundled fonts retain their [own licenses](fonts/).
