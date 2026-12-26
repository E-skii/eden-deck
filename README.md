# Eden Deck

A small controller-driven front end for the [Eden](https://git.eden-emu.dev/eden-emu/eden) emulator, made for Steam Deck.

Opening the app shows a console-style home screen: a row of games (recent first), a dock with
**All games**, **Open Eden**, **Rescan**, **Update** and **Exit**, and a **Settings** button in the corner
(or press **Y**). Press **A** to play. In game, **Select + Start** pauses and slides in Quick
Access: the main controls, then pages for **Performance**, **Game tools**, **Controller** and
**Eden Deck settings** (**B** goes back). **Home** there returns to your games with the current one still paused.
**Settings** on the home screen (also the gear, or **Y**) opens a menu with **Gyro test and setup**,
**Controller**, **Performance**, **Audio setup** and **Eden Deck** preferences. The gyro test shows live
readings; it checks that the sensor works, not that a particular game uses it. It also shows what Eden
takes motion from, and **How to set up** gives the steps (also reached from **Controller**). If Eden's
direct access does not work, select **Motion server** on the gyro page. It installs
[SteamDeckGyroDSU](https://github.com/kmicki/SteamDeckGyroDSU) 2.1.1 (checksum verified, no password)
and, with **Deck gyro** off, **Automatic** button setup binds Eden to it at the next game start.
To remove it, run `~/sdgyrodsu/uninstall.sh`.
Highlight or hover a setting to see its function and usage in the left-side help card.

The interface is drawn in software and uses the Inter typeface (see `assets/FONT-LICENSE.txt`).

Artwork is taken from, in order: an image with the same name as the game (beside it, or in
`~/.config/eden-deck/covers/`); the game's own icon, once Eden has listed it (open Eden once); or the
official eShop icon, downloaded automatically. Downloads are matched by title ID, or else by the
exact game name, using the community [titledb](https://github.com/blawar/titledb) list (about 26 MB
the first time). Matching happens on the Deck. Games without art show their initial.

Press **Start** on a game to manage it. **Add to Steam** creates a game-specific shortcut that
launches Eden Deck with that game. The shortcut keeps Eden Deck running behind Eden, so **Select +
Start** still opens Quick Access. Steam must be running to add the shortcut; Gaming Mode already
meets this requirement.

**Hide from home** takes a game off the home screen and Quick Access without deleting anything; it
stays in **All games**, where **Start** can show it again.

- **Quick Access:** resume, home, quit and volume up front; screenshot, dock/undock, filter, GPU
  mode, speed limiter on/off, frame generation and restart under **Game tools**. After a shortcut the menu returns.
- **Eden Deck settings:** UI sounds and volume, audio output setup and test tone, launching the last
  game on startup, pausing in Quick Access, Steam shortcut artwork, Eden's AppImage and frame-generation
  setup. **Eden emulator settings** is a separate option at the bottom.
- Highlight or hover any setting to see an explanation in the left-side help card.
- **Performance:** every video setting: FSR super resolution (one setting for FSR 1 upscaling:
  **Native** 1x, **Quality** 0.75x, **Performance** 0.5x), resolution, scaling filter, FSR sharpness,
  anti-aliasing, console mode, V-Sync, GPU accuracy, async shaders, VRAM usage, speed limit, CPU clock and
  accuracy, shader cache, texture decoding and frame generation. Each row says when it takes effect.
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
  vibration strength and motion controls. **Automatic** also binds motion: in Gaming Mode, buttons
  come from Steam's gamepad and gyro from the Deck's own controller. A motion server (cemuhook)
  already chosen in Eden is kept. In Gaming Mode the Deck's gyro also needs **Controller > Deck gyro**,
  which is off by default; turn it off again if frame rate drops. These also apply the next time a game starts. Button
  remapping of single buttons is done in Eden. Players 2 and up are not changed.

Quick Access sends Eden's **default** keyboard shortcuts, so rebinding them in Eden breaks those
tiles. Eden emulator settings are written to `~/.config/eden/qt-config.ini`; the original is kept
beside it as `qt-config.ini.eden-deck.bak`. Eden Deck's own preferences are stored separately in
`~/.config/eden-deck/preferences.toml`. A game's own per-game settings in Eden take priority.

## Install on Steam Deck

1. Switch to Desktop Mode and open Konsole.
2. Clone the public repository and run the installer:

   ```sh
   git clone https://github.com/E-skii/eden-deck.git ~/eden-deck
   cd ~/eden-deck
   bash build.sh
   ```

   The script sets up a Distrobox build environment and installs the finished app at
   `~/Applications/eden-deck-x86_64.AppImage`.
3. Install and configure Eden separately. Put its AppImage in `~/Applications`, open Eden once,
   and confirm your setup works.
4. Add games to `~/Emulation/roms/switch` (the EmuDeck layout; matching SD card folders are detected).
5. In Desktop Mode, add `~/Applications/eden-deck-x86_64.AppImage` to Steam as a non-Steam game.
   Choose a gamepad controller layout, then launch it in Gaming Mode.
6. Eden Deck will ask you to locate Eden if it cannot find it. Choose a game and press **A**.

To update later, use **Update** on the home screen. It fetches public `main` without asking for a
GitHub username or token, then builds a replacement AppImage. Exit and reopen Eden Deck when it
reports that the update finished.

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

```sh
cargo run --release
```

On a Steam Deck, `bash build.sh` builds the AppImage in a Distrobox container and replaces
`~/Applications/eden-deck-x86_64.AppImage`.

**Update** on the home screen fetches the public `main` branch and runs the build script from
`~/eden-deck` (or `source_dir` in `config.toml`). It does not ask for or use a GitHub username or
token. The log is at `~/.local/state/eden-deck/update.log`; exit and reopen when it finishes.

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
