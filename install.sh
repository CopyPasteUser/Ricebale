#!/usr/bin/env bash
set -euo pipefail
dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
root="${CARGO_HOME:-$HOME/.cargo}"
mode="system"
[[ "${1:-}" == "--user" ]] && mode="user"
if [[ "$mode" == "user" ]]; then
    bindir="$HOME/.local/bin"
else
    bindir="/usr/local/bin"
fi
if [ -f "$dir/Cargo.toml" ]; then
    cargo build --manifest-path "$dir/Cargo.toml" --locked --release
    src="$dir/target/release/ricebale"
else
    src="$dir/ricebale"
fi
if [[ "$mode" == "user" || "${EUID:-$(id -u)}" -eq 0 ]]; then
    mkdir -p "$bindir"
    install -m755 "$src" "$bindir/ricebale"
else
    sudo install -m755 "$src" "$bindir/ricebale"
fi
if [[ "$mode" == "system" && -d "$root/bin" ]]; then
    ln -sf "$bindir/ricebale" "$root/bin/ricebale"
fi
data="${XDG_DATA_HOME:-$HOME/.local/share}"
icons="$data/icons/hicolor"
mkdir -p "$data/applications" "$icons/scalable/apps"
sed "s|^Exec=ricebale|Exec=$bindir/ricebale|" "$dir/packaging/ricebale.desktop" > "$data/applications/ricebale.desktop"
install -m644 "$dir/assets/icons/ricebale.svg" "$icons/scalable/apps/ricebale.svg"
for size in 16 24 32 48 64 128 256; do
    mkdir -p "$icons/${size}x${size}/apps"
    install -m644 "$dir/assets/icons/ricebale-$size.png" "$icons/${size}x${size}/apps/ricebale.png"
done
command -v update-desktop-database >/dev/null && update-desktop-database "$data/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$icons" || true
echo "Installed RiceBale to $bindir/ricebale"
