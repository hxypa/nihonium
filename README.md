<img src="docs/logo.png" width="96" alt="">

# Nihonium

Widgets, a clear taskbar and a small Start menu for Windows 11. One small app instead of Rainmeter and Windhawk.

![Summit layout with a transparent taskbar](docs/summit.png)

**[Download the installer](https://github.com/hxypa/nihonium/releases/latest)** for Windows 11. It installs for your account only, so Windows won't ask for an administrator.

Windows may show "Windows protected your PC", because the installer isn't signed. Choose **More info**, then **Run anyway**.

Until version 1.0 this app was called Radon. The installer replaces it and brings your settings along.

## What You Get

**Widgets.** Clock, PC load and temperatures, song with a live visualizer, graphics card, network, storage, top apps, calendar and icons. Weather is there too, but off until you turn it on.

**Layouts.** Mond, Summit, Terminal, Minimal, Essential, Performance and Showcase. One click places everything. Drag any widget to take over by hand, and save the result as your own preset.

**Ready-made widgets.** Stats, Fetch, Gaming, Time, Heat, Traffic, Song, Drive and Note are small text widgets you can take apart: change a line, add a meter or a graph, or give one its own font and colours.

| | |
| --- | --- |
| ![Mond](docs/mond.png) | ![Showcase](docs/showcase.png) |
| Mond, with the Anurati font ([how to add it](#fonts)) | Showcase |
| ![Terminal](docs/terminal.png) | ![Presets page](docs/presets.png) |
| Terminal | Every layout can be changed in place |

**Taskbar.** Centred apps, your tray icons, one button for Wi-Fi and sound, and the clock. Drag apps into any order, hover for live window previews, scroll over the clock for volume, and click the far corner to show the desktop. The taskbar and the widgets can sit on different screens. Off until you choose it under **Settings > Taskbar**.

![Taskbar styles](docs/styles.png)

**Start menu.** Search and apps, nothing else. The Windows key opens it too. Type a sum and Enter copies the answer.

![Start menu](docs/start.png)

**Clock and controls.** The clock opens a calendar. The button beside it opens Wi-Fi, Bluetooth and sound, where you can join networks, connect headphones and switch speakers.

| | |
| --- | --- |
| ![Calendar](docs/clock.png) | ![Controls](docs/controls.png) |

## Good To Know

- **The Windows taskbar always comes back.** Nihonium draws its own and hides the original. The original returns when Nihonium closes, even if it crashes. Nothing is injected into Windows Explorer.
- **No keyboard hook.** Some game anti-cheat tools object to one. Nihonium instead notices Windows' Start menu opening and puts its own in place, so the original may flash for a moment.
- **Processor temperature needs a helper.** Windows doesn't share it, so Nihonium reads it from MSI Afterburner, or from HWiNFO with shared memory turned on. One of them has to be running. Graphics card temperature comes from the NVIDIA driver, or from Afterburner for other cards.
- **Games.** Widgets pause behind a full-screen game.
- **What goes online.** Weather, if you turn it on, sends your city to [Open-Meteo](https://open-meteo.com). **Check for updates** asks GitHub, only when you click it. That's all.

## Fonts

Text is set in Consolas. The Fonts page has a Terminal, a Pixel and a Classy set, and any font on your PC works. A single widget can have its own font, colours and meters.

Drop `.ttf` or `.otf` files into `%USERPROFILE%\.nihonium\fonts` and they load by themselves. Two fonts Nihonium supports can't be shipped with it:

- [Anurati](https://befonts.com/anurati-font.html), the day lettering of the original Mond
- [Arrancar](https://www.fontspace.com/arrancar-font-f77176), used for titles in the Mixed and Classy sets

## Changing Things By Hand

Settings live in `%USERPROFILE%\.nihonium\config.toml`. Edits apply when you save the file. For Mond and Summit, `[style]` is the part to edit:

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
| `nihonium --layout Summit` | Switches layout |
| `nihonium --start` | Opens or closes the Start menu |
| `nihonium --tray` | Opens or closes the tray icons |
| `nihonium --controls` | Opens or closes the controls |
| `nihonium --quit` | Closes Nihonium |
| `nihonium --restore` | Brings the Windows taskbar back |

## Styles From Windhawk

The taskbar, Start menu and controls styles are redrawn from the colours, corners and markers of the themes with the same names in Windhawk's [Taskbar Styler, Start Menu Styler and Notification Center Styler](https://github.com/ramensoftware/windhawk-mods).

FrostyGlass, FrostedAcrylic, Pills, Blob, Minecraft Hotbar and the One UI 8.5 styles are close, not exact. Themes that only rearrange Windows' own Start menu have nothing to restyle here, so they are left out: NoRecommendedSection, the SideBySide themes, OnlySearch, FullScreen, 10JumpLists, Unified and FlyoutStartMenu.

## Build It

Install Rust, then:

```
cargo build --release
```

If linking fails because the path is too long, point `CARGO_TARGET_DIR` at a shorter folder. The installer is made with [Inno Setup](https://jrsoftware.org/isinfo.php) from `installer/nihonium.iss`.

## Credits

- Mond, after [mondtholomew](https://github.com/reisir/mondtholomew)
- Summit, after [the Rainmeter skin by aohiocawhda](https://www.deviantart.com/aohiocawhda/art/Summit-1240834445)
- Windhawk theme authors and [ramensoftware](https://github.com/ramensoftware/windhawk-mods)
- Fonts inside the app: Departure Mono, Monocraft, VT323, Pixelify Sans, Quicksand, Geist Mono and JetBrains Mono (SIL Open Font License), Font Awesome Free (SIL OFL, icons CC BY 4.0) and Electroharmonix by Ray Larabie (public domain). Licences are in [assets/fonts](assets/fonts).

Nihonium is not made or endorsed by Rainmeter, Windhawk or Microsoft.

© 2026 hxypa. All rights reserved.