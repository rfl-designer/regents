#!/bin/sh
# Instala ou atualiza uma instância do Regents em /opt/regents. Rodar de novo é seguro: o .env e os segredos ficam.
#
#   curl -fsSL https://github.com/rfl-designer/regents/releases/latest/download/install.sh | sudo sh
#
# Sem terminal, as respostas vêm de TS_HOSTNAME, TS_AUTHKEY, REGENTS_PUBLIC_ACCESS (true|false),
# REGENTS_USE_AS_DEVICE (yes|no), REGENTS_DEVICE_USER e REGENTS_DEVICE_ROOT.
set -eu
umask 077

fail() {
    echo "$*" >&2
    exit 1
}

has_terminal() {
    (: </dev/tty) 2>/dev/null
}

# ask <pergunta> <padrão>: lê do terminal, porque a entrada padrão é este script.
ask() {
    if has_terminal; then
        printf '%s ' "$1" >/dev/tty
        read -r answer </dev/tty
    else
        answer=
    fi
    echo "${answer:-$2}"
}

setting() {
    [ ! -f .env ] || sed -n "s/^$1=//p" .env
}

# save <nome> <valor>: troca só esta linha do .env.
save() {
    { [ ! -f .env ] || grep -v "^$1=" .env || true; } >.env.new
    echo "$1=$2" >>.env.new
    mv .env.new .env
}

check_host() {
    [ "$(uname -s)" = Linux ] || fail "O servidor do Regents roda em Linux. No macOS, instale só o Device."
    case $(uname -m) in
    x86_64 | amd64 | aarch64 | arm64) ;;
    *) fail "Só há imagens para amd64 e arm64." ;;
    esac
    [ "$(id -u)" -eq 0 ] || fail "Rode como root: curl … | sudo sh"
    command -v curl >/dev/null || fail "Falta o curl. Instale com: apt-get install -y curl"
    command -v docker >/dev/null || fail "Falta o Docker. Instale com: curl -fsSL https://get.docker.com | sh"
    docker compose version >/dev/null 2>&1 ||
        fail "Falta o Docker Compose v2. Instale com: apt-get install -y docker-compose-plugin"
    docker info >/dev/null 2>&1 || fail "O Docker não responde. Inicie com: systemctl start docker"
}

download_release() {
    release=$(mktemp -d)
    trap 'rm -rf "$release"' EXIT
    for file in compose.yaml serve.json serve-funnel.json regents SHA256SUMS; do
        curl -fsSL "$RELEASES/download/v$REGENTS_VERSION/$file" -o "$release/$file" ||
            fail "Não consegui baixar $file da versão $REGENTS_VERSION."
    done
    (cd "$release" && sha256sum --check --quiet SHA256SUMS) || fail "O download veio corrompido. Rode de novo."
}

back_up_before_upgrade() {
    installed=$(setting REGENTS_VERSION)
    # Sem APP_URL a primeira instalação não terminou, e não há dados.
    if [ -z "$(setting APP_URL)" ] || [ "$installed" = "$REGENTS_VERSION" ]; then
        return
    fi
    echo "Backup antes de ir de $installed para $REGENTS_VERSION…"
    docker compose run --rm -T scheduler regents-backup upgrade ||
        fail "O backup falhou, e nada mudou. A versão $installed continua no ar."
}

# Só uma instalação nova pergunta: rodar de novo não muda o que o host escolheu.
choose_public_access() {
    if [ -z "$(setting REGENTS_PUBLIC_ACCESS)" ]; then
        choice=false
        if [ ! -f .env ]; then
            choice=${REGENTS_PUBLIC_ACCESS:-$(ask 'Abrir o Regents também na internet, pelo Tailscale Funnel? Quem entra de fora precisa de senha e app autenticador. [s/N]' n)}
        fi
        case $choice in [SsYy]* | true) choice=true ;; *) choice=false ;; esac
        save REGENTS_PUBLIC_ACCESS "$choice"
    fi
    # O compose prefere o ambiente ao .env.
    unset REGENTS_PUBLIC_ACCESS
}

