#!/usr/bin/env bash
# Empacota o Rabbit Droid para macOS (Apple Silicon).
#
# Gera em dist/:
#   Rabbit Droid.app                               o app, com ícone do Patch
#   RabbitDroid-<versão>-macos-arm64.zip           o app compactado, para baixar e abrir
#   rabbit-droid-<versão>-macos-arm64.tar.gz       só o executável, para usar no terminal
#   SHA256SUMS-macos.txt                           somas de verificação dos dois arquivos
#
# Variáveis opcionais:
#   VERSAO          versão no nome dos arquivos e no Info.plist (padrão: a do Cargo.toml)
#   BUILD_NUMERO    CFBundleVersion (padrão: GITHUB_RUN_NUMBER ou 1)
#   BUNDLE_ID       identificador do app (padrão: com.rabbitsquad.rabbitdroid)
#   SIGN_IDENTITY   identidade do codesign; sem ela, a assinatura é ad-hoc
#   PULAR_BUILD=1   usa o executável já compilado em target/release
set -euo pipefail

raiz="$(cd "$(dirname "$0")/.." && pwd)"
cd "$raiz"

versao_cargo="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
VERSAO="${VERSAO:-$versao_cargo}"
VERSAO="${VERSAO#v}"
BUILD_NUMERO="${BUILD_NUMERO:-${GITHUB_RUN_NUMBER:-1}}"
BUNDLE_ID="${BUNDLE_ID:-com.rabbitsquad.rabbitdroid}"
alvo="${CARGO_TARGET_DIR:-target}"
bin="$alvo/release/rabbit-droid"
dist="$raiz/dist"
app="$dist/Rabbit Droid.app"
nome_zip="RabbitDroid-$VERSAO-macos-arm64.zip"
nome_tar="rabbit-droid-$VERSAO-macos-arm64.tar.gz"

passo() { printf '\n==> %s\n' "$*"; }

if [[ "${PULAR_BUILD:-0}" != "1" ]]; then
  passo "Compilando a versão otimizada"
  cargo build --release --locked
fi

if [[ ! -x "$bin" ]]; then
  echo "Executável não encontrado em $bin. Rode sem PULAR_BUILD=1 para compilar." >&2
  exit 1
fi
arquiteturas="$(lipo -archs "$bin")"
if [[ "$arquiteturas" != *arm64* ]]; then
  echo "O executável é $arquiteturas. O Rabbit Droid precisa de arm64 (Apple Silicon)." >&2
  exit 1
fi

passo "Montando $app"
rm -rf "$app" "$dist/$nome_zip" "$dist/$nome_tar" "$dist/SHA256SUMS-macos.txt"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/rabbit-droid"

passo "Gerando o ícone"
iconset="$(mktemp -d)/RabbitDroid.iconset"
mkdir -p "$iconset"
fonte_icone="assets/app/icone-macos-1024.png"
for tamanho in 16 32 128 256 512; do
  sips -z "$tamanho" "$tamanho" "$fonte_icone" --out "$iconset/icon_${tamanho}x${tamanho}.png" >/dev/null
  dobro=$((tamanho * 2))
  sips -z "$dobro" "$dobro" "$fonte_icone" --out "$iconset/icon_${tamanho}x${tamanho}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/RabbitDroid.icns"
rm -rf "$(dirname "$iconset")"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>pt-BR</string>
  <key>CFBundleDisplayName</key>
  <string>Rabbit Droid</string>
  <key>CFBundleExecutable</key>
  <string>rabbit-droid</string>
  <key>CFBundleIconFile</key>
  <string>RabbitDroid</string>
  <key>CFBundleIdentifier</key>
  <string>$BUNDLE_ID</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Rabbit Droid</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$VERSAO</string>
  <key>CFBundleVersion</key>
  <string>$BUILD_NUMERO</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.developer-tools</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSHumanReadableCopyright</key>
  <string>Rabbit Droid · Rabbit Squad</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" >/dev/null

passo "Assinando"
if [[ -n "${SIGN_IDENTITY:-}" ]]; then
  codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$app"
else
  # Ad-hoc: o macOS exige alguma assinatura para rodar código arm64.
  codesign --force --sign - "$app"
fi
codesign --verify --strict --verbose=1 "$app"

passo "Compactando"
ditto -c -k --sequesterRsrc --keepParent "$app" "$dist/$nome_zip"
pasta_tar="$(mktemp -d)"
cp "$bin" "$pasta_tar/rabbit-droid"
tar -C "$pasta_tar" -czf "$dist/$nome_tar" rabbit-droid
rm -rf "$pasta_tar"
(cd "$dist" && shasum -a 256 "$nome_zip" "$nome_tar" > SHA256SUMS-macos.txt)

passo "Pronto"
"$app/Contents/MacOS/rabbit-droid" --version
ls -lh "$dist/$nome_zip" "$dist/$nome_tar"
if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
  {
    echo "versao=$VERSAO"
    echo "zip=dist/$nome_zip"
    echo "tar=dist/$nome_tar"
  } >> "$GITHUB_OUTPUT"
fi
