#!/usr/bin/env bash
set -euo pipefail
dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
root="${CARGO_HOME:-$HOME/.cargo}"
if [ -f "$dir/Cargo.toml" ]; then
    cargo install --path "$dir" --locked --force --root "$root"
else
    # A release archive holds the finished program instead of the source.
    mkdir -p "$root/bin"
    install -m755 "$dir/ricebale" "$root/bin/.ricebale.new"
    mv -f "$root/bin/.ricebale.new" "$root/bin/ricebale"
fi
data="${XDG_DATA_HOME:-$HOME/.local/share}"
icons="$data/icons/hicolor"
mkdir -p "$data/applications" "$icons/scalable/apps"
sed "s|^Exec=ricebale|Exec=$root/bin/ricebale|" "$dir/packaging/ricebale.desktop" > "$data/applications/ricebale.desktop"
install -m644 "$dir/assets/icons/ricebale.svg" "$icons/scalable/apps/ricebale.svg"
for size in 16 24 32 48 64 128 256; do
    mkdir -p "$icons/${size}x${size}/apps"
    install -m644 "$dir/assets/icons/ricebale-$size.png" "$icons/${size}x${size}/apps/ricebale.png"
done
command -v update-desktop-database >/dev/null && update-desktop-database "$data/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$icons" || true
echo "Installed RiceBale to $root/bin/ricebale"