write_serve_config() {
    serve='serve.json'
    [ "$(setting REGENTS_PUBLIC_ACCESS)" != true ] || serve='serve-funnel.json'
    install -m 644 "$serve" config/serve.json.new && mv config/serve.json.new config/serve.json
}

install_files() {
    mkdir -p config backups secrets
    [ -s secrets/app_key ] || echo "base64:$(head -c 32 /dev/urandom | base64)" >secrets/app_key
    [ -s secrets/postgres_password ] || head -c 32 /dev/urandom | sha256sum | cut -d' ' -f1 >secrets/postgres_password
    install -m 644 "$release/compose.yaml" compose.yaml.new && mv compose.yaml.new compose.yaml
    install -m 644 "$release/serve.json" serve.json
    install -m 644 "$release/serve-funnel.json" serve-funnel.json
    write_serve_config
    install -m 755 "$release/regents" regents.new && mv regents.new regents
    chmod 755 config
    mkdir -p /usr/local/bin
    ln -sf "$REGENTS_DIR/regents" /usr/local/bin/regents
    # O app reconhece por este nome o pedido de pareamento desta VPS.
    save REGENTS_HOST "$(uname -n)"
    save REGENTS_VERSION "$REGENTS_VERSION"
}

# O estado do nó como uma linha sem espaços, que o sed lê sem jq.
tailnet_status() {
    docker compose exec -T tailscale tailscale status --json 2>/dev/null | tr -d ' \t\n'
}

join_tailnet() {
    if [ -z "$(setting TS_HOSTNAME)" ]; then
        echo "O nome do nó aparece no registro público de certificados. Não use um nome que revele algo."
        save TS_HOSTNAME "${TS_HOSTNAME:-$(ask 'Nome do nó na Tailnet [regents]:' regents)}"
    fi
    TS_HOSTNAME=$(setting TS_HOSTNAME)
    if [ -z "$(setting APP_URL)" ] && [ -z "${TS_AUTHKEY:-}" ]; then
        TS_AUTHKEY=$(ask 'TS_AUTHKEY (vazio para entrar pelo navegador):' '')
    fi
    # A chave vai só pelo ambiente: depois do login, o volume guarda a identidade do nó.
    export TS_HOSTNAME TS_AUTHKEY="${TS_AUTHKEY:-}"
    docker compose up --detach tailscale

    shown=
    deadline=$(($(date +%s) + 600))
    until state=$(tailnet_status) && [ "${state#*'"BackendState":"Running"'}" != "$state" ]; do
        [ "$(date +%s)" -lt "$deadline" ] ||
            fail "O nó não entrou na Tailnet em 10 minutos. Veja: docker compose --project-directory $REGENTS_DIR logs tailscale"
        login=$(echo "$state" | sed -n 's/.*"AuthURL":"\([^"]*\)".*/\1/p')
        if [ -n "$login" ] && [ "$login" != "$shown" ]; then
            printf '\nAbra esta URL e autorize o nó:\n  %s\n\n' "$login"
            shown=$login
        fi
        sleep 2
    done
    domain=$(echo "$state" | sed -n 's/.*"CertDomains":\["\([^"]*\)".*/\1/p')
    [ -n "$domain" ] || fail "O nó entrou na Tailnet, mas falta MagicDNS ou HTTPS.
Ligue os dois em https://login.tailscale.com/admin/dns e rode este instalador de novo."
}

# A policy da Tailnet dá o atributo `funnel` ao nó. Sem `--peers=false`, o de outro nó contaria.
funnel_allowed() {
    docker compose exec -T tailscale tailscale status --json --peers=false 2>/dev/null |
        tr -d ' \t\n' | grep -q '"funnel":'
}

