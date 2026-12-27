# Notch Shelf

A shelf for screenshots and files that lives in the MacBook notch. macOS 12 or later.

- `src/store.rs`: what is on the shelf, saved in `~/Library/Application Support/Notch Shelf`. New kinds of item (such as apps) start with `Kind` here.
- `src/watcher.rs`: notices new screenshots.
- `src/games.rs`: decides when a full-screen game hides the island.
- `src/layout.rs`: sizes and positions.
- `src/mac/`: windows and tiles (`mod.rs`, `views.rs`), motion (`anim.rs`), macOS settings, log and login item (`system.rs`).

New screenshots are moved from the screenshots folder to the shelf; dropped files are cut or copied, as chosen in the island (copied if there is no answer within 15 seconds). The island hides while a game is full screen. A screenshot dragged from the corner preview stays where it was dropped.

Dragging something out removes it from the shelf. Its copy goes to the Trash an hour later, once the receiving app has surely read it.

`cargo test` runs the logic tests on any system. `./build.sh` makes `dist/Notch Shelf.zip`; its header lists what it needs.

The app is signed ad hoc, not notarized, so macOS asks before the first launch, and may ask for folder access again after an update.
