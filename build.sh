#!/usr/bin/env bash
# Updates the code, builds the Eden Deck AppImage and replaces the one in ~/Applications.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"

# Fetch the latest code first, then start over so a newer build.sh is the one that runs.
if [[ -z ${EDEN_DECK_BOX:-} && -z ${EDEN_DECK_UPDATED:-} && -d .git ]]; then
    # An earlier version of this script changed this file's permissions, which can block updates.
    git checkout --quiet -- packaging/eden-deck.desktop
    if ! git pull --ff-only; then
        # The Update button reports this, rather than rebuilding the old code.
        [[ -z ${EDEN_DECK_BUTTON:-} ]] || exit 3
        echo "Could not get updates. Building the code you already have." >&2
    fi
    # Do not pass legacy updater credentials or overrides into the build.
    unset EDEN_DECK_USER EDEN_DECK_TOKEN ${!GIT_CONFIG_@}
    EDEN_DECK_UPDATED=1 exec bash "$PWD/build.sh"
fi

# On SteamOS itself: hop into an Ubuntu container, so the system is left alone.
if [[ -z ${EDEN_DECK_BOX:-} ]]; then
    command -v distrobox >/dev/null || { echo "Distrobox is missing. Update SteamOS first." >&2; exit 1; }
    distrobox list | grep -qw edendeck || distrobox create --yes --name edendeck --image ubuntu:22.04
    exec distrobox enter edendeck -- env EDEN_DECK_BOX=1 bash "$PWD/build.sh"
fi

sudo apt-get update
sudo apt-get install -y build-essential curl file pkg-config libsdl2-dev
if [[ ! -x $HOME/.cargo/bin/cargo ]]; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
fi
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release --locked

curl -fL -o linuxdeploy.AppImage \
    https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage
chmod +x linuxdeploy.AppImage
# Clear out the previous build. A folder with the output's name is kept, but moved aside.
rm -rf AppDir
if [[ -d eden-deck-x86_64.AppImage ]]; then
    mv eden-deck-x86_64.AppImage "old-output-$(date +%s)"
fi
rm -f eden-deck-x86_64.AppImage
# appimagetool rejects a desktop file that only its owner can execute, so fix up a copy.
install -m 755 packaging/eden-deck.desktop target/eden-deck.desktop
APPIMAGE_EXTRACT_AND_RUN=1 OUTPUT=eden-deck-x86_64.AppImage ./linuxdeploy.AppImage \
    --appdir AppDir \
    --executable target/release/eden-deck \
    --desktop-file target/eden-deck.desktop \
    --icon-file packaging/eden-deck.png \
    --output appimage

# Swap the new file in with one rename, so a half-copied app is never left behind.
target="$HOME/Applications/eden-deck-x86_64.AppImage"
mkdir -p "$HOME/Applications"
if [[ -d $target ]]; then
    echo "$target is a folder. Rename it, then run this again." >&2
    exit 1
fi
install -m 755 eden-deck-x86_64.AppImage "$target.new"
mv -f "$target.new" "$target"
echo "Done: $target"