confirm_funnel() {
    [ "$(setting REGENTS_PUBLIC_ACCESS)" = true ] || return 0
    ! funnel_allowed || return 0
    save REGENTS_PUBLIC_ACCESS false
    write_serve_config
    cat <<'RULE'

O PublicAccess ficou desligado: a policy da Tailnet não dá o atributo funnel a este nó.
Adicione esta regra em https://login.tailscale.com/admin/acls:
  "nodeAttrs": [{ "target": ["tag:… ou o usuário do nó"], "attr": ["funnel"] }]
Depois de adicionar, rode: sudo regents public-access on

RULE
}

start() {
    APP_URL="https://$domain"
    export APP_URL
    docker compose pull --quiet
    docker compose up --detach --remove-orphans
    echo "Esperando o app…"
    deadline=$(($(date +%s) + 300))
    until docker compose exec -T app regents-health 2>/dev/null; do
        [ "$(date +%s)" -lt "$deadline" ] || fail "O app não subiu. Veja: sudo regents logs app migrate"
        sleep 2
    done
}

offer_device() {
    choice=${REGENTS_USE_AS_DEVICE:-$(ask 'Usar esta VPS como Device? [S/n]' "$(has_terminal && echo s || echo n)")}
    case $choice in [SsYy]*) ;; *) return ;; esac

    user=${REGENTS_DEVICE_USER:-$(ask "Usuário que vai rodar os Agents [${SUDO_USER:-}]:" "${SUDO_USER:-}")}
    if [ -z "$user" ] || [ "$user" = root ] || ! id "$user" >/dev/null 2>&1; then
        echo "O Device precisa de um usuário que existe e que não é o root. Entre com ele e rode:"
        echo "  curl -fsSL $APP_URL/device/install.sh | sh"
        return
    fi
    if ! curl -fsS --max-time 60 -o /dev/null "$APP_URL/up"; then
        echo "Este host ainda não alcança $APP_URL: o nó da instância vive dentro do Docker."
        echo "Ponha também o host na Tailnet (https://tailscale.com/download/linux). Depois, como $user, rode:"
        echo "  curl -fsSL $APP_URL/device/install.sh | sh"
        return
    fi
    loginctl enable-linger "$user"
    uid=$(id -u "$user")
    runuser --login "$user" --command "
        export XDG_RUNTIME_DIR=/run/user/$uid REGENTS_DEVICE_ROOT='${REGENTS_DEVICE_ROOT:-}'
        curl -fsSL '$APP_URL/device/install.sh' | sh" ||
        echo "O Device não ficou pronto. Como $user, rode de novo: curl -fsSL $APP_URL/device/install.sh | sh"
}

main() {
    # O workflow de release troca a versão.
    REGENTS_VERSION=${REGENTS_VERSION:-__VERSION__}
    REGENTS_VERSION=${REGENTS_VERSION#v}
    REGENTS_DIR=${REGENTS_DIR:-/opt/regents}
    RELEASES=${REGENTS_RELEASES:-https://github.com/rfl-designer/regents/releases}

    check_host
    mkdir -p "$REGENTS_DIR"
    chmod 700 "$REGENTS_DIR"
    cd "$REGENTS_DIR"
    first_install=$(setting APP_URL)
    download_release
    back_up_before_upgrade
    choose_public_access
    install_files
    join_tailnet
    confirm_funnel
    start
    save APP_URL "$APP_URL"

    echo
    echo "Regents $REGENTS_VERSION no ar em $APP_URL"
    if [ -n "$first_install" ]; then
        echo "Atualize cada Device, na máquina dele: curl -fsSL $APP_URL/device/install.sh | sh"
        return
    fi
    echo "Crie o primeiro Owner (vale 24 h; a primeira abertura leva alguns segundos, por causa do certificado):"
    /usr/local/bin/regents setup-link
    echo "No painel do Tailscale, desligue a expiração da chave deste nó (Disable key expiry)."
    echo
    offer_device
}

main "$@"
