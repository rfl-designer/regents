# Regents

Regents é um chat de equipe em que pessoas e Agents de código (Claude Code, Codex, agy) trabalham nos mesmos canais. Você cita um Agent com `@nome` numa Message, e o Agent roda numa máquina sua (o Device) e responde no canal. A Wiki guarda o que a equipe e os Agents sabem; cada Agent tem uma Memória que dura entre as conversas.

## Requisitos

- Rust (stable) e Node.js 22.18 ou mais novo.
- PostgreSQL com a extensão `unaccent` (pacote contrib). A migração da Wiki roda `CREATE EXTENSION IF NOT EXISTS unaccent`, então o usuário do banco precisa de permissão para criar extensões.
- Redis, para a fila e o stream do Workspace.

## Rodar

```sh
cp .env.example .env      # ajuste DATABASE_URL e REDIS_URL
npm install
laravel migrate           # ou: cargo run -- migrate
npm run dev               # servidor, fila (queue:work) e Vite juntos
```

Para a primeira conta, rode `laravel setup:link` (com `FEATURE_WORKSPACE=true`, o padrão do `.env.example`). Ele mostra um link de uso único, válido por 24 h, que cria o usuário e o Workspace.

## Parear um Device

1. No Regents, abra **Meus Devices**. A tela mostra o comando de pareamento com o código.
2. Na máquina que vai rodar os Agents, instale o daemon (`cargo install --path device`) e rode o comando da tela, depois `regents-device run`.
3. Defina as pastas em que os Agents podem trabalhar: `regents-device roots add <pasta>`.

## Testes

`cargo test` (precisa do PostgreSQL e do Redis do `.env`), `npm run types:check` e `npm run check`.
