#!/usr/bin/env bash
# Remove o Rabbit Droid instalado pelo instalar.sh. Os dispositivos (~/.android/avd) não são tocados.
#
#   ./desinstalar.sh               remove de ~/.local
#   sudo ./desinstalar.sh --sistema    remove de /usr/local
set -euo pipefail
if [[ "${1:-}" == "--sistema" ]]; then
  prefixo="/usr/local"
else
  prefixo="${XDG_DATA_HOME:-$HOME/.local/share}"
  prefixo="${prefixo%/share}"
fi
rm -f "$prefixo/bin/rabbit-droid" \
  "$prefixo/share/applications/rabbit-droid.desktop" \
  "$prefixo/share/metainfo/rabbit-droid.metainfo.xml"
for n in 48 128 256 512; do rm -f "$prefixo/share/icons/hicolor/${n}x${n}/apps/rabbit-droid.png"; done
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$prefixo/share/applications" || true
echo "Rabbit Droid removido de $prefixo. Seus dispositivos em ~/.android/avd continuam lá."
