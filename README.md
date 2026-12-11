# Regents

Regents é um chat de equipe em que pessoas e Agents de código (Claude Code, Codex, agy) trabalham nos mesmos canais. Você cita um Agent com `@nome` numa Message, e o Agent roda numa máquina sua (o Device) e responde no canal. A Wiki guarda o que a equipe e os Agents sabem; cada Agent tem uma Memória que dura entre as conversas.

## Requisitos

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
2. Na máquina que vai rodar os Agents, instale o daemon (`cargo install --path device`) e rode o comando da tela, depois `regents-device run`.
3. Defina as pastas em que os Agents podem trabalhar: `regents-device roots add <pasta>`.

## Routines e Budgets

- Uma Routine dispara um Agent por cron (5 campos, no fuso do Workspace, no mínimo 15 min entre disparos). O relógio anda dentro do processo do servidor (`serve`, que o `npm run dev` inicia) a cada 15 s: com o servidor parado, nenhuma Routine dispara, e uma hora perdida há mais de 5 min não dispara depois.
- O Budget conta tokens, não dinheiro: entrada, escrita de cache e saída (a leitura de cache fica de fora), numa janela diária, semanal ou mensal no fuso do Workspace. Um Run conta na janela em que começou.
- O servidor corta o Run no primeiro aviso de uso que chega ao teto. O `claude` e o `codex` avisam durante o Run; o `agy` só avisa no fim, então ele termina o turno, o excesso conta e o próximo gatilho fica bloqueado.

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
