#!/usr/bin/env bash
# Instala o Rabbit Droid a partir do .tar.gz.
#
#   ./instalar.sh            só para você, em ~/.local (não pede senha)
#   sudo ./instalar.sh --sistema   para todos os usuários, em /usr/local
set -euo pipefail
aqui="$(cd "$(dirname "$0")" && pwd)"

if [[ "${1:-}" == "--sistema" ]]; then
  prefixo="/usr/local"
else
  prefixo="${XDG_DATA_HOME:-$HOME/.local/share}"
  prefixo="${prefixo%/share}"
fi
bin_dir="$prefixo/bin"
share="$prefixo/share"

echo "Instalando o Rabbit Droid em $prefixo"
install -Dm755 "$aqui/bin/rabbit-droid" "$bin_dir/rabbit-droid"
for n in 48 128 256 512; do
  install -Dm644 "$aqui/share/icons/hicolor/${n}x${n}/apps/rabbit-droid.png" "$share/icons/hicolor/${n}x${n}/apps/rabbit-droid.png"
done
install -Dm644 "$aqui/share/metainfo/rabbit-droid.metainfo.xml" "$share/metainfo/rabbit-droid.metainfo.xml"
# O menu de aplicativos nem sempre tem ~/.local/bin no PATH: o atalho usa o caminho completo.
sed "s|^Exec=rabbit-droid|Exec=$bin_dir/rabbit-droid|" "$aqui/share/applications/rabbit-droid.desktop" > "$aqui/.rabbit-droid.desktop"
install -Dm644 "$aqui/.rabbit-droid.desktop" "$share/applications/rabbit-droid.desktop"
rm -f "$aqui/.rabbit-droid.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$share/applications" || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f "$share/icons/hicolor" 2>/dev/null || true

echo
echo "Pronto. Abra \"Rabbit Droid\" no menu de aplicativos ou rode: rabbit-droid"
case ":$PATH:" in
  *":$bin_dir:"*) ;;
  *) echo "Aviso: $bin_dir não está no PATH. Adicione ao ~/.bashrc:  export PATH=\"$bin_dir:\$PATH\"" ;;
esac

# Verificações que evitam as falhas mais comuns na primeira abertura.
echo
if [[ ! -e /dev/kvm ]]; then
  echo "Atenção: /dev/kvm não existe. Ative a virtualização (VT-x/AMD-V) na BIOS e carregue o módulo:"
  echo "  sudo modprobe kvm_intel   # ou kvm_amd"
elif [[ ! -r /dev/kvm || ! -w /dev/kvm ]]; then
  echo "Atenção: seu usuário não tem acesso a /dev/kvm. Rode e depois saia e entre na sessão:"
  echo "  sudo usermod -aG kvm \"\$USER\""
else
  echo "KVM: ok"
fi
if [[ -z "${ANDROID_HOME:-}" && ! -d "$HOME/Android/Sdk" ]]; then
  echo "Android SDK não encontrado em ~/Android/Sdk. Instale o Android Studio ou defina ANDROID_HOME."
fi
echo "Para conferir tudo: rabbit-droid doctor"
