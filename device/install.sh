#!/bin/sh
# Instala ou atualiza o regents-device desta máquina. A instância serve este arquivo com o endereço dela.
#
# Sem terminal, REGENTS_DEVICE_ROOT diz a pasta que os Agents podem usar.
set -eu

INSTANCE=${REGENTS_URL:-__INSTANCE_URL__}

fail() {
    echo "$*" >&2
    exit 1
}

main() {
    [ "$(id -u)" -ne 0 ] || fail "Não rode como root: os Agents usam os logins e as pastas do seu usuário."
    case $(uname -s) in
    Darwin) os=macos ;;
    Linux) os=linux ;;
    *) fail "O regents-device roda em macOS e Linux." ;;
    esac
    case $(uname -m) in
    x86_64 | amd64) arch=amd64 ;;
    aarch64 | arm64) arch=arm64 ;;
    *) fail "Só há regents-device para amd64 e arm64." ;;
    esac

    name="regents-device-$os-$arch"
    bin="$HOME/.local/bin"
    device="$bin/regents-device"
    mkdir -p "$bin"
    download=$(mktemp -d)
    trap 'rm -rf "$download"' EXIT
    echo "Baixando o regents-device de $INSTANCE…"
    curl -fsSL "$INSTANCE/device/$name" -o "$download/$name"
    curl -fsSL "$INSTANCE/device/SHA256SUMS" -o "$download/SHA256SUMS"
    (
        cd "$download"
        grep " $name\$" SHA256SUMS >expected
        if command -v sha256sum >/dev/null; then sha256sum -c expected; else shasum -a 256 -c expected; fi >/dev/null
    ) || fail "O download veio corrompido. Rode de novo."
    chmod 755 "$download/$name"
    cp "$download/$name" "$device.new"
    mv "$device.new" "$device"

    if [ -n "${REGENTS_DEVICE_ROOT:-}" ]; then
        "$device" roots add "$REGENTS_DEVICE_ROOT"
    fi
    while "$device" roots list | grep -q '^Nenhuma'; do
        (: </dev/tty) 2>/dev/null || fail "Diga a pasta dos Agents: REGENTS_DEVICE_ROOT=/pasta/de/projetos"
        printf 'Pasta que os Agents podem usar (por exemplo, %s/projetos): ' "$HOME" >/dev/tty
        read -r folder </dev/tty
        # O shell não expande o ~ de um texto digitado.
        case $folder in "~"*) folder="$HOME${folder#"~"}" ;; esac
        "$device" roots add "$folder" || true
    done

    if "$device" status | grep -q '^Device: não pareado'; then
        "$device" pair "$INSTANCE"
    fi
    "$device" service

    case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "Ponha $bin no PATH para usar o comando regents-device." ;;
    esac
}

main "$@"
