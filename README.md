# Regents

Regents é um chat de equipe em que pessoas e Agents de código (Claude Code, Codex, agy) trabalham nos mesmos canais. Você cita um Agent com `@nome` numa Message, e o Agent roda numa máquina sua (o Device) e responde no canal. A Wiki guarda o que a equipe e os Agents sabem; cada Agent tem uma Memória que dura entre as conversas.

## Instalar numa VPS

Você precisa de uma VPS Linux (amd64 ou arm64) com Docker e Docker Compose v2, e de uma Tailnet com MagicDNS e HTTPS ligados.

```sh
curl -fsSL https://github.com/rfl-designer/regents/releases/latest/download/install.sh | sudo sh
```

O instalador grava tudo em `/opt/regents`, entra na Tailnet, sobe os containers e mostra o link de uso único que cria o `Owner`. O app atende pela Tailnet, e nenhuma porta fica aberta na VPS. Numa instalação nova, o instalador pergunta pelo PublicAccess (padrão: não). Depois do link, o guia **Primeiros passos** leva até o primeiro Run.

O instalador também oferece usar a VPS como Device. Para isso o próprio host precisa estar na Tailnet, porque o nó da instância vive dentro do Docker.

O repositório e o pacote no GHCR precisam ser públicos para que esse comando funcione em outra máquina sem credencial.

### O comando `regents`

| Comando | O que faz |
| --- | --- |
| `sudo regents status` | Containers, versão, endereço, PublicAccess, anexos e último backup |
| `sudo regents public-access on\|off\|status` | Liga, desliga ou mostra o PublicAccess |
| `sudo regents logs [serviço…] [-f]` | Logs dos containers |
| `sudo regents backup` | Faz um backup agora |
| `sudo regents restore <nome>` | Troca o banco, os anexos e a `APP_KEY` pelos do backup |
| `sudo regents upgrade [versão]` | Faz um backup e instala a versão |
| `sudo regents setup-link` | Gera outro link de setup |
| `sudo regents user:reset-password <email>` | Define uma senha nova e reativa o User |
| `sudo regents user:reset-totp <email>` | Remove o app autenticador, encerra as sessões e imprime um link para cadastrar outro |
| `sudo regents user:disable <email>` | Encerra as sessões e revoga os Devices do User |
| `sudo regents uninstall [--purge]` | Remove os containers; com `--purge`, apaga também os dados |

Os backups diários ficam em `/opt/regents/backups`, na mesma máquina, e cada um contém a `APP_KEY`, que abre os segredos do banco. Copie a pasta para outro lugar seguro.

### PublicAccess: entrar de fora da Tailnet

O PublicAccess é desligado por padrão. Ligado, o mesmo endereço `https://<nó>.ts.net` responde também na internet, pelo Tailscale Funnel. Pela internet, o login exige a senha e o código de um app autenticador, que o User cadastra na página da conta. Pela Tailnet, nada muda. Um Device continua a precisar da Tailnet.

