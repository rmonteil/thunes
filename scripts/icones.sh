#!/usr/bin/env bash
# Régénère toutes les icônes de Thunes depuis la source unique src-tauri/icons/icon.svg.
# Prérequis : pnpm install, et python3 avec cairosvg (pip install cairosvg) pour les petites tailles.
set -euo pipefail
cd "$(dirname "$0")/.."
src=src-tauri/icons/icon.svg
pnpm tauri icon "$src"
rm -rf src-tauri/icons/android src-tauri/icons/ios
for s in 16 24 48 256; do
  python3 -c "import cairosvg,sys; cairosvg.svg2png(url=sys.argv[1], write_to=sys.argv[2], output_width=int(sys.argv[3]), output_height=int(sys.argv[3]))" \
    "$src" "src-tauri/icons/${s}x${s}.png" "$s"
done
cp "$src" static/logo.svg
echo "Icônes régénérées depuis $src"
