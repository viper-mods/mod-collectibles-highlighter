#!/usr/bin/env sh
# Rebuilds esp_labels.gfx from Main.hx (needs Haxe 4, python3 and a VIper checkout in VIPER_DIR).
# Uncompressed AS3, 1920x1080, embedded DejaVu Sans Bold, pure axis-aligned drawRect quads (100% D3D12-safe).
set -eu
cd "$(dirname "$0")"
haxe -cp . -main Main -swf esp_labels.swf -swf-version 10 -D swf-header=1920:1080:30:000000 -D no-swf-compress \
  -D swf-script-timeout=5 --macro 'addGlobalMetadata("flash.Boot", "@:build(HudBuild.rootFields())", false)' "$@"
python3 -I "${VIPER_DIR:?set VIPER_DIR to a VIper checkout}/crates/viper/menu/swf2gfx.py" esp_labels.swf esp_labels.gfx
rm -f esp_labels.swf
printf 'esp_labels.gfx: %s bytes, header %s\n' "$(wc -c < esp_labels.gfx | tr -d ' ')" "$(head -c 3 esp_labels.gfx)"
