# Radon

Widgets, a clear taskbar and a small Start menu for Windows 11. One 3 MB app instead of Rainmeter and Windhawk.

![Summit layout with a transparent taskbar](docs/summit.png)

**[Download the installer](https://github.com/hxypa/radon/releases/latest)** for Windows 11. It installs for your account only, so Windows won't ask for an administrator.

Windows may show "Windows protected your PC", because the installer isn't signed. Choose **More info**, then **Run anyway**.

## What you get

**Widgets.** Clock, PC load and temperatures, song with a live visualizer, graphics card, network, storage, top apps, calendar, icons, and one you write yourself. Weather is there too, but off until you turn it on.

**Layouts.** Mond, Summit, Terminal, Minimal, Essential, Performance and Showcase. One click places everything. Drag any widget to take over by hand, and save the result as your own preset.

| | |
| --- | --- |
| ![Mond](docs/mond.png) | ![Showcase](docs/showcase.png) |
| Mond, with the Anurati font ([how to add it](#fonts)) | Showcase |
| ![Terminal](docs/terminal.png) | ![Presets page](docs/presets.png) |
| Terminal | Every layout can be changed in place |

**Taskbar.** Centred apps, clock and one network button. Drag apps into any order, hover for live window previews, scroll over the clock for volume, and click the far corner to show the desktop. Off until you choose it under **Settings > Taskbar**.

![Taskbar styles](docs/styles.png)

**Start menu.** Search and apps, nothing else. Type a sum and Enter copies the answer.

![Start menu](docs/start.png)

**Clock and controls.** The clock opens a calendar. The network button opens Wi-Fi, Bluetooth and sound, where you can join networks, connect headphones and switch speakers.

| | |
| --- | --- |
| ![Calendar](docs/clock.png) | ![Controls](docs/controls.png) |

## Good to know

- **The Windows taskbar always comes back.** Radon draws its own and hides the original. The original returns when Radon closes, even if it crashes. Nothing is injected into Windows Explorer.
- **The Windows key still opens Windows' own Start menu.** Catching it needs a keyboard hook, which some game anti-cheat tools object to. Set another shortcut under **Settings > Shortcuts**.
- **Processor temperature needs a helper.** Windows doesn't share it, so Radon reads it from MSI Afterburner, or from HWiNFO with shared memory turned on. One of them has to be running. Graphics card temperature comes from the NVIDIA driver, or from Afterburner for other cards.
- **Games.** Widgets pause behind a full-screen game.
- **What goes online.** Weather, if you turn it on, sends your city to [Open-Meteo](https://open-meteo.com). **Check for updates** asks GitHub, only when you click it. That's all.

## Fonts

Text is set in Consolas. The Fonts page has a Terminal, a Pixel (Departure Mono) and a Classy set, and any font on your PC works. A single widget can have its own font, colours and meters.

Drop `.ttf` or `.otf` files into `%USERPROFILE%\.radon\fonts` and they load by themselves. Two fonts Radon supports can't be shipped with it:

- [Anurati](https://befonts.com/anurati-font.html), the day lettering of the original Mond
- [Arrancar](https://www.fontspace.com/arrancar-font-f77176), used for titles in the Mixed and Classy sets

## Changing things by hand

Settings live in `%USERPROFILE%\.radon\config.toml`. Edits apply when you save the file. For Mond and Summit, `[style]` is the part to edit:

```toml
[style]
size = 1.0              # 1.0 is the original size
color = "#FFFFFF"       # text, bars and icons
day_font = ""           # empty keeps the theme's own font
spacing = 1.0           # letter spacing, 1.0 is the original
capitals = true         # false writes Friday instead of FRIDAY
```

A Custom widget is a list of lines. `# {cpu}%` is large, `##` is medium, `-` is dim, and `bar cpu` or `graph gpu` draw meters.

| Command | Does |
| --- | --- |
| `radon --layout Summit` | Switches layout |
| `radon --start` | Opens or closes the Start menu |
| `radon --controls` | Opens or closes the controls |
| `radon --quit` | Closes Radon |
| `radon --restore` | Brings the Windows taskbar back |

## Styles from Windhawk

The taskbar, Start menu and controls styles are redrawn from the colours, corners and markers of the themes with the same names in Windhawk's [Taskbar Styler, Start Menu Styler and Notification Center Styler](https://github.com/ramensoftware/windhawk-mods).

FrostyGlass, FrostedAcrylic, Pills, Blob, Minecraft Hotbar and the One UI 8.5 styles are close, not exact. Themes that only rearrange Windows' own Start menu have nothing to restyle here, so they are left out: NoRecommendedSection, the SideBySide themes, OnlySearch, FullScreen, 10JumpLists, Unified and FlyoutStartMenu.

## Build it

Install Rust, then:

```
cargo build --release
```

If linking fails because the path is too long, point `CARGO_TARGET_DIR` at a shorter folder. The installer is made with [Inno Setup](https://jrsoftware.org/isinfo.php) from `installer/radon.iss`.

## Credits

- Mond, after [mondtholomew](https://github.com/reisir/mondtholomew)
- Summit, after [the Rainmeter skin by aohiocawhda](https://www.deviantart.com/aohiocawhda/art/Summit-1240834445)
- Windhawk theme authors and [ramensoftware](https://github.com/ramensoftware/windhawk-mods)
- Fonts inside the app: Departure Mono, Quicksand, Geist Mono and JetBrains Mono (SIL Open Font License), Font Awesome Free (SIL OFL, icons CC BY 4.0) and Electroharmonix by Ray Larabie (public domain). Licences are in [assets/fonts](assets/fonts).

Radon is not made or endorsed by Rainmeter, Windhawk or Microsoft.

© 2026 hxypa. All rights reserved.