#!/usr/bin/env bash
# Builds the Eden Deck AppImage on a Steam Deck and copies it to ~/Applications.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"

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
rm -rf AppDir
# appimagetool rejects a desktop file that only its owner can execute.
chmod 755 packaging/eden-deck.desktop
APPIMAGE_EXTRACT_AND_RUN=1 OUTPUT=eden-deck-x86_64.AppImage ./linuxdeploy.AppImage \
    --appdir AppDir \
    --executable target/release/eden-deck \
    --desktop-file packaging/eden-deck.desktop \
    --icon-file packaging/eden-deck.png \
    --output appimage

mkdir -p "$HOME/Applications"
install -m 755 eden-deck-x86_64.AppImage "$HOME/Applications/"
echo "Done: $HOME/Applications/eden-deck-x86_64.AppImage"
