#!/bin/sh
# Renders public/icons/*.svg to the PNG sizes of the PWA with the headless Chromium of Playwright.
set -eu
cd "$(dirname "$0")/.."
CHROME=$(ls "$HOME"/Library/Caches/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell | tail -1)
page=$(mktemp -d)

render() { # source size output
    printf '<style>html,body{margin:0;background:transparent}img{display:block}</style><img src="file://%s/public/icons/%s" width="%s" height="%s">' "$PWD" "$1" "$2" "$2" >"$page/p.html"
    "$CHROME" --headless --no-sandbox --hide-scrollbars --default-background-color=00000000 \
        --force-device-scale-factor=1 --window-size="$2,$2" --screenshot="$PWD/public/icons/$3" "file://$page/p.html" >/dev/null 2>&1
}

render icon.svg 192 icon-192.png
render icon.svg 512 icon-512.png
render icon.svg 512 icon-maskable-512.png
render icon.svg 180 apple-touch-icon.png
render badge.svg 96 badge-96.png
rm -r "$page"
