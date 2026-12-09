#!/usr/bin/env bash
# Empacota o Rabbit Droid para Linux (Ubuntu, Debian e derivados; x86_64 ou arm64).
#
# Gera em dist/:
#   rabbit-droid_<versão>_<arq-deb>.deb              pacote para `sudo apt install ./arquivo.deb`
#   rabbit-droid-<versão>-linux-<arq>.tar.gz         executável, atalho, ícones e instalar.sh
#   SHA256SUMS-linux.txt                             somas de verificação dos dois arquivos
#
# Variáveis opcionais:
#   VERSAO          versão no nome dos arquivos e no pacote (padrão: a do Cargo.toml)
#   PULAR_BUILD=1   usa o executável já compilado em target/release
#
# Precisa de: cargo, dpkg-deb (pacote dpkg, já vem no Ubuntu), tar, sha256sum.
set -euo pipefail

raiz="$(cd "$(dirname "$0")/.." && pwd)"
cd "$raiz"

versao_cargo="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
VERSAO="${VERSAO:-$versao_cargo}"
VERSAO="${VERSAO#v}"
alvo="${CARGO_TARGET_DIR:-target}"
bin="$alvo/release/rabbit-droid"
dist="$raiz/dist"

case "$(uname -m)" in
  x86_64 | amd64) arq="x86_64"; arq_deb="amd64" ;;
  aarch64 | arm64) arq="arm64"; arq_deb="arm64" ;;
  *) echo "Arquitetura $(uname -m) não suportada." >&2; exit 1 ;;
esac
# Versões de pré-lançamento (0.2.0-beta.1) viram 0.2.0~beta.1 no .deb, que o apt ordena antes da 0.2.0.
versao_deb="${VERSAO/-/\~}"
nome_tar="rabbit-droid-$VERSAO-linux-$arq.tar.gz"
nome_deb="rabbit-droid_${versao_deb}_${arq_deb}.deb"

passo() { printf '\n==> %s\n' "$*"; }

if [[ "${PULAR_BUILD:-0}" != "1" ]]; then
  passo "Compilando a versão otimizada"
  cargo build --release --locked
fi
if [[ ! -x "$bin" ]]; then
  echo "Executável não encontrado em $bin. Rode sem PULAR_BUILD=1 para compilar." >&2
  exit 1
fi

rm -rf "$dist/linux" "$dist/$nome_tar" "$dist/$nome_deb" "$dist/SHA256SUMS-linux.txt"
mkdir -p "$dist/linux"

# Arquivos comuns aos dois pacotes, no layout de /usr.
montar_usr() {
  local usr="$1"
  install -Dm755 "$bin" "$usr/bin/rabbit-droid"
  install -Dm644 packaging/linux/rabbit-droid.desktop "$usr/share/applications/rabbit-droid.desktop"
  for n in 48 128 256 512; do
    install -Dm644 "assets/linux/rabbit-droid-$n.png" "$usr/share/icons/hicolor/${n}x${n}/apps/rabbit-droid.png"
  done
  install -Dm644 packaging/linux/rabbit-droid.metainfo.xml "$usr/share/metainfo/rabbit-droid.metainfo.xml"
  sed -i "s/@VERSAO@/$VERSAO/; s/@DATA@/$(date -u +%Y-%m-%d)/" "$usr/share/metainfo/rabbit-droid.metainfo.xml"
}

passo "Montando o pacote .deb"
deb="$dist/linux/deb"
montar_usr "$deb/usr"
mkdir -p "$deb/DEBIAN"
tamanho_kb="$(du -sk "$deb/usr" | cut -f1)"
# Menor glibc que roda o executável: a maior versão de símbolo GLIBC_x.y que ele usa.
glibc_min="$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -n 1)"
glibc_min="${glibc_min:-2.31}"
echo "Precisa de glibc >= $glibc_min"
# Depends: só o que o executável carrega ao abrir. Janela, GPU e diálogos são carregados sob demanda
# (X11/Wayland, Vulkan/OpenGL e o portal de arquivos), por isso ficam em Recommends.
cat > "$deb/DEBIAN/control" <<EOF
Package: rabbit-droid
Version: $versao_deb
Section: devel
Priority: optional
Architecture: $arq_deb
Installed-Size: $tamanho_kb
Maintainer: Rabbit Squad
Homepage: https://github.com/aeresdigital/rabbit-droid
Depends: libc6 (>= $glibc_min), libgcc-s1
Recommends: libvulkan1, mesa-vulkan-drivers, libegl1, libgl1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcursor1, libxrandr2, libxi6, fonts-dejavu-core, xdg-desktop-portal, xdg-utils, libpulse0, libnss3
Suggests: android-sdk
Description: Simulador Android leve da Rabbit Squad
 Rabbit Droid abre dispositivos Android numa janela nativa leve, usando o
 engine do Android Emulator sem a interface dele. Usa o Android SDK que já
 está instalado (Android Studio ou command-line tools) e a aceleração KVM.
 .
 Comandos: rabbit-droid (janela), rabbit-droid list, start, stop, shot,
 install, create e doctor. Ajuda completa: rabbit-droid help
EOF
cat > "$deb/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications || true; fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true; fi
exit 0
EOF
cp "$deb/DEBIAN/postinst" "$deb/DEBIAN/postrm"
chmod 755 "$deb/DEBIAN/postinst" "$deb/DEBIAN/postrm"
dpkg-deb --root-owner-group -Zxz --build "$deb" "$dist/$nome_deb"
dpkg-deb --info "$dist/$nome_deb" | sed -n '1,12p'

passo "Montando o .tar.gz"
pasta="rabbit-droid-$VERSAO-linux-$arq"
tar_raiz="$dist/linux/$pasta"
montar_usr "$tar_raiz"
install -Dm755 packaging/linux/instalar.sh "$tar_raiz/instalar.sh"
install -Dm755 packaging/linux/desinstalar.sh "$tar_raiz/desinstalar.sh"
install -Dm644 packaging/linux/LEIA-ME.txt "$tar_raiz/LEIA-ME.txt"
tar -C "$dist/linux" -czf "$dist/$nome_tar" "$pasta"

passo "Somas de verificação"
(cd "$dist" && sha256sum "$nome_deb" "$nome_tar" | tee SHA256SUMS-linux.txt)

if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
  {
    echo "versao=$VERSAO"
    echo "deb=$nome_deb"
    echo "tar=$nome_tar"
  } >> "$GITHUB_OUTPUT"
fi
passo "Pronto: dist/$nome_deb e dist/$nome_tar"
