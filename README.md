<img src="docs/icon.png" width="96" alt="Notch Shelf icon">

# Notch Shelf

A shelf for screenshots and files that lives in the MacBook notch. Move the pointer to the notch and it opens.

Works on macOS 12 or later, on Apple silicon and Intel Macs. On a screen without a notch it shows a small black pill instead.

## What it does

- **Catches new screenshots.** A small picture rises into the notch, and the screenshot moves from your Desktop to the shelf.
- **Holds files.** Drag a file towards the notch, drop it on the island and choose:
  - **Cut** moves the file to the shelf and deletes the original.
  - **Copy** keeps the original where it is. This is also what happens if you don't choose within 15 seconds.
- **Gives them back.** Drag anything from the shelf into an app or folder. Once used, it leaves the shelf.
- **Remembers.** Everything is still there after a restart.
- **Looks the way you like.** Right-click the island and choose **Settings** for the language (English, Czech or Spanish), a dark or light island, and a colored halo around the notch.
- **Stays out of games.** The island hides while a game is full screen: anything from Steam, or an app marked as a game.

On the shelf, double-click an item to open it, click × to remove it, or right-click it for more. The menu bar icon has the settings, including **Open at Login**.

## Install

1. Unzip `Notch Shelf.zip` and move **Notch Shelf** to Applications.
2. Open it. macOS blocks it the first time, because the app is not notarized by Apple.
3. Go to **System Settings → Privacy & Security**, scroll down and click **Open Anyway** (in Czech: **Nastavení systému → Soukromí a zabezpečení → Přesto otevřít**).
4. Allow access to the Desktop folder, so it can see new screenshots.

To update, quit the old version, replace the app and open the new one. macOS may ask for the same permissions again.

## Good to know

- After a screenshot is caught, or a file is cut, the shelf holds the only copy. An original is deleted only once the shelf's copy is saved and identical.
- Removed items go to the Trash. So do items you dragged out, an hour later, when the receiving app has surely read them.
- Pictures that were already on your Desktop are never touched.
- macOS holds each screenshot for about 5 seconds while it shows a preview in the corner. **Instant Screenshots** in the menu turns that preview off. If you drag the preview somewhere yourself, the shelf leaves that screenshot alone.
- Screenshots copied only to the clipboard are not caught. Folders and apps can't be put on the shelf yet.
- Dragging a file to the very top edge of the screen can open Mission Control. The island opens before you get there, so drop the file on it.

## Problems

Right-click an empty part of the open island and choose **Show Log File**. The log is at `~/Library/Logs/Notch Shelf.log`, and the shelf's files are in `~/Library/Application Support/Notch Shelf`.

## Development

Written in Rust, using Apple's own frameworks.

| File | What it does |
| --- | --- |
| `src/store.rs` | What is on the shelf and how it is saved. New kinds of item, such as apps, start with `Kind` here. |
| `src/watcher.rs` | Notices new screenshots. |
| `src/games.rs` | Decides when a full-screen game hides the island. |
| `src/lang.rs` | Every text in every language, and the halo colors. |
| `src/layout.rs` | Sizes and positions. |
| `src/mac/mod.rs`, `views.rs` | The windows, tiles, buttons and menus. |
| `src/mac/settings.rs`, `look.rs` | The Settings window, and the theme and halo it controls. |
| `src/mac/anim.rs` | Motion. |
| `src/mac/system.rs` | Screenshot settings, drags, log and login item. |
| `cross/` | Lets the app be built without a Mac. |

`cargo test` runs the logic tests on any system. `./build.sh` makes `dist/Notch Shelf.zip`; the top of that file lists what it needs.

`main` holds finished versions, each with a tag. New work happens on `test-branch`.