Para ligar, dê o atributo `funnel` ao nó na policy da Tailnet (`nodeAttrs`, em https://login.tailscale.com/admin/acls) e rode `sudo regents public-access on`. Se um User perde o app autenticador, rode `sudo regents user:reset-totp <email>` e envie a ele o link impresso: vale 24 h e pede a senha atual.

### Entrar com o Tailscale

Na página da conta, um User pode ligar a identidade dele na Tailnet ao login. Depois disso ele entra sem senha a partir dos aparelhos dele. A senha continua a valer.

## Requisitos para desenvolver

- Rust (stable) e Node.js 22.18 ou mais novo.
- PostgreSQL com a extensão `unaccent` (pacote contrib). A migração da Wiki roda `CREATE EXTENSION IF NOT EXISTS unaccent`, então o usuário do banco precisa de permissão para criar extensões.
- Redis, para a fila e o stream do Workspace.

## Rodar

```sh
laravel key:generate      # cria o .env com a APP_KEY (ou: cargo run -- key:generate); ajuste DATABASE_URL e REDIS_URL
npm install
laravel migrate           # ou: cargo run -- migrate
npm run dev               # servidor, fila (queue:work) e Vite juntos
```

Para a primeira conta, rode `laravel setup:link` (com `FEATURE_WORKSPACE=true`, o padrão do `.env.example`). Ele mostra um link de uso único, válido por 24 h, que cria o usuário e o Workspace.

## Parear um Device

1. No Regents, abra **Meus Devices**. A tela mostra o comando de pareamento com o código.
2. Na máquina que vai rodar os Agents, execute o comando da tela. Numa instância instalada pelo `install.sh`, ele baixa o daemon, mostra o código de pareamento e cria o serviço. Em desenvolvimento, instale o daemon antes (`cargo install --path device`), rode o comando da tela e depois `regents-device service`.
3. Defina as pastas em que os Agents podem trabalhar: `regents-device roots add <pasta>`.

## Routines e Budgets

- Uma Routine dispara um Agent por cron (5 campos, no fuso do Workspace, no mínimo 15 min entre disparos). O relógio anda dentro do processo do servidor (`serve`, que o `npm run dev` inicia) a cada 15 s: com o servidor parado, nenhuma Routine dispara, e uma hora perdida há mais de 5 min não dispara depois.
- O Budget conta tokens, não dinheiro: entrada, escrita de cache e saída (a leitura de cache fica de fora), numa janela diária, semanal ou mensal no fuso do Workspace. Um Run conta na janela em que começou.
- O servidor corta o Run no primeiro aviso de uso que chega ao teto. O `claude` e o `codex` avisam durante o Run; o `agy` só avisa no fim, então ele termina o turno, o excesso conta e o próximo gatilho fica bloqueado.

## Worktrees das Tasks

Quando o Agent de uma Task tem a raiz num repositório git com `origin`, o Run da Task não trabalha na sua cópia. O daemon cria um worktree só da Task, em `<pasta do daemon>/worktrees/<id da Task>/<repositório>` (por padrão `~/.config/regents-device/worktrees/`), na branch `regents/task-<id>`. A branch parte da branch padrão do `origin`, depois de um `git fetch`.

- O Agent não vê o que só existe na sua cópia: commits sem push, mudanças fora de commit, `.env` e `node_modules`.
- Duas Tasks do mesmo repositório rodam ao mesmo tempo, cada uma na sua pasta.
- Quando a Task chega à última Column, o daemon remove o worktree se ele está limpo e tudo está no `origin`. A branch `regents/task-<id>` fica no repositório.
- Se há mudança fora de commit ou commit fora do `origin`, o daemon não apaga nada e a Thread da Task avisa. Faça o commit e o push, ou descarte a mudança, e mova a Task para a última Column de novo.
- Um worktree com submódulo, ou com um repositório dentro de uma pasta ignorada, o daemon não apaga. Confira com `git -C <pasta>/<submódulo> log --branches --not --remotes` (e o mesmo no repositório aninhado), faça o push do que aparecer e só então rode `git worktree remove --force <pasta>`: o `--force` apaga junto o repositório do submódulo.
- Se a branch da Task foi mesclada com squash e apagada no `origin`, e o seu próprio `fetch` poda as branches (`fetch.prune`), o daemon não consegue provar o envio e guarda o worktree: remova com `git worktree remove <pasta>` depois de conferir.
- O cartão de aprovação mostra a pasta real do Run.

## Quando um Run falha

- A resposta do Agent diz o motivo curto. **Detalhes** mostra o gatilho, o Device, o modelo, os horários, os tokens, o código de saída e o fim do `stderr` da CLI.
- **Reexecutar** cria um Run novo com o mesmo pedido, na mesma conversa. A resposta antiga fica como está. O Run novo gasta tokens do Budget.
- As abas **Runs** do Agent e do Device listam os Runs e dizem como terminou a última nova tentativa de cada falha.
- O daemon troca o valor de cada AgentSecret por `***` antes de enviar qualquer texto. Um valor com menos de 8 caracteres, ou codificado (base64, URL), não é trocado.
- Na máquina do Device, `regents-device logs` mostra o log mais novo do daemon; com `--follow`, segue as linhas novas.
- O Sentry fica desligado. Com `SENTRY_DSN` no `.env`, os erros do servidor vão para ele.

A tela **Auditoria** (`Owner` e `Admin`) mostra quem mudou o quê na configuração do Workspace, com o valor antes e depois. O dono de um Device vê os eventos dele na aba **Auditoria** do Device.

Três flags, todas ligadas por padrão. Cada uma, em `false`, tira só uma parte:

- `FEATURE_RUN_COPY`: o botão "Copiar detalhes" do painel.
- `FEATURE_RUN_TOTALS`: os totais da janela acima da lista de Runs.
- `FEATURE_AUDIT_LINKS`: os links da Auditoria para a página do que mudou.

## Notificações

O Regents envia Web Push (aprovações, menções, mensagens). O que o push exige:

- O `queue:work` precisa estar de pé: todo push sai por um job. O `npm run dev` já o inicia; em produção, rode-o à parte.
- O servidor precisa de saída HTTPS para `fcm.googleapis.com`, `*.push.services.mozilla.com` e `web.push.apple.com`. Sem ela, o push falha e só fica um log.
- `APP_URL` em `https://`. O VAPID usa a URL como `sub`; com `http://` ele cai para `mailto:regents@localhost`. O celular só ativa o push numa página HTTPS, e no iPhone só pelo app na Tela de Início.
- Três flags, todas ligadas por padrão. Cada uma, em `false`, tira só uma parte:
  - `FEATURE_PUSH_ACTIONS`: os botões Aprovar e Rejeitar da notificação de pedido.
  - `FEATURE_CHANNEL_MUTE`: o item "Silenciar" por um tempo nos canais e nas conversas.
  - `FEATURE_DND_SUMMARY`: o aviso do que chegou durante o Não perturbe.

## Testes

`cargo test` (precisa do PostgreSQL e do Redis do `.env`), `npm run types:check` e `npm run check`.

Os testes apagam o banco em que rodam. Rode-os com `DATABASE_URL=postgres://postgres@127.0.0.1/regents_test cargo test`: o harness recusa um banco cujo nome não termina em `_test`.
