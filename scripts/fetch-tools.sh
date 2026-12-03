#!/bin/sh
# Downloads the frontend build tools (no Node/npm needed):
#   - the Tailwind CSS v4 standalone CLI -> .tools/tailwindcss (checksum verified)
#   - the daisyUI 5 plugin files         -> styles/vendor/
# Versions are pinned below. Re-running is a no-op once the pinned versions are present.
set -eu

TAILWIND_VERSION="v4.3.5"
DAISYUI_VERSION="v5.8.3"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TOOLS="$ROOT/.tools"
VENDOR="$ROOT/styles/vendor"
mkdir -p "$TOOLS" "$VENDOR"

case "$(uname -s)" in
  Linux) os=linux ;;
  Darwin) os=macos ;;
  *) echo "unsupported OS: $(uname -s)" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=x64 ;;
  arm64 | aarch64) arch=arm64 ;;
  *) echo "unsupported CPU: $(uname -m)" >&2; exit 1 ;;
esac
asset="tailwindcss-$os-$arch"

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1
  else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

stamp="$TOOLS/tailwindcss.version"
if [ "$(cat "$stamp" 2>/dev/null)" != "$TAILWIND_VERSION $asset" ]; then
  echo "downloading Tailwind CSS $TAILWIND_VERSION ($asset)"
  base="https://github.com/tailwindlabs/tailwindcss/releases/download/$TAILWIND_VERSION"
  curl -fsSL -o "$TOOLS/tailwindcss.tmp" "$base/$asset"
  expected="$(curl -fsSL "$base/sha256sums.txt" | grep " \*\{0,1\}\(\./\)\{0,1\}$asset\$" | cut -d' ' -f1)"
  actual="$(sha256 "$TOOLS/tailwindcss.tmp")"
  if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
    echo "checksum mismatch for $asset (expected '$expected', got '$actual')" >&2
    rm -f "$TOOLS/tailwindcss.tmp"
    exit 1
  fi
  chmod +x "$TOOLS/tailwindcss.tmp"
  mv "$TOOLS/tailwindcss.tmp" "$TOOLS/tailwindcss"
  echo "$TAILWIND_VERSION $asset" > "$stamp"
fi

stamp="$VENDOR/daisyui.version"
if [ "$(cat "$stamp" 2>/dev/null)" != "$DAISYUI_VERSION" ]; then
  echo "downloading daisyUI $DAISYUI_VERSION"
  base="https://github.com/saadeghi/daisyui/releases/download/$DAISYUI_VERSION"
  for f in daisyui.mjs daisyui-theme.mjs; do
    curl -fsSL -o "$VENDOR/$f" "$base/$f"
  done
  echo "$DAISYUI_VERSION" > "$stamp"
fi
