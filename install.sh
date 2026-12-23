#!/bin/sh
# Build hub and install it as ~/.local/bin/hub. Run as your normal user.
set -eu
cd "$(dirname "$0")" || exit 1
dest=${PREFIX:-$HOME/.local}/bin
cargo build --release --locked --quiet
mkdir -p "$dest"
# copy then rename, so a running hub keeps its old file
cp target/release/hub "$dest/.hub.new"
mv -f "$dest/.hub.new" "$dest/hub"
echo "installed to $dest/hub"
