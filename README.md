<img src="icon.png" width="96" align="right" alt="">

# Litematica for Horizon

**Load, place and build from schematics: ghost blocks, material lists, a verifier, and saving your own builds.**

A port of the Fabric mod [Litematica](https://modrinth.com/mod/litematica) by **masa and sakura-ryoko** to [Horizon](https://playhorizon.dev), the Rust rewrite of Minecraft: Java Edition.

**This is a 1:1 port, not a lookalike.** It is translated from the original mod's own source code, not a new mod inspired by it. The goal is that you get the same mod people play on Fabric: the same features, the same screens and the same settings. Anything that still differs is listed under [Differences from the Fabric mod](#differences-from-the-fabric-mod).

![A house schematic shown as ghost blocks](screenshots/schematic.gif)

## Download

| Minecraft | Made for | Release | File |
| --- | --- | --- | --- |
| **26.4.1** | Horizon Nightly 2026-12-25 (`0342a42`) | [0.29.2-h4](https://github.com/ItsTheLemon/horizon-litematica/releases/tag/v0.29.2-h4) | [litematica-0.29.2-h4.hmod](https://github.com/ItsTheLemon/horizon-litematica/releases/download/v0.29.2-h4/litematica-0.29.2-h4.hmod) |
| **26.4.1** | Horizon Nightly 2026-12-24 (`ee172b7`) | [0.29.2-h2](https://github.com/ItsTheLemon/horizon-litematica/releases/tag/v0.29.2-h2) | [litematica-0.29.2-h2.hmod](https://github.com/ItsTheLemon/horizon-litematica/releases/download/v0.29.2-h2/litematica-0.29.2-h2.hmod) |
| **26.3** | Horizon Nightly 2026-12-20 (`c666da0`) | [0.29.2-26.3-h2](https://github.com/ItsTheLemon/horizon-litematica/releases/tag/v0.29.2-26.3-h2) | [litematica-0.29.2-26.3-h2.hmod](https://github.com/ItsTheLemon/horizon-litematica/releases/download/v0.29.2-26.3-h2/litematica-0.29.2-26.3-h2.hmod) |

Pick the file for the Horizon build you play on. Each file works only on the build it names.

**About the 26.3 file:** Horizon's launcher builds native mods only for the newest Nightlies, which are all Minecraft 26.4.1 (checked on 24 December 2026). The 26.3 file is for people who run their own developer build of Nightly 2026-12-20. With the normal launcher, take the 26.4.1 file.

## About

Building from a picture or a video is slow. You count blocks, look away, lose your place, and find a mistake three layers later. Litematica puts the plan into your world, so you build on top of it.

You load a schematic file, which is a saved build, and it stands in front of you as ghost blocks. As you place real blocks, the matching ghosts disappear. Blocks you got wrong get a red tint, and blocks that should not be there get a pink one. A list tells you how many of each item you still need. You can also mark your own builds and save them as files to share or to build again.

## Features

- **Ghost blocks.** A loaded schematic shows in the world at its real size, with its block entities and entities. You can hide the blocks and keep only the colors, or make the ghosts see-through.
- **Colors for mistakes.** Missing blocks are tinted blue, wrong blocks red, right blocks in a wrong state orange, and extra blocks pink. You can change each color and switch each kind off.
- **Placements.** Put any number of schematics in the world, or one schematic many times. Move, rotate, mirror, lock, disable or remove each one. Parts of a schematic have their own settings.
- **Layers.** Show only one layer, a range of layers, or everything above or below a height. Page Up and Page Down step through them, along any of the three axes.
- **Material list.** Shows every item a schematic needs, how many you carry, and how many are missing. Shulker boxes and bundles you carry are counted too. You can pin the list to the screen or write it to a file.
- **Schematic verifier.** Compares a finished build with the schematic and lists wrong, missing and extra blocks. Select an entry to see markers at those places in the world.
- **Pick block.** Middle click on a ghost block takes the right item into your hand. In creative it gives you the item. In survival it takes it from your inventory. A setting limits which hotbar slots it may use.
- **Easy place.** With this mode on, you hold the use key and look at ghost blocks, and the right block goes in the right spot with the right direction. It starts off.
- **Save your own builds.** Hold a stick and click two corners to mark an area. Then save it as a `.litematic` file. An area can have several boxes.
- **Common file types.** Loads `.litematic`, `.schem`, `.schematic` and vanilla structure `.nbt` files. The Schematic Manager can convert and export them.
- **Creative tools.** In creative mode you can paste a schematic, fill, replace, delete or move an area, and clone a selection. On servers these use commands, so you need the right to run them. If the server has Servux, they can go through that.
- **Block info.** Hold I while you look at a block to compare the schematic's block with the real one. Containers show their contents.

## Getting started

1. Put the mod in your mods folder and start the game once. It makes a `schematics` folder in your game folder.
2. Put a schematic file, such as a `.litematic`, into the `schematics` folder.
3. Join a world and press **M**, then click *Load Schematics*. Pick your file and click *Load Schematic*. It appears where you stand.
4. Press **M + P** to see your placements. Click *Configure* to move, rotate or mirror it.
5. Build over the ghost blocks. Press **M + L** for the list of materials.
6. To save a build, press **M** and set the tool mode to *Area Selection*. Hold a stick, left click one corner and right click the other, then press **Ctrl + Alt + S**.

## Screenshots

Taken in game with this port, on Minecraft 26.4.1.

![The schematic where you want to build it](screenshots/house.jpg)
*The schematic where you want to build it*

![Blocks that don't belong turn pink](screenshots/front.jpg)
*Blocks that don't belong turn pink*

![The material list](screenshots/materials.jpg)
*The material list*

![The main menu](screenshots/menu.jpg)
*The main menu*

![The settings screen](screenshots/config.jpg)
*The settings screen*

## Keys

| Action | Default | What it does |
| --- | --- | --- |
| openGuiMainMenu | `M` | Opens the main menu. |
| openGuiSettings | `M + C` | Opens the settings. |
| openGuiSchematicPlacements | `M + P` | Opens the list of placements. |
| openGuiMaterialList | `M + L` | Opens the material list of the selected placement. |
| openGuiSchematicVerifier | `M + V` | Opens the verifier of the selected placement. |
| openGuiSelectionManager | `M + S` | Opens the area selections. |
| openGuiAreaSettings | `Numpad *` | Opens the editor of the selected area. |
| openGuiPlacementSettings | `Numpad -` | Opens the settings of the selected placement. |
| toggleAllRendering | `M + R` | Shows or hides everything the mod draws. |
| toggleSchematicRendering | `M + G` | Shows or hides the schematics. |
| layerNext / layerPrevious | `Page Up` / `Page Down` | Moves the shown layer. |
| layerModeNext / layerModePrevious | `M + Page Up` / `M + Page Down` | Changes the layer mode. |
| pickBlockFirst | `Middle click` | Takes the item of the ghost block you look at. |
| pickBlockToggle | `M + Middle click` | Switches the schematic pick block on or off. |
| easyPlaceUseKey | `Right click` | Places blocks while easy place mode is on. |
| easyPlaceToggle | `not set` | Switches easy place mode on or off. |
| toolPlaceCorner1 / toolPlaceCorner2 | `Left click` / `Right click` | Sets the two corners while you hold the tool item. |
| toolSelectElements | `Middle click` | Selects a box, corner or placement while you hold the tool item. |
| operationModeChangeModifier | `Left Ctrl` | Hold it and scroll with the tool item to change the tool mode. |
| selectionNudgeModifier | `Left Alt` | Hold it and scroll with the tool item to move the selection or placement. |
| addSelectionBox | `M + A` | Adds a box to the area. |
| saveAreaAsSchematicToFile | `Left Ctrl + Left Alt + S` | Saves the selected area to a file. |
| executeOperation | `not set` | Runs the paste, fill, replace or delete tool. Set a key before you use those. |
| renderInfoOverlay | `I` | Hold it to see block info. |
| renderOverlayThroughBlocks | `Right Ctrl` | Hold it to see the colors through walls. |
| toolEnabledToggle | `M + T` | Switches the tool item on or off. |
| rerenderSchematic | `F3 + M` | Draws the schematics again. |

## Commands

| Command | What it does |
| --- | --- |
| `#pm ci` | Shows facts about the schematic in the chunk you stand in. You can add a chunk x and z. |
| `#pm rb` | Builds the ghost blocks of that chunk again. |
| `#pm help` | Shows the help. All three are typed in the chat and are not sent to the server. |

## Settings

<details>
<summary><b>Generic</b> (19)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| easyPlaceMode | off | Places the schematic's block when you use an item on a ghost block. |
| easyPlaceHoldEnabled | on | Lets you hold the use key in easy place mode, so you need not click for every block. |
| easyPlaceFirst | on | Places the closest ghost block you look at first. Off places the furthest one first. |
| easyPlaceProtocolVersion | Auto | How block directions are sent to the server. *Auto* picks what the server knows. |
| easyPlaceVanillaReach | off | Uses the normal reach, for servers that refuse far blocks. |
| easyPlaceSwapInterval | 0 | Milliseconds to wait between taking an item and placing it. Raise it if you have a high ping. |
| placementRestriction | off | Stops you from placing a wrong item or a block in a wrong place. |
| pickBlockEnabled | on | Allows pick block on ghost blocks. |
| pickBlockableSlots | 1,2,3,4,5 | The hotbar slots pick block may use. |
| pickBlockShulkers | off | If the item is only in a shulker box you carry, takes the box into your hand. |
| highlightBlockInInventory | off | Marks the item of the ghost block you look at in your inventory. |
| layerModeFollowsPlayer | off | The shown layer moves up and down with you. |
| materialListIgnoreState | off | Counts a block as done even if its state is wrong. |
| materialListCountEnderCache | off | Counts items in your ender chest. Singleplayer only. |
| pasteReplaceBehavior | None | Which blocks that are already there a paste may replace: None, All or With non-air. |
| signTextPaste | on | Fills in the schematic's text when you place a sign. |
| entityDataSync | off | Asks a server with Servux for the contents of containers and other data. |
| toolItem | minecraft:stick | The item that works as the tool. |
| customSchematicBaseDirectoryEnabled | off | Uses the folder from *customSchematicBaseDirectory* for schematics. |

</details>

<details>
<summary><b>Info Overlays</b> (6)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| blockInfoLinesEnabled | on | Shows small text lines about the block you look at. |
| blockInfoOverlayEnabled | on | Allows the block info you get with the I key. |
| infoHudAlignment | Bottom Right | Where the pinned material list goes. |
| materialListHudMaxLines | 10 | How many items the pinned list shows. |
| verifierOverlayEnabled | on | Shows the verifier's markers in the world. |
| statusInfoHud | off | Always shows the layer mode and what is hidden. |

</details>

<details>
<summary><b>Visuals</b> (8)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| enableRendering | on | The main switch for all drawing. |
| enableSchematicBlocksRendering | on | Draws the ghost blocks. Off leaves only the colors. |
| enableSchematicOverlay | on | Draws the colors for missing, wrong and extra blocks. |
| renderBlocksAsTranslucent | off | Makes the ghost blocks see-through. |
| ghostBlockAlpha | 0.5 | How solid see-through ghost blocks look, from 0 to 1. |
| schematicOverlayRenderThroughBlocks | off | Shows the colors through walls. |
| ignoreExistingFluids | off | Does not count water and lava as extra or wrong blocks. |
| renderSchematicEntities | on | Draws the schematic's entities. |

</details>

<details>
<summary><b>Colors</b> (4)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| schematicOverlayColorMissing | #2C33B3E6 (blue) | The tint for missing blocks. |
| schematicOverlayColorWrongBlock | #4CFF3333 (red) | The tint for wrong blocks. |
| schematicOverlayColorWrongState | #4CFF9010 (orange) | The tint for right blocks in a wrong state. |
| schematicOverlayColorExtra | #4CFF4CE6 (pink) | The tint for extra blocks. |

</details>

<details>
<summary><b>More options are in the game (M + C), in the tabs Generic, Info Overlays, Visuals, Colors and Hotkeys</b> (1)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| layerSetHere, schematicPlacementRotation and other hotkeys | not set | Many actions have a hotkey without a key. You can set them in the *Hotkeys* tab. |

</details>

## Differences from the Fabric mod

- Ghost blocks do not show while a shader pack is on.
- The one-block selection box that Simple mode starts with at 0, 0, 0 stays hidden until you set a corner. The Fabric mod draws it from the first start on.
- A change of *debugHudMode* only works after you restart the game.
- Items in ender chests are only counted in singleplayer.
- *renderAOModernEnable* has no effect.
- These options are in the list but do nothing in this port: *materialListContainerScan* with its two sub-options, *pickBlockIgnoreNbt*, *renderThreadNoTimeout*, *schematicOverlayEnableResorting*, *schematicVerifierUseBlockModels* and *debugLogging*.
- MaLiLib is built in. You do not install it on its own.

## Multiplayer

Easy place helps you place blocks and starts off. Some servers don't allow it, so check the rules first. Some servers may not allow some of these features, and an anticheat may flag them. Check the server's rules before you use it there.

## Questions

**Where do I put schematic files?**  
In the `schematics` folder of your game folder. The mod makes it on the first start.

**Can I use my Fabric files and settings?**  
Yes. Your `.litematic` files, settings and placements work here.

**Why can I not paste a schematic?**  
Pasting works in creative mode only, and *executeOperation* has no key at first. Set one in the *Hotkeys* tab, pick the tool mode *Paste Schematic in world*, hold the stick and press it.

**Is easy place allowed on servers?**  
That is up to the server. Easy place helps you place blocks, and some servers don't allow it. It starts off. Check the rules first.

## Install

1. Download the file for your Horizon build from the table at the top.
2. Put it in the `horizon-native-mods` folder of your instance and turn it on in the Horizon launcher.
3. Start the game. The launcher builds the mod and asks you to allow native code. Native mods run with your user rights, so only allow ones you trust. All the source is here to read.

**Build it yourself:** `horizon-launcher native-build path/to/horizon-litematica`. The `main` branch is for Minecraft 26.4.1, and the [`mc-26.3`](https://github.com/ItsTheLemon/horizon-litematica/tree/mc-26.3) branch is for 26.3.

## Credits

The idea, the design and the original code of Litematica belong to **masa and sakura-ryoko**. They don't make, endorse or support this port, so please report its problems [here](https://github.com/ItsTheLemon/horizon-litematica/issues) and not to them.

- Original mod: [Modrinth](https://modrinth.com/mod/litematica), [source code](https://github.com/sakura-ryoko/litematica), LGPL-3.0
- MaLiLib: by masa and sakura-ryoko, [LGPL-3.0](https://github.com/sakura-ryoko/malilib), ported along with it
- Horizon port: [ItsTheLemon](https://github.com/ItsTheLemon), written with the help of AI (Claude)

## Licence

LGPL-3.0, the same as the original: [LICENSE](LICENSE). Bundled libraries keep their own: [LICENSE-malilib](LICENSE-malilib). The icon is cut from a screenshot of this port and isn't the original's logo.

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
