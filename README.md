# Eden Deck

A small controller-driven front end for the [Eden](https://git.eden-emu.dev/eden-emu/eden) emulator, made for Steam Deck.

Opening the app shows a console-style home screen: a row of games (recent first), a dock with
**All games**, **Open Eden**, **Rescan**, **Update** and **Exit**, and a **Settings** button in the corner
(or press **Y**). Press **A** to play. In game, **Select + Start** pauses and slides in Quick
Access: the main controls, then pages for **Performance**, **Game tools**, **Controller** and
**Settings** (**B** goes back). **Home** there returns to your games with the current one still paused.

The interface is drawn in software and uses the Inter typeface (see `assets/FONT-LICENSE.txt`).

Artwork is taken from, in order: an image with the same name as the game (beside it, or in
`~/.config/eden-deck/covers/`); the game's own icon, once Eden has listed it (open Eden once); or the
official eShop icon, downloaded automatically. Downloads are matched by title ID, or else by the
exact game name, using the community [titledb](https://github.com/blawar/titledb) list (about 26 MB
the first time). Matching happens on the Deck. Games without art show their initial.

Press **Start** on a game to manage it. **Hide from home** takes it off the home screen and Quick
Access without deleting anything; it stays in **All games**, where **Start** can show it again.

- **Quick Access:** resume, home, quit and volume up front; screenshot, dock/undock, filter, GPU
  mode, speed limit, frame generation and restart under **Game tools**.
- **Settings:** speed limit, volume, where Eden is and frame generation setup.
- **Performance:** every video setting: FSR super resolution (one setting for FSR 1 upscaling:
  **Native** 1x, **Quality** 0.75x, **Performance** 0.5x), resolution, scaling filter, FSR sharpness,
  anti-aliasing, console mode, V-Sync, GPU accuracy, async shaders, VRAM usage and frame generation.
  These apply the next time a game starts, except frame generation.
- **Frame generation:** uses [lsfg-vk](https://lsfg-vk.dev) 2.0, because Eden's own is Android-only.
  **Settings > Frame gen setup** downloads the official build (checksum verified) into `~/.local`,
  or leaves an existing install alone. Also buy and install Lossless Scaling on Steam and pick its
  `lsfg-vk` branch (Properties > Betas). Then choose 2x, 3x or 4x on the Performance page, or with the
  **Frame gen** button under Game tools while a game runs. It switches without a restart, except for a
  game started before you first used frame generation. Eden Deck keeps its own lsfg-vk settings in
  `~/.config/eden-deck/lsfg-vk.toml`; once used, they replace other lsfg-vk profiles for Eden.
- **Controller:** shows the controller detected. **Button setup** is
  **Automatic** (before a game, if player 1 is bound to a different controller than the one you are
  using, it is set up for yours; a swapped A/B layout is kept), **Leave as is**, or one of your saved
  Eden input profiles (applied exactly as saved). Also player 1's controller type, A/B and X/Y swap, vibration,
  vibration strength and motion controls. These also apply the next time a game starts. Button
  remapping of single buttons is done in Eden. Players 2 and up are not changed.

Quick Access sends Eden's **default** keyboard shortcuts, so rebinding them in Eden breaks those
tiles. Settings are written to `~/.config/eden/qt-config.ini`; the original is kept beside it as
`qt-config.ini.eden-deck.bak`. A game's own per-game settings in Eden take priority.

## Set up on the Deck

1. Set up Eden on its own first (keys, firmware, controller) and check a game runs.
2. Put the Eden AppImage in `~/Applications` and games in `~/Emulation/roms/switch`
   (the EmuDeck layout; SD cards with the same folders are found too).
3. Make `eden-deck-x86_64.AppImage` executable.
4. In Desktop Mode, use Steam > Add a Non-Steam Game, then run it from Gaming Mode.
   Choose a gamepad controller layout.

## Working with Eden

Before starting Eden, Eden Deck turns off Eden's "Are you sure you want to close?" question
(`confirmStop`), since it would be hidden behind Eden Deck; Eden Deck asks for itself. A portable
Eden (a `user` folder beside the AppImage) is detected.

## Finding games, updates and DLC

Eden Deck searches `Emulation/roms/switch` and `Games/switch`, then the rest of your home folder and
SD cards for `.nsp` and `.xci` files, loose or in folders (hidden and Steam folders are skipped).
Only games appear in the list. Updates and DLC are told apart by title ID, from the file name or the
ticket inside the NSP.

Their folders are added to Eden's settings (with a backup), so Eden lists your games and loads
updates and DLC without installing them. This happens while Eden is closed. Run Eden once first so
its settings file exists. Updates or DLC lying loose directly in your home folder or on a card's top
level are not loaded: put them in a folder.

## Finding Eden

Eden Deck uses the AppImage you chose, or looks for `Eden*.AppImage` in `~/Applications`, then
`~/Downloads` and `~/Emulation/tools`. If there is none it asks, with a file browser. Change it later
under **Settings > Eden AppImage**.

## Other locations

Optional, in `~/.config/eden-deck/config.toml`:

```toml
eden = "~/Applications/Eden.AppImage"
game_dirs = ["/run/media/deck/MyCard/switch"]
eden_config = "~/.config/eden/qt-config.ini"
```

## Build

Needs Rust, pkg-config and the SDL2 development package.

```sh
cargo run --release
```

Pushing this folder to GitHub as its own repository builds the AppImage
(Actions > latest run > `eden-deck-appimage`).

On a Steam Deck, `bash build.sh` gets the latest code, builds it in a Distrobox container and replaces
`~/Applications/eden-deck-x86_64.AppImage`.

**Update** on the home screen opens a sign-in screen for your GitHub username and token. Click or
select a box and type (Steam + X opens the on-screen keyboard), or use **Paste** or Ctrl+V. **Update now** then runs the same
script from `~/eden-deck` (or `source_dir` in `config.toml`) and logs to
`~/.local/state/eden-deck/update.log`. Exit and reopen when it finishes.

The sign-in is kept in `~/.config/eden-deck/github`, readable only by your user but not encrypted.
Use a fine-grained token that can only read this repository.

## Controls

| Controller | Keyboard | Action |
| --- | --- | --- |
| Select + Start | F1 | Open / close dashboard |
| D-pad, left stick | Arrows | Move, change a setting |
| L1 / R1 | Page Up / Down | Switch tab; jump along games |
| Start | F3 | Manage the highlighted game |
| Y | F2 | Settings |
| A | Enter | Choose |
| B | Esc | Back |

**Mouse and touchscreen:** click anything to choose it. Right-click a game to manage it; right-click
elsewhere to go back. The wheel moves along games and lists. While a game is running, Eden has the
keyboard and mouse, so use Select + Start to open Quick Access.
