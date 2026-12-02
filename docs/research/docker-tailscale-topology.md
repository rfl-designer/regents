# Topologia Self-Hosted Docker + Tailscale para Servidor Regents e Devices Remotos

- **Issue de referência:** [rfl-designer/regents#5](https://github.com/rfl-designer/regents/issues/5)
- **Objetivo:** Estabelecer os padrões oficiais recomendados (a partir de fontes primárias da Tailscale, Docker, Go, MDN/W3C, WebKit, Apple, systemd e PostgreSQL) para distribuir e operar o Regents como aplicação self-hosted via `curl | sh` em Docker sobre Tailscale, com suporte a Web/PWA multi-dispositivos e conectividade resiliente entre servidor (VPS) e `Device`s remotos (Mac/Linux atrás de NAT).

---

## Resumo Executivo

1. **Sidecar `tailscale/tailscale` no Docker Compose:** O padrão oficial é compartilhar o network namespace via `network_mode: service:tailscale`, persistir o estado em `TS_STATE_DIR` (volume nomeado) e configurar HTTPS interno via `TS_SERVE_CONFIG` usando `${TS_CERT_DOMAIN}`. **Descoberta crítica no código-fonte (`cmd/containerboot/settings.go`):** `TS_USERSPACE` tem default `true` — se os `Device`s conectarem *outbound* para o servidor (`wss://`), o sidecar **não precisa** de `NET_ADMIN` nem `/dev/net/tun`, funcionando inclusive em VPS/LXC restritos e Docker rootless.
2. **Certificados `*.ts.net`, PWA, Web Push, WebSockets e SSE:** `tailscale serve` provisiona certificados públicos Let's Encrypt automáticos (`*.ts.net`), habilitando Secure Contexts, Service Workers, PWA (inclusive iOS Home Screen) e Web Push (VAPID) sem CA privada. WebSockets (`wss://`) e SSE (`text/event-stream`) funcionam nativamente via `httputil.ReverseProxy` + `EnableFullDuplex()`, desde que SSE não envie `Content-Length` fixo e envie heartbeats periódicos.
3. **Headers de identidade (`Tailscale-User-*`) e limites:** `tailscale serve` remove qualquer tentativa de spoofing (incluindo variantes com `_` via `delHeaderVariants`) antes de injetar `Tailscale-User-Login`, `Tailscale-User-Name` e `Tailscale-User-Profile-Pic`. **Quatro armadilhas críticas verificadas em `ipn/ipnlocal/serve.go`:**
   - **Nós com tag (`node.IsTagged()`) NÃO recebem headers `Tailscale-User-*`.**
   - **Valores não-ASCII são codificados em RFC 2047 Q-encoding** (`=?utf-8?q?...?=`), exigindo decode no Regents.
   - **Tailscale Sharing / múltiplos usuários na Tailnet:** qualquer peer humano autorizado pela ACL recebe `Tailscale-User-Login` — o Regents precisa de allowlist/owner check (ou `Tailscale-App-Capabilities`), não confiança cega.
   - **Segurança depende de bind em `127.0.0.1`:** o app nunca pode expor `ports:` no host nem escutar em `0.0.0.0` em rede compartilhada com containers não confiáveis.
4. **Conectividade VPS ↔ `Device` remoto:** Adotar **conexão outbound persistente do daemon do `Device` → VPS (`wss://<node>.ts.net/...`)** autenticada por token próprio de dispositivo (nunca dependente de `Tailscale-User-Login`). No macOS, usar **`LaunchAgent`** (`~/Library/LaunchAgents/`) com `ProcessType=Interactive` ou `Standard` (nunca `Background`) para preservar acesso a `$HOME`, Keychain, SSH e CLIs de coding; no Linux, `systemd` (`Restart=always`, `After=network-online.target tailscaled.service`). Tratar sleep/wake com ping/pong curto, detecção de salto de relógio/wake e substituição atômica de conexão zumbi no servidor.
5. **Instalador `curl | sh` e operação Docker + PostgreSQL:** Encapsular todo o script em `main() { ... }; main "$@"`, ler prompts de `/dev/tty` (nunca de `stdin`), garantir idempotência sem sobrescrever `.env`/secrets (`umask 077`, Docker `secrets:` + `POSTGRES_PASSWORD_FILE`), fixar major version do PostgreSQL (atentar à mudança do `VOLUME /var/lib/postgresql` + `PGDATA=/var/lib/postgresql/18/docker` no PG 18+) e executar `pg_dump --format=custom` antes de upgrades.

---

## 1. Padrão Oficial de Sidecar `tailscale/tailscale` no Docker Compose

### 1.1 Topologia de Rede e Isolamento

O padrão oficial documentado pela Tailscale para expor um serviço Docker exclusivamente dentro da Tailnet combina um container `tailscale/tailscale` com o container da aplicação usando `network_mode: service:tailscale` ([Tailscale Docker Docs](https://tailscale.com/docs/features/containers/docker); [Docker Compose Services Reference](https://docs.docker.com/reference/compose-file/services/)).

```text
Tailnet (WireGuard / DERP)
   │  HTTPS :443 (TLS Let's Encrypt *.ts.net)
   ▼
┌─────────────────────────────────────────────────────┐
│ Shared Network Namespace (service: tailscale)       │
│                                                     │
│  ┌────────────────────┐      http://127.0.0.1:8080  │
│  │ tailscale/tailscale│ ──────────────────────────► │
│  │ (tailscale serve)  │                             │
│  └────────────────────┘   ┌───────────────────────┐ │
│                           │ regents (app)         │ │
│                           │ bind: 127.0.0.1:8080  │ │
│                           └──────────┬────────────┘ │
└──────────────────────────────────────┼──────────────┘
                                       │ rede Docker privada `internal`
                                       │ (postgres:5432)
                                       ▼
                            ┌───────────────────────┐
                            │ postgres (sem ports:) │
                            └───────────────────────┘
```

**Regras estruturais do Docker Compose nessa topologia:**
- **Rede interna vai no serviço `tailscale`, não no `app`:** Quando `app` declara `network_mode: service:tailscale`, o Docker Compose proíbe `networks:` e `ports:` em `app`. Portanto, o serviço `tailscale` é quem participa da rede bridge privada (ex.: `internal`) para que `app` resolva `postgres:5432` via DNS interno do Docker ([Docker Compose Services Reference](https://docs.docker.com/reference/compose-file/services/)).
- **Bind estrito em `127.0.0.1`:** `app` deve escutar exclusivamente em `127.0.0.1:8080`. Assim, mesmo compartilhando a rede `internal` com o container `postgres`, nenhum outro container ou interface do host consegue alcançar `app` contornando o `tailscale serve`.
- **Nenhuma porta pública no host:** Nem `tailscale`, nem `app`, nem `postgres` publicam `ports:` no host. O acesso HTTP/S acontece 100% pelo túnel WireGuard da Tailnet.

### 1.2 Variáveis de Ambiente Reais de `containerboot` (Verificadas no Código-Fonte)

A imagem oficial `tailscale/tailscale` executa `cmd/containerboot` como entrypoint. Inspecionando diretamente [`cmd/containerboot/settings.go`](https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/settings.go), [`cmd/containerboot/main.go`](https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/main.go), [`cmd/containerboot/serve.go`](https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/serve.go) e [`cmd/containerboot/health.go`](https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/health.go):

| Variável | Default real (`settings.go`) | Função e recomendação para o Regents |
| --- | --- | --- |
| `TS_STATE_DIR` | `""` (`--state=mem:`) | **Obrigatório apontar para volume nomeado** (ex.: `/var/lib/tailscale`). Sem isso, o estado fica em memória (`mem:`), criando um novo dispositivo na Tailnet a cada restart e estourando rate limits de Let's Encrypt. |
| `TS_SERVE_CONFIG` | `""` | Caminho do JSON de `ipn.ServeConfig` (ex.: `/config/serve.json`). Substitui automaticamente `${TS_CERT_DOMAIN}` pelo FQDN real do nó (`<hostname>.<tailnet>.ts.net`) e observa alterações via `fsnotify` ([`serve.go`](https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/serve.go)). |
| `TS_USERSPACE` | **`true`** | Default é userspace networking (`--tun=userspace-networking`). **Manter `true`** se o servidor só recebe tráfego via `tailscale serve` (inbound) e não precisa iniciar conexões TCP diretas para IPs `100.x.y.z` da Tailnet: dispensa `cap_add: [NET_ADMIN]` e `/dev/net/tun`. Mudar para `false` apenas se o Regents precisar fazer conexões outbound para outros nós da Tailnet sem proxy SOCKS5/HTTP. |
| `TS_AUTH_ONCE` | **`false`** | Com `false`, roda `tailscale up` em todo restart. **Definir `true`** em produção com `TS_STATE_DIR` persistido: autentica apenas quando ainda não logado e usa `tailscale set` nos restarts subsequentes ([`main.go`](https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/main.go)). |
| `TS_AUTHKEY` | `""` | Aceita auth key (`tskey-auth-...`) ou OAuth client secret (`tskey-client-...?ephemeral=false`). Também suporta `TS_CLIENT_ID` + `TS_CLIENT_SECRET`. |
| `TS_HOSTNAME` | hostname do container | Nome curto do nó na Tailnet (vira `<TS_HOSTNAME>.<tailnet>.ts.net`). **Não colocar dados sensíveis** devido ao Certificate Transparency. |
| `TS_ENABLE_HEALTH_CHECK` | `false` | Quando `true`, expõe `/healthz`, `/livez` e `/readyz` em `TS_LOCAL_ADDR_PORT` (default `[::]:9002`). O endpoint `/readyz` só retorna `200 OK` quando o nó possui IP da Tailnet **e** o `TS_SERVE_CONFIG` já foi aplicado ([`health.go`](https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/health.go)). |
| `TS_BOOT_TIMEOUT` | **`60s`** | Timeout do `bootCtx` na inicialização. **Armadilha crítica para login interativo** (detalhada abaixo). |
| `TS_EXTRA_ARGS` | `""` | Flags extras para `tailscale up` (ex.: `--advertise-tags=tag:regents-server`). |

### 1.3 `TS_AUTHKEY` vs OAuth Clients vs Login Interativo

1. **Auth key padrão (`tskey-auth-...`):**
   - Expira em no máximo **90 dias** ([Tailscale Auth Keys](https://tailscale.com/docs/features/access-control/auth-keys)).
   - Se for uma auth key *sem tag* (vinculada ao usuário pessoal), o nó sofre **key expiry** padrão de 180 dias e para de responder até reautenticação manual, a menos que o usuário desabilite key expiry no Admin Console ([Tailscale Key Expiry](https://tailscale.com/docs/features/access-control/key-expiry)).
   - Com `TS_STATE_DIR` persistido e `TS_AUTH_ONCE=true`, uma auth key *single-use* ou *reusable* funciona bem no bootstrap inicial, pois o estado salvo mantém o nó autenticado após a expiração da auth key — mas falhará se o volume `ts-state` for recriado depois de 90 dias.
2. **OAuth client (`tskey-client-...`, recomendado para servidores headless / automação):**
   - Credenciais OAuth **não expiram** ([Tailscale OAuth Clients](https://tailscale.com/docs/features/oauth-clients)).
   - Exige uma **tag** (ex.: `--advertise-tags=tag:regents-server` em `TS_EXTRA_ARGS`), o que **desabilita automaticamente o key expiry do nó servidor**!
   - **Atenção:** nós registrados via OAuth client são **ephemeral por padrão** (desaparecem quando ficam offline). Para servidor persistente com volume e certificado Let's Encrypt estável, passar `?ephemeral=false` no `TS_AUTHKEY` (`tskey-client-...?ephemeral=false`) ou configurar corretamente o escopo `auth_keys` ([Tailscale OAuth Clients](https://tailscale.com/docs/features/oauth-clients)).
   - *Nota importante:* colocar tag no **servidor Regents** (`tag:regents-server`) **NÃO impede** o servidor de receber `Tailscale-User-Login` dos clientes humanos! A restrição de `IsTagged()` aplica-se ao **nó cliente (origem da requisição)**, não ao nó servidor que roda `tailscale serve`.
3. **Login interativo (sem `TS_AUTHKEY`):**
   - Se `TS_AUTHKEY` for omitido, `containerboot` entra no estado `NeedsLogin` e imprime a URL de login nos logs do container (`docker compose logs -f tailscale`).
   - **Armadilha crítica (`TS_BOOT_TIMEOUT=60s`):** Em [`cmd/containerboot/main.go`](https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/main.go), `authLoop` e `tailscaleUp(bootCtx, cfg)` usam `bootCtx` com timeout default de **60 segundos**. Se o usuário demorar mais de 60s para abrir a URL no navegador e concluir o login (ou se Device Approval estiver ativo na Tailnet), o container morre com erro e reinicia em loop, gerando novas URLs a cada minuto.
   - **Mitigação para o instalador do Regents:** Se o usuário escolher login interativo (sem colar `TS_AUTHKEY`), o instalador deve iniciar o container com `TS_BOOT_TIMEOUT=10m` (ou conduzir `docker compose run`/`up` monitorando o log pela URL `https://login.tailscale.com/a/...` e aguardando `/readyz`).

### 1.4 Exemplo de `compose.yaml` e `serve.json` Recomendados

**`config/serve.json`:**
```json
{
  "TCP": {
    "443": {
      "HTTPS": true
    }
  },
  "Web": {
    "${TS_CERT_DOMAIN}:443": {
      "Handlers": {
        "/": {
          "Proxy": "http://127.0.0.1:8080"
        }
      }
    }
  }
}
```
> **Nota:** Não incluir `"AllowFunnel": { ... }` no `serve.json`. Manter o serviço estritamente privado à Tailnet.

**`compose.yaml` (estrutura de referência):**
```yaml
services:
  tailscale:
    image: tailscale/tailscale:v1.82.0 # fixar versão estável (evitar :latest)
    hostname: ${REGENTS_TS_HOSTNAME:-regents}
    restart: unless-stopped
    environment:
      TS_STATE_DIR: /var/lib/tailscale
      TS_SERVE_CONFIG: /config/serve.json
      TS_USERSPACE: "true"
      TS_AUTH_ONCE: "true"
      TS_ENABLE_HEALTH_CHECK: "true"
      TS_LOCAL_ADDR_PORT: "127.0.0.1:9002"
      TS_BOOT_TIMEOUT: ${TS_BOOT_TIMEOUT:-5m}
      TS_AUTHKEY: ${TS_AUTHKEY:-}
      TS_EXTRA_ARGS: ${TS_EXTRA_ARGS:-}
    volumes:
      - ts_state:/var/lib/tailscale
      - ./config/serve.json:/config/serve.json:ro
    networks:
      - internal
    healthcheck:
      test: ["CMD-SHELL", "wget -qO- http://127.0.0.1:9002/readyz || exit 1"]
      interval: 5s
      timeout: 3s
      retries: 20
      start_period: 10s

  app:
    image: ghcr.io/rfl-designer/regents:${REGENTS_VERSION}
    restart: unless-stopped
    network_mode: service:tailscale
    depends_on:
      tailscale:
        condition: service_healthy
      postgres:
        condition: service_healthy
    environment:
      APP_HOST: 127.0.0.1
      APP_PORT: 8080
      DB_HOST: postgres
      DB_PORT: 5432
      DB_DATABASE: regents
      DB_USERNAME: regents
      DB_PASSWORD_FILE: /run/secrets/postgres_password
    secrets:
      - postgres_password
      - app_key

  postgres:
    image: postgres:18-alpine
    restart: unless-stopped
    stop_grace_period: 30s
    environment:
      POSTGRES_DB: regents
      POSTGRES_USER: regents
      POSTGRES_PASSWORD_FILE: /run/secrets/postgres_password
    secrets:
      - postgres_password
    volumes:
      - pg_data:/var/lib/postgresql
    networks:
      - internal
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U regents -d regents"]
      interval: 5s
      timeout: 5s
      retries: 10

networks:
  internal:
    internal: false # precisa false apenas se tailscale precisar de saída à internet via bridge

volumes:
  ts_state:
  pg_data:

secrets:
  postgres_password:
    file: ./secrets/postgres_password
  app_key:
    file: ./secrets/app_key
```

> **Atenção sobre `networks.internal`:** `tailscale` (e `app` para enviar Web Push outbound para Apple/Google/Mozilla) precisa de acesso de saída à internet. Por isso a rede Docker bridge compartilhada entre `tailscale` e `postgres` não deve marcar `internal: true` para `tailscale`; alternativamente, criar duas redes (`egress` apenas no `tailscale`, e `db_net` com `internal: true` entre `tailscale` e `postgres`) para isolar o `postgres` inclusive de acesso de saída à internet! Essa separação em duas redes é a prática mais limpa.

### 1.5 Certificados HTTPS Automáticos (`*.ts.net`) e Requisitos de Web/PWA

**Pré-requisitos na Tailnet ([Tailscale HTTPS Certificates](https://tailscale.com/docs/how-to/set-up-https-certificates)):**
1. **MagicDNS** habilitado no Tailscale Admin Console (`DNS`).
2. **HTTPS Certificates** habilitado (`Enable HTTPS`).
3. Na primeira requisição HTTPS para `https://<hostname>.<tailnet>.ts.net`, o `tailscaled` provisiona o certificado Let's Encrypt via DNS-01 (gerenciado pela Tailscale) e o renova automaticamente antes de expirar.

**Armadilhas operacionais dos certificados `*.ts.net`:**
- **Certificate Transparency (CT) público:** Certificados Let's Encrypt são registrados publicamente nos logs de CT. Embora o sufixo `.ts.net` não exponha o e-mail/organização do usuário, o **nome da máquina (`TS_HOSTNAME`) fica visível publicamente**. Usar nomes genéricos como `regents` ([Tailscale HTTPS Certificates](https://tailscale.com/docs/how-to/set-up-https-certificates)).
- **Rate limits do Let's Encrypt:** Destruir o volume `ts_state` repetidamente (ou usar nós efêmeros em loop) aciona o limite de 5 certificados duplicados por semana do Let's Encrypt, bloqueando HTTPS por até 7 dias.
- **Latência do primeiro acesso:** O primeiro handshake TLS após a instalação pode levar alguns segundos enquanto o desafio DNS-01 do Let's Encrypt conclui. O instalador deve avisar o usuário ou fazer um `curl` de aquecimento via Tailscale.

**Impacto direto em PWA, Service Workers, Web Push, WebSockets e SSE:**

| Recurso | Comportamento sobre `https://<node>.ts.net` | Requisitos e armadilhas |
| --- | --- | --- |
| **Secure Contexts & Service Workers** | **Funciona nativamente** em todos os browsers desktop e mobile ([MDN Secure Contexts](https://developer.mozilla.org/en-US/docs/Web/Security/Defenses/Secure_Contexts); [MDN Service Worker API](https://developer.mozilla.org/en-US/docs/Web/API/Service_Worker_API)). | O certificado Let's Encrypt é confiável por padrão (sem instalar CA self-signed em iPhones/Androids). |
| **PWA Instalável (iOS / Android / Desktop)** | **Funciona nativamente**, incluindo iOS/iPadOS 16.4+ ([WebKit Web Push on iOS](https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/)). | Exige Web App Manifest válido com `"display": "standalone"` ou `"fullscreen"`, ícones válidos e escopo HTTPS estável (`https://<node>.ts.net/`). |
| **Web Push (Push API + VAPID / RFC 8292)** | **Funciona mesmo com o Regents privado na Tailnet!** O servidor Regents envia um `POST` assinado com VAPID **outbound** para o Push Service do navegador (APNs / FCM / Autopush), e o navegador entrega a notificação pelo canal do SO ([MDN Push API](https://developer.mozilla.org/en-US/docs/Web/API/Push_API); [RFC 8292](https://datatracker.ietf.org/doc/html/rfc8292)). | 1) O container `app` precisa de acesso **outbound** à internet (HTTPS :443) para alcançar endpoints APNs/FCM/Autopush.<br>2) No iOS, Web Push só funciona após **"Add to Home Screen"** e permissão solicitada em gesto explícito do usuário ([WebKit](https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/)).<br>3) A notificação chega mesmo se o celular estiver com Tailscale desconectado, mas **abrir o app ao tocar na notificação requer Tailscale conectado** (o Service Worker deve exibir fallback offline amigável caso a Tailnet esteja desligada). |
| **WebSockets (`wss://`)** | **Funciona nativamente** via `tailscale serve`. `ipn/ipnlocal/serve.go` usa `httputil.ReverseProxy` e chama `http.NewResponseController(w).EnableFullDuplex()` ([`serve.go`](https://github.com/tailscale/tailscale/blob/main/ipn/ipnlocal/serve.go)). | Cliente conecta em `wss://<node>.ts.net/...`. A validação de `Origin` no backend deve usar `Host` / `X-Forwarded-Host`. |
| **Server-Sent Events (SSE)** | **Funciona com flush imediato**, desde que o backend respeite o contrato do Go `httputil.ReverseProxy` ([Go `net/http/httputil`](https://pkg.go.dev/net/http/httputil)). | Em `serve.go`, `ReverseProxy.FlushInterval` fica no default `0`. Pela especificação de `net/http/httputil`, o proxy faz **flush imediato** quando reconhece streaming ou `Content-Length == -1` (chunked). O Regents deve enviar `Content-Type: text/event-stream`, `Cache-Control: no-cache`, **nunca** definir `Content-Length`, e emitir comentários heartbeat (`: keepalive\n\n`) a cada 15–30s. |

---

## 2. Headers de Identidade do Tailscale Serve, Anti-Spoofing e Limites

### 2.1 Comportamento Exato no Código-Fonte (`ipn/ipnlocal/serve.go`)

Ao fazer proxy de uma requisição HTTP/HTTPS recebida na Tailnet, o método `addTailscaleIdentityHeaders` em [`ipn/ipnlocal/serve.go`](https://github.com/tailscale/tailscale/blob/main/ipn/ipnlocal/serve.go) (e documentado em [Tailscale Serve Docs](https://tailscale.com/docs/features/tailscale-serve)) executa exatamente esta sequência:

1. **Remoção anti-spoofing (`delHeaderVariants`):** Remove da requisição de saída qualquer header cujo nome corresponda (case-insensitive **e substituindo `_` por `-`**) a:
   - `Tailscale-User-Login`
   - `Tailscale-User-Name`
   - `Tailscale-User-Profile-Pic`
   - `Tailscale-Funnel-Request`
   - `Tailscale-Headers-Info`
   - `Tailscale-App-Capabilities` (removido em `addAppCapabilitiesHeader`)
   > Essa normalização de `_` → `-` previne explicitamente ataques onde clientes enviam `Tailscale_User_Login` contra backends que convertem headers em variáveis estilo CGI (`HTTP_TAILSCALE_USER_LOGIN`).
2. **Checagem de Funnel:** Se a conexão veio via Tailscale Funnel (`c.Funnel != nil`), define **`Tailscale-Funnel-Request: ?1`** e **retorna sem definir nenhum `Tailscale-User-*`**.
3. **Consulta `WhoIs` na camada WireGuard:** Chama `b.WhoIs("tcp", c.SrcAddr)`. Se não encontrar um peer da Tailnet (por exemplo, conexão vinda de fora da Tailnet ou da própria máquina local), **retorna sem definir headers de usuário**.
4. **Checagem de nó com tag (`node.IsTagged()`):** Se o nó cliente possuir tag Tailscale (ex.: `tag:device`, `tag:ci`), **retorna imediatamente sem definir `Tailscale-User-*`**.
5. **Injeção e encoding RFC 2047:**
   - `Tailscale-User-Login`: `encTailscaleHeaderValue(user.LoginName)` (ex.: `rafael@example.com`)
   - `Tailscale-User-Name`: `encTailscaleHeaderValue(user.DisplayName)`
   - `Tailscale-User-Profile-Pic`: `user.ProfilePicURL`
   - `Tailscale-Headers-Info`: `https://tailscale.com/s/serve-headers`
6. **Headers de proxy adicionais (`addProxyForwardedHeaders`):**
   - `X-Forwarded-Host` = `r.In.Host` (e `r.Out.Host` preserva `r.In.Host`)
   - `X-Forwarded-Proto` = `https` (quando TLS ativo)
   - `X-Forwarded-For` = IP Tailscale de origem (`100.x.y.z` ou `fd7a:...`)

### 2.2 Garantias de Segurança e Condições de Confiança

Os headers `Tailscale-User-*` são criptograficamente vinculados à identidade WireGuard do peer **se, e somente se, o trust boundary for preservado**:

- **Regra do Loopback (obrigatória):** O servidor HTTP do Regents **deve** fazer bind em `127.0.0.1:<porta>` dentro do network namespace do sidecar `tailscale`, sem `ports:` publicados no host. Se a porta for acessível diretamente por LAN, Tailnet ou outro container, qualquer cliente pode enviar headers forjados pulando o `tailscale serve`.
- **Rejeitar Funnel explicitamente (defesa em profundidade):** O middleware de auth do Regents deve rejeitar (`403 Forbidden`) qualquer requisição que contenha o header `Tailscale-Funnel-Request`, protegendo contra erro operacional caso o usuário habilite Funnel acidentalmente.
- **Validar `Tailscale-Headers-Info` como sanidade opcional**, mas nunca como prova única de autenticidade (a prova real é o isolamento de rede em `127.0.0.1`).

### 2.3 Limites, Edge Cases e Decisões para o Regents

| Cenário | Comportamento real do `tailscale serve` | Impacto e recomendação para o Regents |
| --- | --- | --- |
| **WebSockets (`wss://`)** | Os headers `Tailscale-User-*` **são injetados no HTTP `Upgrade: websocket` handshake** (pois é uma requisição HTTP que passa por `ReverseProxy.Rewrite`), mas não existem nos frames seguintes. | Autenticar o usuário humano no handshake WS (combinando cookie de sessão / `Tailscale-User-Login` + checagem de `Origin`). Para `Device`s, usar token próprio (ver abaixo). |
| **Nós com tag (`tag:*`)** | **`Tailscale-User-*` NÃO são enviados** (`if node.IsTagged() { return }`). | **Nunca depender de `Tailscale-User-Login` para autenticar `Device`s remotos.** Daemons em servidores Linux ou Macs corporativos frequentemente usam tags/OAuth. Usar `Tailscale-App-Capabilities` (via [Tailscale Grants](https://tailscale.com/docs/features/access-control/grants)) apenas como camada opcional de rede, e autenticar `Device`s via credencial própria do Regents (pairing token → device bearer token revogável). |
| **Nomes com acentos / Unicode** | `encTailscaleHeaderValue` aplica **RFC 2047 Q-encoding** (`mime.QEncoding.Encode("utf-8", v)`) em strings UTF-8 não-ASCII ([`serve.go`](https://github.com/tailscale/tailscale/blob/main/ipn/ipnlocal/serve.go); [RFC 2047](https://datatracker.ietf.org/doc/html/rfc2047)). | Ex.: `João Silva` chega como `=?utf-8?q?Jo=C3=A3o_Silva?=`. O middleware Rust do Regents **precisa decodificar RFC 2047** ao extrair `Tailscale-User-Name` (e `Tailscale-User-Login`). |
| **Múltiplas contas na Tailnet / Tailscale Sharing** | `WhoIs` resolve o usuário do peer de origem — inclusive **usuários externos** caso o nó do Regents tenha sido compartilhado via [Tailscale Sharing](https://tailscale.com/docs/features/sharing), ou outros membros da mesma Tailnet (família/time). | **Não tratar qualquer `Tailscale-User-Login` como admin irrestrito!** Adotar modelo explícito: (a) allowlist configurável (`REGENTS_ALLOWED_USERS` / `REGENTS_OWNER_LOGIN`) ou bootstrap do primeiro login como `owner` + aprovação explícita de novos usuários; e (b) suporte futuro opcional a `Tailscale-App-Capabilities` ([Tailscale Grants](https://tailscale.com/docs/features/access-control/grants)) para RBAC gerenciado na política da Tailnet. |
| **Dispositivos compartilhados (vários usuários no mesmo Mac/iPad)** | A identidade vem da conta Tailscale conectada no SO (não de uma aba de navegador). Em fast user switching no Tailscale client, a identidade muda ao trocar o perfil da Tailnet. | Como o Regents tem controle de acesso por `Tailscale-User-Login`, ao detectar mudança de `Tailscale-User-Login` em relação à sessão cookie atual, **invalidar a sessão antiga e recriar/vincular para o novo login** (evitando session fixation / vazamento entre contas). |
| **Acesso local na própria VPS (`curl http://127.0.0.1:8080`)** | Requisições diretas em `127.0.0.1` não passam pelo `tailscale serve` e chegam sem `Tailscale-User-*`. | Manter endpoints de healthcheck (`/health`) públicos apenas em loopback, e exigir autenticação (ou `Tailscale-User-Login` válido) em todas as rotas de aplicação. |

---

## 3. Conectividade VPS (Docker) ↔ `Device` Remoto (Mac/Linux atrás de NAT)

### 3.1 Outbound Persistente (`wss://<node>.ts.net`) vs Inbound da VPS → `Device`

| Critério | **Outbound Persistente do `Device` → VPS (`wss://<regents>.ts.net`)** *(Recomendado)* | Inbound da VPS → `Device` (via IP `100.x.y.z` na Tailnet) |
| --- | --- | --- |
| **Privilégios no Docker da VPS** | Funciona com `TS_USERSPACE=true` (zero `NET_ADMIN`, zero `/dev/net/tun`, compatível com rootless Docker / LXC). | Exige `TS_USERSPACE=false` + `NET_ADMIN` + `/dev/net/tun` (ou configurar proxy SOCKS5/HTTP outbound no app). |
| **Configuração no `Device` (Mac/Linux)** | Zero portas abertas no `Device`, sem precisar configurar `tailscale serve` ou TLS no Mac/Linux. | Exige servidor escutando no `Device`, gerenciamento de porta/TLS e descoberta do IP/FQDN de cada `Device`. |
| **NAT / Firewall / CGNAT / Mobilidade** | Tailscale estabelece túnel WireGuard direto (hole-punching) ou cai automaticamente para [DERP relays](https://tailscale.com/docs/reference/derp-servers) em TCP :443. Quando o Mac muda de Wi-Fi para 5G, o `Device` reconecta imediatamente no endereço fixo `wss://regents.<tailnet>.ts.net`. | A VPS não sabe quando o `Device` acordou ou trocou de rede, gerando polling custoso ou falhas de dial até timeout. |
| **Autenticação e ACLs** | Token próprio de `Device` (`Authorization: Bearer <token>` no handshake WSS) — funciona igual para nós pessoais, nós com tag, `LaunchDaemon` ou Linux headless. ACL unidirecional (`Device` → `tag:regents-server:443`). | Exige ACL bidirecional e confiança mútua por rede ou mTLS distribuído em cada `Device`. |
| **Criptografia** | Dupla proteção em trânsito: TLS 1.3 (`wss://` com cert Let's Encrypt) encapsulado no túnel WireGuard (ou DERP). | Requer configurar TLS próprio em cada `Device` ou confiar apenas na camada WireGuard (sem TLS na camada HTTP/WS). |

**Decisão arquitetural recomendada:** O daemon do `Device` deve manter uma **conexão WebSocket outbound persistente (`wss://<regents>.ts.net/api/v1/devices/connect`)** com o servidor Regents na VPS, usando multiplexação de mensagens JSON/binárias sobre o mesmo canal (ou gRPC sobre HTTPS se futuramente necessário — lembrando que `tailscale serve` suporta HTTP/2 + `h2c` para `application/grpc` conforme [`serve.go`](https://github.com/tailscale/tailscale/blob/main/ipn/ipnlocal/serve.go), mas **WebSocket sobre HTTPS é mais simples, nativo no ecossistema Rust/Axum/Tokio e imune a edge cases de HTTP/2 framing**).

### 3.2 Comportamento em Sleep/Wake do macOS (`launchd`) e Linux (`systemd`)

#### macOS: Variantes Tailscale e `LaunchAgent` vs `LaunchDaemon`

1. **Variantes Tailscale no macOS ([Tailscale macOS Variants](https://tailscale.com/docs/concepts/macos-variants)):**
   - **Standalone (recomendado) e App Store:** rodam via Network Extension / System Extension no contexto do macOS. Por design, durante sleep do Mac o túnel permanece marcado como ativo (não desconecta automaticamente) e retoma o estado de rede ao acordar — porém conexões TCP longas existentes podem ficar **half-open** após sleep/wake prolongado ou troca de interface.
   - **Open-source `tailscaled` (`LaunchDaemon`):** indicado apenas para Macs headless sem sessão GUI ativa (via `sudo tailscaled install-system-daemon`).
   - Para Macs usados como "home base" (ex.: Mac mini sempre ligado), configurar em *System Settings > Energy*: impedir sleep automático com display desligado e habilitar *Wake for network access*. Para notebooks durante uma tarefa ativa de agente, o daemon do `Device` pode opcionalmente envolver execuções ativas com `caffeinate -i` (impede idle sleep enquanto houver job em andamento, permitindo sleep normal quando ocioso).

2. **`LaunchAgent` vs `LaunchDaemon` para o daemon do Regents no macOS ([Apple Creating Launch Daemons and Agents](https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/CreatingLaunchdJobs.html)):**
   - **Padrão recomendado: `LaunchAgent` por usuário (`~/Library/LaunchAgents/dev.regents.device.plist`).**
     - Motivo: o `Device` do Regents executa CLIs de coding (`claude`, `codex`, `agy`), acessa repositórios no `$HOME` do desenvolvedor, chaves SSH (`ssh-agent`), credenciais no Keychain do usuário e toolchains instaladas em `/opt/homebrew/bin`, `~/.cargo/bin`, etc. Um `LaunchDaemon` rodando como `root` perde acesso ao Keychain de login e ao ambiente de usuário.
   - **Chaves obrigatórias no `launchd.plist`:**
     - `RunAtLoad`: `<true/>` (sobe no login do usuário).
     - `KeepAlive`: `<true/>` (ou dicionário `{ SuccessfulExit: false }` para reiniciar em crash, mas não em `regents device stop` limpo).
     - `ThrottleInterval`: `<integer>5</integer>` (evita restart loop agressivo).
     - **`ProcessType`: `<string>Interactive</string>` ou `<string>Standard</string>` — NUNCA `Background`!** Em `Background`, o macOS aplica throttling agressivo de CPU, disco e rede (App Nap / I/O throttling), causando timeouts de WebSocket e lentidão extrema em compilações/CLIs.
     - `EnvironmentVariables`: definir explicitamente `PATH` incluindo `/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin`, pois `launchd` **não** carrega `.zshrc`/`.bash_profile`!
     - **Não depender apenas de `KeepAlive.NetworkState`:** mudanças de túnel Tailscale não disparam necessariamente transição de `NetworkState` do macOS; o próprio processo do daemon deve gerenciar reconexão continuamente.

#### Linux: `systemd`

- **Padrão para servidores/estações Linux ([`systemd.service(5)`](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html); [`systemd.special(7)`](https://www.freedesktop.org/software/systemd/man/latest/systemd.special.html)):**
  - **Modo usuário (`~/.config/systemd/user/regents-device.service` + `loginctl enable-linger <user>`):** ideal para workstations/VPS de desenvolvimento, rodando sem `root` e mantendo o daemon ativo mesmo após logout SSH.
  - **Modo sistema (`/etc/systemd/system/regents-device.service` com `User=<dev>`):** alternativa para servidores headless dedicados.
- **Diretivas essenciais na unit:**
  ```ini
  [Unit]
  Description=Regents Remote Device Daemon
  Wants=network-online.target
  After=network-online.target tailscaled.service

  [Service]
  Type=simple
  ExecStart=/usr/local/bin/regents-device run
  Restart=always
  RestartSec=5s
  # Evita que o systemd desista de reiniciar após quedas longas de rede
  StartLimitIntervalSec=0

  [Install]
  WantedBy=multi-user.target
  ```
  > Usar `Wants=network-online.target` + `After=network-online.target` (e não apenas `network.target`, que é passivo segundo `systemd.special(7)`). Em units `--user`, `tailscaled.service` é do sistema, então o daemon deve tolerar iniciar antes do túnel subir e reconectar em backoff.

### 3.3 Protocolo de Reconexão, Sleep/Wake e Presença

Conexões TCP/WSS sobrevivendo a um ciclo de sleep/wake ou troca de rede frequentemente entram em estado **half-open** (nenhum pacote `RST`/`FIN` chega ao cliente nem ao servidor). Para garantir presença confiável:

1. **Heartbeat bidirecional (WebSocket Ping/Pong):**
   - Servidor ou `Device` envia WebSocket Ping a cada **15–20s** com deadline de Pong de **10s**.
   - Se o Pong não chegar dentro do deadline, fechar o socket imediatamente (`abort`) e iniciar reconexão.
   - Habilitar `TCP_KEEPALIVE` no socket como camada secundária, mas **nunca depender apenas de TCP keepalive** (defaults do SO chegam a 2 horas).
2. **Detecção ativa de Wake (recuperação em < 2s após abrir o Mac):**
   - **Portável (sem FFI obrigatório):** um ticker de 1s comparando `Instant::now()` (monotônico) com `SystemTime::now()` (wall-clock) — se o salto do wall-clock divergir > 5s do esperado, o host acabou de acordar de sleep; disparar ping imediato com timeout curto (2–3s) ou forçar reconexão limpa.
   - **Nativo opcional:** `IORegisterForSystemPower` / `NSWorkspace.didWakeNotification` no macOS e sinal D-Bus `org.freedesktop.login1.Manager.PrepareForSleep(false)` no Linux.
3. **Backoff exponencial com jitter:**
   - Reconexão com base `1s`, fator `2x`, teto `30s` e *full jitter* (`random(0, min(cap, base * 2^attempt))`), resetando `attempt = 0` somente após conexão estável por ≥ 10s. Isso evita *thundering herd* quando a VPS reinicia durante upgrade.
4. **Presença atômica e prevenção de race condition no servidor:**
   - Cada nova conexão autenticada de um `device_id` gera um `connection_id` único (UUID/contador monotônico).
   - **Last connection wins:** se o `Device` acordou e abriu `conn_2` antes do servidor detectar que `conn_1` (half-open) morreu, o servidor substitui o registro ativo para `conn_2` e fecha `conn_1`. No handler de `on_close(conn_1)`, o servidor **só marca o `Device` como `offline` se `active_connection_id == conn_1`**!
   - Aplicar um *grace period* curto na UI/notificações (ex.: 15–30s) antes de disparar alertas de desconexão, evitando ruído em trocas Wi-Fi ↔ 5G ou upgrades rápidos da VPS.

---

## 4. Instaladores `curl | sh` Idempotentes, Secrets, Backup PostgreSQL e Upgrades

### 4.1 Boas Práticas de Instaladores `curl | sh` Idempotentes

Seguindo o padrão de instaladores de referência como [`https://tailscale.com/install.sh`](https://tailscale.com/install.sh):

1. **Proteção contra download truncado (obrigatório):** Envolver **100%** da lógica em `main() { ... }` e invocar `main "$@"` na última linha do arquivo. Se a conexão HTTP cair no meio do pipe `curl -fsSL ... | sh`, o shell nunca recebe a chamada `main` e nada é executado parcialmente.
2. **POSIX `#!/bin/sh` + `set -eu`:** Máxima compatibilidade em Debian/Ubuntu/Alpine/macOS sem depender de Bash 5. Na linha de comando documentada, usar `curl -fsSL` (`-f` falha em HTTP 4xx/5xx para não passar HTML de erro ao `sh`!).
3. **Armadilha clássica de `stdin` em `curl | sh`:** Quando o script é lido via pipe, `stdin` é o próprio código do script — qualquer `read` sem redirecionamento consome linhas do script e quebra a execução!
   - Para prompts interativos (ex.: `TS_AUTHKEY`, hostname), verificar `[ -r /dev/tty ]` e ler explicitamente com `read -r var < /dev/tty`.
   - Sempre suportar modo 100% não-interativo via variáveis de ambiente (`REGENTS_DIR`, `REGENTS_VERSION`, `TS_AUTHKEY`, `REGENTS_TS_HOSTNAME`, `REGENTS_OWNER_LOGIN`) para uso em cloud-init/Ansible/CI.
4. **Idempotência estrita em re-execuções:**
   - Pré-voo: detectar `docker` e `docker compose version` (Compose v2 plugin; falhar com orientação clara se só existir o legado `docker-compose` v1 ou se o Docker daemon não estiver acessível).
   - **Nunca sobrescrever `.env` ou `./secrets/*` existentes**; apenas gerar arquivos ausentes e adicionar novas chaves com defaults quando necessário.
   - Escrever arquivos de configuração (`compose.yaml`, `config/serve.json`) via arquivo temporário + `mv` atômico (fazendo backup `.bak` se houver customização).
   - Suportar pin de versão (`REGENTS_VERSION=vX.Y.Z`) e verificação de checksum SHA256 quando baixar artefatos/binários (especialmente para o binário do `Device` daemon em Mac/Linux).

### 4.2 Gestão Segura de `.env` e Secrets

- **Permissões restritas desde a criação:** Executar `umask 077` antes de criar `secrets/` e `.env` (`chmod 700 secrets`, `chmod 600 .env secrets/*`), evitando janela de corrida onde o arquivo nasce world-readable (`0644`).
- **Docker Compose `secrets:` em vez de senhas em `environment:` ([Docker Compose Secrets](https://docs.docker.com/reference/compose-file/secrets/)):**
  - Senhas passadas via `environment:` ficam expostas em texto plano em `docker inspect`, logs de debug e `/proc/<pid>/environ`.
  - Montar secrets como arquivos read-only em `/run/secrets/<name>` e usar o padrão `*_FILE` (ex.: `POSTGRES_PASSWORD_FILE=/run/secrets/postgres_password`, suportado nativamente pela imagem oficial `postgres` conforme [`docker-library/docs/postgres`](https://github.com/docker-library/docs/blob/master/postgres/README.md)).
  - O backend Laravel for Rust pode ler `APP_KEY_FILE` / `DB_PASSWORD_FILE` (com fallback para env var em dev local).
- **Geração de entropia no bootstrap:** Gerar senhas e chaves (ex.: `openssl rand -hex 32` ou `head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n'`) somente se o arquivo de secret ainda não existir.
- **Não guardar `TS_AUTHKEY` single-use indefinidamente em `.env`:** Após o primeiro boot bem-sucedido (com `TS_STATE_DIR` populado e `TS_AUTH_ONCE=true`), o `TS_AUTHKEY` single-use já foi consumido e pode ser limpo do `.env` (ou substituído por OAuth client secret restrito a `tag:regents-server` se houver automação de reprovisionamento).

### 4.3 Backup de PostgreSQL e Mudança Estrutural do PostgreSQL 18+

1. **Nunca usar `postgres:latest` — fixar major version (ex.: `postgres:18-alpine` ou `postgres:17-alpine`):**
   - O diretório de dados do PostgreSQL é incompatível entre major versions ([PostgreSQL Upgrading Docs](https://www.postgresql.org/docs/current/upgrading.html)). Um `docker compose pull` com `:latest` quebrará o banco na próxima major release.
2. **Mudança crítica no volume do PostgreSQL 18+ ([`docker-library/docs/postgres`](https://github.com/docker-library/docs/blob/master/postgres/README.md)):**
   - A partir do PostgreSQL 18 ([`docker-library/postgres#1259`](https://github.com/docker-library/postgres/pull/1259)), a imagem oficial alterou o `VOLUME` de `/var/lib/postgresql/data` para **`/var/lib/postgresql`** e `PGDATA` para **`/var/lib/postgresql/18/docker`** (versionado por major release para viabilizar `pg_upgrade --link` no futuro).
   - **Recomendação para o Regents:** Já adotar o layout novo desde o início — usar `postgres:18-alpine` com volume montado em `/var/lib/postgresql` (ou, se iniciar em PG 17, já fazer opt-in explícito com `PGDATA=/var/lib/postgresql/17/docker` e volume em `/var/lib/postgresql`).
3. **Backup lógico consistente (`pg_dump`), nunca cópia bruta de volume em execução ([PostgreSQL Backup Docs](https://www.postgresql.org/docs/current/backup-dump.html)):**
   - Copiar arquivos do volume `pg_data` enquanto o Postgres está rodando gera backups corrompidos.
   - Usar `pg_dump` em formato custom (comprimido, suporta restore seletivo e paralelo):
     ```sh
     docker compose exec -T postgres \
       pg_dump -U regents -d regents --format=custom --no-owner \
       > "./backups/regents-$(date -u +%Y%m%dT%H%M%SZ).dump"
     ```
   - Sempre incluir no backup operacional (em separado e com permissão `0600`) os secrets (`secrets/app_key`, chaves VAPID) — sem `APP_KEY` ou chaves VAPID, dados cifrados no banco ou subscrições Web Push existentes tornam-se inválidos após restore em novo servidor.
   - **Não é obrigatório fazer backup do volume `ts_state`** para recuperação de desastre (basta reautenticar o novo nó na Tailnet), mas preservá-lo em migrações planejadas evita reemissão de certificado Let's Encrypt e troca de chave do nó.
4. **Shutdown gracioso:** Configurar `stop_grace_period: 30s` no serviço `postgres` (a imagem oficial usa `SIGINT` / fast shutdown), garantindo que checkpoints sejam concluídos antes de `SIGKILL`.

### 4.4 Upgrades Sem Perda de Dados

Fluxo recomendado para um comando `regents-ctl upgrade` (instalado junto pelo script `curl | sh` em `/opt/regents/` ou `/usr/local/bin/`):

1. **Snapshot pré-upgrade obrigatório:** Rodar `pg_dump --format=custom` para `./backups/pre-upgrade-<timestamp>.dump` e abortar o upgrade se o dump falhar ou tiver tamanho zero.
2. **Pull antes de parar:** `docker compose pull` baixa as novas imagens enquanto a versão atual continua atendendo.
3. **Migrations forward-only seguras:** Executar migrações de banco antes (ou no startup com advisory lock do PostgreSQL) — `docker compose run --rm app migrate` — garantindo que não haja corrida entre réplicas ou containers reiniciando.
4. **Recriação preservando volumes:** `docker compose up -d --remove-orphans`.
   - **Regra de ouro:** **NUNCA** executar `docker compose down -v` em scripts de upgrade ou reinstalação (a flag `-v` destrói `pg_data` e `ts_state`!).
5. **Verificação pós-upgrade:** Aguardar healthchecks de `postgres`, `tailscale` (`/readyz`) e `app` (`/health`). Em caso de falha, instruir rollback para a tag `REGENTS_VERSION` anterior + restore via `pg_restore --clean --if-exists` usando o dump criado no passo 1.

---

## 5. Checklist de Armadilhas Críticas para Próximos Tickets

Para os tickets de implementação (instalador/Docker, middleware de auth Tailscale e daemon de `Device` remoto):

1. **Auth / Middleware (`Tailscale-User-*`):**
   - Bind estrito em `127.0.0.1` no container `app`; nunca publicar `ports:` no host.
   - Decodificar **RFC 2047 Q-encoding** em `Tailscale-User-Name` e `Tailscale-User-Login`.
   - Rejeitar (`403`) qualquer requisição com `Tailscale-Funnel-Request`.
   - Implementar allowlist / bootstrap de `owner` para impedir que usuários externos (Tailscale Sharing) ou outros membros da Tailnet ganhem acesso admin automático.
   - Invalidar/trocar sessão cookie caso `Tailscale-User-Login` mude no mesmo navegador.
   - **Nunca** usar `Tailscale-User-Login` para autenticar `Device`s (nós com tag não enviam esse header); usar credencial própria de dispositivo.
2. **Instalador & Compose:**
   - Usar `TS_USERSPACE=true` + `TS_AUTH_ONCE=true` + `TS_ENABLE_HEALTH_CHECK=true` + `TS_STATE_DIR=/var/lib/tailscale`.
   - Aumentar `TS_BOOT_TIMEOUT` (ex.: `5m`–`10m`) se suportar login interativo sem `TS_AUTHKEY` (default `60s` causa crashloop).
   - Ler prompts de `/dev/tty` no script `curl | sh`, nunca de `stdin`; encapsular tudo em `main() { ... }; main "$@"`.
   - Fixar major version do `postgres` (`postgres:18-alpine` com volume em `/var/lib/postgresql`) e usar Docker `secrets:` + `POSTGRES_PASSWORD_FILE`.
3. **Daemon de `Device` Remoto:**
   - Conexão outbound persistente `wss://<node>.ts.net/...` com ping/pong (15–20s / timeout 10s), detecção de sleep/wake e backoff exponencial com jitter.
   - No servidor, usar `connection_id` monotônico para impedir que o `on_close` de uma conexão half-open antiga sobrescreva como `offline` uma reconexão nova.
   - No macOS, instalar como **`LaunchAgent`** com `ProcessType=Standard` ou `Interactive` (nunca `Background`) e `PATH` explícito; no Linux, `systemd` com `After=network-online.target tailscaled.service` e `StartLimitIntervalSec=0`.
4. **PWA / SSE / Web Push:**
   - Em SSE, nunca enviar `Content-Length` fixo e enviar heartbeats periódicos para garantir flush imediato no `httputil.ReverseProxy` do `tailscale serve`.
   - Para iOS Web Push, configurar manifest `standalone`, solicitar permissão em gesto explícito após *Add to Home Screen* e garantir que o container `app` tenha saída HTTPS (:443) à internet para alcançar APNs/FCM/Autopush.

---

## 6. Referências (Fontes Primárias)

- **Tailscale — Docker Container Docs:** <https://tailscale.com/docs/features/containers/docker>
- **Tailscale — Serve Docs (`serve-headers`):** <https://tailscale.com/docs/features/tailscale-serve>
- **Tailscale — Enabling HTTPS Certificates:** <https://tailscale.com/docs/how-to/set-up-https-certificates>
- **Tailscale — Auth Keys:** <https://tailscale.com/docs/features/access-control/auth-keys>
- **Tailscale — OAuth Clients:** <https://tailscale.com/docs/features/oauth-clients>
- **Tailscale — Key Expiry:** <https://tailscale.com/docs/features/access-control/key-expiry>
- **Tailscale — Grants (Application Capabilities):** <https://tailscale.com/docs/features/access-control/grants>
- **Tailscale — Sharing:** <https://tailscale.com/docs/features/sharing>
- **Tailscale — macOS Variants:** <https://tailscale.com/docs/concepts/macos-variants>
- **Tailscale — DERP Servers:** <https://tailscale.com/docs/reference/derp-servers>
- **Tailscale — Código-fonte `ipn/ipnlocal/serve.go`:** <https://github.com/tailscale/tailscale/blob/main/ipn/ipnlocal/serve.go>
- **Tailscale — Código-fonte `cmd/containerboot/settings.go`:** <https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/settings.go>
- **Tailscale — Código-fonte `cmd/containerboot/main.go`:** <https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/main.go>
- **Tailscale — Código-fonte `cmd/containerboot/serve.go`:** <https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/serve.go>
- **Tailscale — Código-fonte `cmd/containerboot/health.go`:** <https://github.com/tailscale/tailscale/blob/main/cmd/containerboot/health.go>
- **Tailscale — Oficial `install.sh` (referência de `curl | sh`):** <https://tailscale.com/install.sh>
- **Docker Compose — Services Specification (`network_mode`, `depends_on`, `healthcheck`):** <https://docs.docker.com/reference/compose-file/services/>
- **Docker Compose — Secrets Specification:** <https://docs.docker.com/reference/compose-file/secrets/>
- **Docker Compose — Volumes Specification:** <https://docs.docker.com/reference/compose-file/volumes/>
- **Docker Official Image `postgres` Docs (PG 18+ `PGDATA` & `POSTGRES_PASSWORD_FILE`):** <https://github.com/docker-library/docs/blob/master/postgres/README.md>
- **PostgreSQL Official Docs — SQL Dump (`pg_dump`):** <https://www.postgresql.org/docs/current/backup-dump.html>
- **PostgreSQL Official Docs — Upgrading a PostgreSQL Cluster:** <https://www.postgresql.org/docs/current/upgrading.html>
- **Go Standard Library — `net/http/httputil.ReverseProxy` (`FlushInterval` & streaming):** <https://pkg.go.dev/net/http/httputil>
- **MDN — Secure Contexts:** <https://developer.mozilla.org/en-US/docs/Web/Security/Defenses/Secure_Contexts>
- **MDN — Service Worker API:** <https://developer.mozilla.org/en-US/docs/Web/API/Service_Worker_API>
- **MDN — Push API:** <https://developer.mozilla.org/en-US/docs/Web/API/Push_API>
- **IETF — RFC 8292 (VAPID for Web Push):** <https://datatracker.ietf.org/doc/html/rfc8292>
- **IETF — RFC 2047 (MIME Header Extensions / Q-Encoding):** <https://datatracker.ietf.org/doc/html/rfc2047>
- **WebKit — Web Push for Web Apps on iOS and iPadOS:** <https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/>
- **Apple Developer — Creating Launch Daemons and Agents (`launchd.plist`):** <https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/CreatingLaunchdJobs.html>
- **systemd — `systemd.service(5)`:** <https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html>
- **systemd — `systemd.special(7)` (`network-online.target`):** <https://www.freedesktop.org/software/systemd/man/latest/systemd.special.html>
