# Litematica for Horizon

Load, place and build from schematics: ghost blocks, material lists, a verifier, and saving your own builds.

This is an unofficial port of the Fabric mod **[Litematica](https://modrinth.com/mod/litematica)** by **masa and sakura-ryoko** to [Horizon](https://playhorizon.dev), the Rust rewrite of Minecraft: Java Edition. The idea, the design and the original code are theirs. They don't make, endorse or support this port, so please report problems with it [here](https://github.com/ItsTheLemon/horizon-litematica/issues) and not to them.

| The original mod | |
| --- | --- |
| Download (Fabric) | <https://modrinth.com/mod/litematica> |
| Source code | <https://github.com/sakura-ryoko/litematica> |

![A cottage schematic as ghost blocks](screenshots/ghost.jpg)

> **Multiplayer:** Easy place helps you place blocks and starts off. Some servers don't allow it, so check the rules first.

## What it does

- **See the build before you build it.** Schematics show as ghost blocks, with colours for missing, wrong and extra blocks.
- **Place, move, rotate and mirror** any number of schematics, and show them one layer at a time.
- **Material list** with what is needed, what you have and what is missing.
- **Schematic verifier** that finds every wrong block.
- **Save your own builds** from an area selection, and read the common schematic formats.
- **The original's menus, hotkeys and files.** Your `.litematic` files, settings and placements from Fabric work.

## How to use it

Press **M** for the main menu and **M + C** for the settings. Put schematics in the `schematics` folder of the game. A stick is the tool item.

## Screenshots

All taken in game with this port.

| ![Wrong blocks turn pink](screenshots/front.jpg) |
| --- |
| Wrong blocks turn pink |
| ![The material list](screenshots/materials.jpg) |
| The material list |
| ![The main menu](screenshots/menu.jpg) |
| The main menu |
| ![The settings screen](screenshots/config.jpg) |
| The settings screen |

## Good to know

- Ghost blocks do not show while a shader pack is on.
- Changing *debugHudMode* needs a restart.
- Ender chests are only counted in singleplayer.
- *renderAoModernEnable* has no effect.

## Install

You need **Horizon Nightly 2026-12-24 (`ee172b7`) for Minecraft 26.4.1**. The mod hooks into the game's own code, so each release works on the exact Horizon build it names.

1. Download `litematica-0.29.2-h1.hmod` from the [latest release](https://github.com/ItsTheLemon/horizon-litematica/releases/latest).
2. Put it in the `horizon-native-mods` folder of your instance and turn it on in the Horizon launcher.
3. Start the game. The launcher builds the mod and asks you to allow native code. Native mods run with your user rights, so only allow ones you trust. All the source is here to read.

To build it from this folder: `horizon-launcher native-build path/to/horizon-litematica`

## Credits and licence

- **Litematica** by masa and sakura-ryoko, LGPL-3.0. 
- **MaLiLib** by masa and sakura-ryoko ([LGPL-3.0](https://github.com/sakura-ryoko/malilib)), ported along with it.
- Horizon port by [ItsTheLemon](https://github.com/ItsTheLemon), written with the help of AI (Claude).

This port is released under **LGPL-3.0**, the original's licence: [LICENSE](LICENSE). Bundled libraries keep their own: [LICENSE-malilib](LICENSE-malilib). The icon is cut from a screenshot of this port and isn't the original's logo.

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
