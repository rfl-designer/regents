# Auditoria de Primitivas — `laravel-rust` 0.1.2

**Issue:** `rfl-designer/regents#4`  
**Escopo:** Levantamento contra fontes primárias (código-fonte instalado da crate `laravel-rust 0.1.2` e suas subcrates `laravel-rust-*-0.1.2` em `~/.cargo/registry/src/index.crates.io-*/`) das capacidades nativas vs. lacunas que exigem crates complementares para sustentar a arquitetura do **Regents**.

**Configuração atual do projeto (`Cargo.toml`):**

```toml
laravel-rust = { version = "0.1", features = ["database-postgres", "redis", "sqs"] }
```

> **Nota sobre documentação embarcada:** o manifesto publicado de `laravel-rust-0.1.2/Cargo.toml` (linhas 18–25) exclui `/docs` do tarball do crates.io; todas as afirmações abaixo foram verificadas diretamente nos arquivos `.rs` e doc-comments das crates `laravel-rust-0.1.2` e `laravel-rust-*-0.1.2`.

---

## Resumo Executivo (Nativo vs. Complementar)

| Área | Status no `laravel-rust 0.1.2` | O que já é nativo | O que exige feature/crate complementar |
| --- | --- | --- | --- |
| **1. Broadcast & WebSockets** | Parcial (Web sim; Devices não) | Protocolo Pusher/Reverb (`laravel::broadcast`), canais `public`/`private`/`presence`, `POST /broadcasting/auth` com `Channels`, live Inertia props, Redis Pub/Sub (`laravel::redis`) | Ativar feature `reverb` (ou Reverb externo) para Web; **adicionar `axum` com feature `ws`** (e `tokio-tungstenite` no cliente/daemon) para WebSocket bidirecional com `Device`s remotos |
| **2. SSE & Streaming HTTP** | **100% Nativo** | `laravel::http::sse::EventStream`, `EventStream::channel`, `Event::id` (`Last-Event-ID`), `Streamed`, `JsonStream`, `laravel::stream` (`stream!`, `try_stream!`) | **Nenhuma crate extra necessária** |
| **3. Workflows, Filas & Scheduler** | **Workflows e Filas 100% Nativos; Scheduler apenas estático** | `laravel::workflow` durável em Postgres (`Run::step`, `sleep`, `wait_for`, `inbox_for`, `Wait::timeout`, `Token<T>`, `resume_url`, `webhook_url`, CLI completo); `laravel::queue` (`database`/`redis`/`sqs`, `chain`, `batch`, `debounce`); `laravel::schedule` estático | **Adicionar crate de cron (ex.: `cronexpr`)** para parsing/agendamento dinâmico de `Routine`s no DB com suporte a timezones (o `cronexpr` interno de `laravel-rust-schedule` é privado e somente UTC) |
| **4. DB, Models, Search & PostgreSQL** | **Quase 100% Nativo** | `pgvector` nativo (`db::Vector`, `table.vector()`, `table.vector_index()` HNSW, `Column::cosine_distance`), FTS `tsvector` + GIN (`table.full_text()`, `db::search`), busca semântica/híbrida com RRF (`laravel::search`), `jsonb` + `@>`/`jsonb_exists`, `db::query!` raw SQL, `db::sqlx` re-exportado | Ativar feature **`search`** em `laravel-rust`; usar `laravel::db::sqlx::postgres::PgListener` para `LISTEN/NOTIFY` (sem crate extra); raw SQL para `CREATE EXTENSION vector`, índices vetoriais não-cosine/IVFFlat ou GIN `jsonb_path_ops` |
| **5. Auth & Middleware** | **Nativo extensível** | Session auth (`Auth<U>`, `Authenticated<U>`, `Authenticate`), `RequestGuard` + `Authenticate::via::<G>()`, `#[policy]` com `Access::deny_as_not_found()`, `Middleware` / `#[middleware]`, `TrustProxies` | Lógica de aplicação (sem crate extra): middleware/extractor de `Workspace` + middleware/guard `Tailscale-User-*` com **validação obrigatória de peer TCP confiável** |

---

## 1. `broadcast`, `routes/channels.rs` e WebSockets

### 1.1 O que existe nativamente

- **Arquitetura de Broadcast (`laravel-rust-events-0.1.2/src/broadcast.rs`, `src/broadcast/reverb.rs`):**
  - Baseada no protocolo **Pusher / Laravel Reverb**: o backend publica eventos via HTTP `POST /apps/{app_id}/events` com assinatura HMAC-SHA256 e `body_md5` (`reverb::publish`, `reverb::signed_query`).
  - Eventos marcados com `#[event(broadcast(...))]` ou implementando `trait Broadcast` (`laravel-rust-http-0.1.2/src/broadcast/mod.rs:180-230`) são entregues por padrão via job enfileirado `laravel.broadcast.deliver.v1` (`Delivery` em `laravel-rust-events-0.1.2/src/broadcast.rs:215-240`, 3 tentativas, backoff 1s/5s, respeitando `after_commit` de transações DB), ou sincronamente com `immediately`.
  - Suporte nativo a **Live Inertia Props** via `Broadcast::broadcast_props()` (`laravel-rust-http-0.1.2/src/broadcast/mod.rs:220-223`, `laravel-rust-events-0.1.2/src/broadcast.rs:312-316`).
- **Drivers de broadcast suportados (`laravel-rust-core-0.1.2/src/config/broadcasting.rs:97-107`):**
  - `ConnectionConfig` possui **apenas três variantes**: `Reverb(Reverb)`, `Log` e `Discard`.
  - **Não existe driver `redis` em `laravel::broadcast`.** O Redis só atua como:
    1. `BROADCAST_QUEUE_CONNECTION=redis` (fila de entrega dos jobs de broadcast até o Reverb), ou
    2. Pub/Sub genérico diretamente via `laravel::redis::Connection::{publish, subscribe, psubscribe}` (`laravel-rust-redis-0.1.2/src/redis/connection.rs:209-288`), que expõe `Subscription` implementando `Stream<Item = Message>` com reconexão automática por 30s (`subscription.rs:13-106`, apenas em servidor standalone — não em Redis Cluster).
- **Servidor Reverb embutido (`reverb` feature):**
  - `laravel-rust-0.1.2/Cargo.toml:151` define a feature opcional `reverb = ["dep:laravel_reverb"]`, que registra o comando `reverb:start` (`laravel-rust-0.1.2/src/foundation/commands.rs:30-31`). Essa feature ainda **não está habilitada** no `Cargo.toml` do projeto.
  - Configurações em `laravel-rust-core-0.1.2/src/config/reverb.rs`: `host`, `port`, `tls`, `allowed_origins`, `ping_interval` (60s), `activity_timeout` (30s), `max_message_size` (10.000 bytes), `max_connections`, `max_channels_per_connection` (1.000), `client_events: ClientEvents::{All, Members, None}`, `rate_limit`.
- **Canais e autorização (`laravel-rust-http-0.1.2/src/broadcast/mod.rs` e `channels.rs`):**
  - Suporta `Channel::public`, `Channel::private` (`private-`) e `Channel::presence` (`presence-`). Nomes até 200 bytes com ASCII `[A-Za-z0-9_\-=@,.;]`.
  - Canais criptografados (`private-encrypted-`) são **explicitamente rejeitados com `403`** (`channels.rs:293-294`).
  - `Routing::channels` (`channels.rs:471-477`) registra `POST /broadcasting/auth` no grupo `web` com `.scope_bindings()` (sessão + CSRF + model binding escopado, ex.: `workspaces.{workspace}.sessions.{session}`).
  - Handlers em `Channels::private` retornam `bool | Result<bool>` e em `Channels::presence` retornam `Option<Member> | Result<Option<Member>>`. Falhas de autenticação ou model ausente são convertidas em `403` (`rejected`, `channels.rs:391-402`). O grant é assinado com `grant()` (`broadcast/mod.rs:266-283`) e enviado com `Cache-Control: no-store, private`.
  - Para usar outro path/middleware (ex.: autenticação por token em vez de cookie/CSRF), `Channels` implementa `laravel::routing::Handler` e pode ser montado manualmente em qualquer rota `POST`.

### 1.2 Bidirecionalidade: Clientes Web vs. `Device`s remotos

- **Clientes Web (browser / Inertia):** `broadcast` + Reverb (ou SSE) atende muito bem para push server -> browser, presença de usuários e atualização reativa de UI.
- **`Device`s remotos (daemons locais/remotos conectados ao control plane):** `laravel::broadcast`/Reverb **não serve como protocolo bidirecional de controle/execução** pelos seguintes motivos verificados no código:
  1. **Unidirecional no backend:** o backend Rust só faz `HTTP POST` de saída para `/apps/{id}/events` (`reverb.rs:31-58`); não há mecanismo nativo de webhooks/callbacks do Reverb para o backend processar mensagens enviadas por clientes. `ClientEvents` (whispers `client-*`) apenas fazem relay peer-to-peer entre inscritos no canal.
  2. **Limites de protocolo Pusher:** `max_message_size` padrão de 10 KB, payloads obrigatoriamente objetos JSON (`Message::new`, `broadcast.rs:199-203`), sem controle nativo de framing binário, backpressure, RPC request/response ou desconexão/heartbeat controlados diretamente pelo Rust.
  3. **Axum sem feature `ws` por padrão:** tanto `laravel-rust-0.1.2/Cargo.toml:264-269` quanto `laravel-rust-http-0.1.2/Cargo.toml` dependem de `axum = "0.8"` apenas com `features = ["original-uri", "matched-path"]` (sem `ws`).

### 1.3 O que será complementar

- Como `laravel-rust` re-exporta `axum` 0.8 (`laravel-rust-0.1.2/src/lib.rs:140`) e `laravel::routing::Router` aceita qualquer handler com extractors Axum (`FromRequestParts`/`FromRequest` em `laravel-rust-http-0.1.2/src/routing/handler.rs:89-124`), o caminho mais limpo para o túnel de **`Device`s remotos** é:
  - Adicionar `axum = { version = "0.8", features = ["ws"] }` no `Cargo.toml` do Regents (unificação de features do Cargo ativa `axum::extract::ws::WebSocketUpgrade` diretamente nos handlers do `Router`, sem precisar subir outro servidor HTTP).
  - No daemon/CLI do `Device`, usar `tokio-tungstenite` (com `rustls-tls-webpki-roots`).
  - Para multi-instância do servidor HTTP, rotear comandos/eventos entre nós usando `laravel::redis::Connection::{publish, subscribe}` já disponível nativamente.

---

## 2. `stream` (SSE e Streaming HTTP Incremental)

### 2.1 O que existe nativamente

O suporte a streaming incremental e Server-Sent Events (SSE) é **nativo e completo**:

- **`laravel::stream` (`laravel-rust-0.1.2/src/stream.rs`, `laravel-rust-core-0.1.2/src/stream.rs`):**
  - Re-exporta `Stream`, `StreamExt`, `TryStreamExt`, `BoxStream`, `iter`, `once`, `empty` (de `futures-util`) e as macros `stream!` / `try_stream!` (de `async-stream`), dispensando essas dependências diretas no app.
- **Server-Sent Events — `laravel::http::sse` (`laravel-rust-http-0.1.2/src/http/sse.rs`):**
  - `EventStream::new(stream)` e `EventStream::channel(|sse: Sender| async move { ... })`:
    - O modo `channel` usa `tokio::sync::mpsc::channel(16)` (backpressure automático), roda o produtor em `tokio::spawn` preservando o `Context` do request e o `tracing::Span` (`streamed.rs:193-199`).
    - Se o cliente desconectar, `Sender::send` retorna `Error` com `ClientGone` (status `499`), permitindo encerrar o produtor com `?` sem poluir logs de erro (`sse.rs:177-182`, `streamed.rs:180-189`).
  - `Event::new(name, data)`, `Event::message(data)`, `Event::id(id)`:
    - Suporta payloads `String`/`&str`, `Html`, `View` (renderizado lazy) e `laravel::http::Json<T>` (`sse.rs:341-372`).
    - Suporte a **`Last-Event-ID`** via `Event::id(...)` (o handler lê o header `Last-Event-ID` com `request.header("last-event-id")` para retomar streams de logs/tokens após reconexão).
  - **Produção/Proxies:**
    - Insere `x-accel-buffering: no` automaticamente (`sse.rs:221-223`).
    - Envia keep-alive comment a cada 15s por padrão (ajustável via `.keep_alive(30.seconds())`, `sse.rs:159-162`).
    - **Graceful shutdown:** acoplado a `context.shutdown()` via `.take_until(context.shutdown())` (`sse.rs:213-216`, testado em `laravel-rust-0.1.2/src/tests/http_sse.rs`). No shutdown, encerra sem emitir o evento terminal `</stream>`, sinalizando ao browser para reconectar.
    - Evento final `update` com `</stream>` (compatível com `@laravel/stream`), customizável com `.end_with(...)` ou desativável com `.without_end_event()`.
- **Chunked Streaming e JSON Streaming (`laravel-rust-http-0.1.2/src/http/streamed.rs`):**
  - `Streamed::new` / `Streamed::channel`: streaming arbitrário chunk-a-chunk (ex.: `text/plain`, `text/markdown`, NDJSON), com `x-accel-buffering: no`, compatível com `@laravel/stream-react`, sem buffering pelos middlewares do grupo `web` (`streamed.rs:35-38`).
  - `JsonStream::new` / `JsonStream::try_new`: streaming de arrays JSON grandes (ex.: sobre `cursor()` de queries).

### 2.2 Lacunas / Crates complementares

- **Nenhuma crate extra é necessária** para SSE ou HTTP chunked streaming no backend.
- **Cuidado operacional:** `EventStream::channel` possui buffer fixo de 16 eventos; para streaming de stdout/tokens de alta frequência vindos de um `Device`, convém agrupar/coalescer chunks ou drenar via canal intermediário (ex.: Redis Pub/Sub ou `tokio::sync::broadcast` com policy de lag) para não travar o produtor de execução do agente quando um cliente Web está lento.

---

## 3. `workflow`, `queue` e `schedule`

### 3.1 Workflows duráveis (`laravel::workflow` — `laravel-rust-workflow-0.1.2`)

O framework possui um **motor completo de workflows duráveis por replay** — encaixe direto para aprovações humanas (**HITL**), orquestração de sessões/runs de agentes e fluxos multi-etapa que sobrevivem a restarts e deploys:

- **Modelo de execução (`workflow/run.rs`, `workflow/advance.rs`):**
  - Struct com `#[derive(laravel::queue::Queueable)]` e bloco `#[workflow(name = "...", queue = "...")]` implementando `async fn handle(self, run: &Run, ...) -> laravel::Result<T>` (e `failed` opcional).
  - Cada avanço roda como um job na fila (`laravel.workflow.advance.v1`, `advance.rs:397-440`, timeout 1h, 10 tentativas), sob um **lease de 60s renovado automaticamente a cada 20s** (`LEASE = 60s`, `renewing` em `advance.rs:30, 262-278`).
  - **Determinismo verificado em runtime:** todo I/O precisa estar dentro de `run.step(name, fut)`. Aguardar algo fora de um step falha o run explicitamente (`Driven::Outside`, `advance.rs:189-200`).
  - `Run::step`: memoiza resultado JSON no store; retries configuráveis (`.tries(n)`, `.backoff([...])`, `.timeout(span)`), padrão 3 tentativas com backoff 10s/60s; `workflow::fatal(err)` encerra sem retry; `workflow::retry_after(when, err)` honra `Retry-After`; `workflow::current_step().key()` fornece chave de idempotência estável `<run_id>:<step_name>` (`run.rs:686-690, 725-773`).
- **Pausa/Retomada durável, Sinais e Timeouts para HITL (`workflow/run.rs`, `workflow/token.rs`, `workflow/url.rs`):**
  - **Sleep durável:** `run.sleep(span)` / `run.sleep_until(time)` (não ocupa worker; reagenda job delayed).
  - **Sinal único (HITL approval):** `run.wait_for::<T>(token)` ou `run.wait::<T>()` com **`Token<T>` tipado em tempo de compilação** (`token.rs:50-69`).
  - **Múltiplos sinais ordenados (Inbox):** `run.inbox_for::<T>(token)` / `run.inbox::<T>()` com `inbox.next().await`, entregando mensagens em ordem FIFO, inclusive as que chegaram enquanto o run executava outros steps. **Limite rígido:** `INBOX_READS = 1000` leituras por inbox por run (`run.rs:29, 1098-1104`) — loops muito longos devem iniciar um novo run (continue-as-new manual).
  - **Timeouts nativos:** `Wait::timeout(span)` -> `TimedWait<T>` retorna `Result<Option<T>>` (`None` quando expira o prazo, liberando o token com `store.stop_waiting`, `run.rs:918-963, 1011-1017`).
  - **Retomada segura:**
    - `workflow::resume(token, value)` retorna `Resumed::{Delivered, NotFound, Pending}` e **aguarda `after_commit`** quando chamado dentro de uma transação DB (`workflow.rs:221-251`).
    - `PendingStart::claim(token)` (`start.rs:167-180`) reserva o token no início do run, eliminando race conditions onde a resposta externa chega antes do workflow alcançar `wait_for`.
    - `PendingStart::unique(key)` garante unicidade de runs ativos (`Started::{New, Existing, Pending}`, `start.rs:58-137`).
    - `PendingStart::attribute(k, v)` + `Run::set_attribute(k, v)` gravam metadados indexáveis na tabela `workflow_attributes` (ideal para `workspace_id`, `agent_id`, `approval_state`).
  - **URLs assinadas de aprovação e webhooks (`workflow/url.rs`):**
    - `wait.resume_url(value)?.expires(3.days())` e `wait.webhook_url()` geram URLs HMAC-assinadas (`/_workflow/resume`) ou apontam para handlers próprios via `.respond(handler, params)` recebendo extractor `Resume<T>` (executando middlewares como `Authenticate` antes de retomar o run, e rejeitando `HEAD` com `405` contra link-checkers, `url.rs:141-198, 254-304`).
- **Persistência e Operação (`config/workflow.rs`, `workflow/commands.rs`):**
  - Store padrão `database` (`DatabaseStore`) com macro de migration `laravel::workflow::tables!()` criando 5 tabelas (`workflow_runs`, `workflow_steps`, `workflow_waits`, `workflow_resumes`, `workflow_attributes`). Também existe store `memory` (testes) e extensibilidade via `StoreConfig::custom`.
  - Comandos CLI embutidos: `workflow:list` (com `--status`, `--name`, `--attribute`, `--json`), `workflow:show`, `workflow:retry`, `workflow:cancel`, `workflow:recover` (re-enfileira runs vencidos ou com lease expirado) e `workflow:prune`.

### 3.2 Filas (`laravel::queue` — `laravel-rust-queue-0.1.2`)

- **Drivers nativos (`laravel-rust-0.1.2/src/queue.rs:40-43`):** `database`, `redis` (feature `redis`), `sqs` e `cloud` (feature `sqs`), `sync`, `discard`, mais drivers customizados (`Drivers::extend`).
- **Recursos (`laravel-rust-queue-0.1.2/src/queue.rs`):**
  - `#[derive(Queueable)]` + `#[job(queue, tries, max_errors, backoff, timeout, retry_for, debounce_for)]`, com `failed`, `middleware` e `debounce_id`.
  - Orquestração: `queue::chain` (sequencial), `queue::batch` (paralelo com `then`/`catch`/`finally`, `find_batch`, `cancel_batch`), `queue::bulk`, e `after_commit` automático dentro de transações DB.
  - Operação: `laravel::queue::tables!()` para driver database; comandos `queue:work`, `queue:retry`, `queue:restart`, `queue:pause`/`queue:continue` (coordenados pelo cache store compartilhado).

### 3.3 Scheduler (`laravel::schedule` — `laravel-rust-schedule-0.1.2`)

- **O que existe nativamente (`schedule/mod.rs`, `task.rs`, `frequencies.rs`):**
  - Registro via `#[schedule::tasks]` ou `ApplicationBuilder::with_schedule`: suporta `schedule.call(...)`, `schedule.job(...)`, `schedule.command(...)`, `schedule.exec(...)` e `schedule.shell(...)`.
  - Frequências: cron de 5 campos (`Task::cron`), helpers fluentes (`every_minute`, `hourly`, `daily_at`, `weekly_on`, etc.) e repetições sub-minuto (`every_second` até `every_thirty_seconds`).
  - Controle de concorrência: `.without_overlapping()`, `.on_one_runner()` (usa o cache store configurado — ex.: Redis ou Database), `.blocking()`, hooks `before`/`after`/`on_success`/`on_failure`.
  - Execução via `schedule:run` (chamado a cada minuto por cron/systemd) ou `schedule:work` (loop contínuo local/container), `schedule:list --json`, `schedule:interrupt`.
- **Lacunas críticas para `Routine`s dinâmicas do Regents:**
  1. **Definição estática no boot:** `Schedule` é montado na inicialização da aplicação e validado em `ScheduleInternals::check`; não há API para adicionar/remover agendamentos dinamicamente em runtime a partir do banco de dados.
  2. **Parser de cron privado e apenas UTC:** `laravel-rust-schedule-0.1.2/src/schedule/expression.rs` usa a crate `cronexpr` em `pub(super) struct Expression` (não exportado) e fixa explicitamente `UTC` (`format!("{} UTC", ...)` em `expression.rs:10`, sem suporte a timezone por tarefa no `Task`).
- **Solução recomendada (crate complementar):**
  - Registrar **uma única tarefa estática** no `Schedule` (`schedule.call(dispatch_due_routines).name("routines:tick").every_minute().on_one_runner().without_overlapping()`).
  - Essa tarefa consulta no PostgreSQL rotinas com `enabled = true AND next_run_at <= NOW()` usando `FOR UPDATE SKIP LOCKED`, dispara o respectivo Job/Workflow e calcula o próximo `next_run_at`.
  - Adicionar **`cronexpr`** (já transitiva na árvore, compatível com `jiff` usado pelo `laravel-rust`) ao `Cargo.toml` do Regents para validar expressões cron cadastradas pelo usuário e calcular próximas execuções respeitando o timezone do `Workspace`/usuário.

---

## 4. `db`, `model`, `search` e PostgreSQL

### 4.1 `pgvector` — **Suporte Nativo de Primeira Classe**

Diferente do que se poderia assumir em uma versão `0.1.2`, **`laravel-rust` já implementa suporte nativo ao `pgvector` no PostgreSQL**:

- **Tipo e codificação binária (`laravel-rust-database-0.1.2/src/db/neutral/value.rs:83-88, 322-385`):**
  - `laravel::db::Vector` e o wrapper interno `PgVector` implementam `sqlx::Type<Postgres>` (`PgTypeInfo::with_name("vector")`) e `sqlx::Encode<Postgres>` diretamente no protocolo binário do `pgvector` — **não é necessário adicionar a crate `pgvector`** para armazenar, ler ou comparar embeddings!
- **Schema Builder / Migrations (`db/schema/blueprint.rs:411, 495`; `db/schema/compile.rs:537-539`):**
  - `table.vector("embedding", 1536)` cria coluna `vector(1536)`.
  - `table.vector_index("embedding")` compila no PostgreSQL para:
    ```sql
    CREATE INDEX [CONCURRENTLY] "..." ON "..." USING hnsw ("embedding" vector_cosine_ops)
    ```
- **Query Builder e Models (`model/column.rs:528-545`; `db/builder/compile.rs:680-684`):**
  - `Column<M, Vector>::cosine_distance` (e `db::vector(...)`) compila diretamente para o operador `(<col> <=> <vector>)` do `pgvector`.
- **Ressalvas / Raw SQL necessário:**
  - `CREATE EXTENSION IF NOT EXISTS vector` deve ser criado em uma migration via `tx.query(...).statement().await?`. Boa notícia: `migrate:fresh` no PostgreSQL **preserva extensões** (`db/migrations.rs:53-56`).
  - `table.vector_index(...)` gera apenas HNSW com `vector_cosine_ops` com parâmetros padrão; caso precise de `m`/`ef_construction`, `halfvec`, IVFFlat ou `vector_ip_ops`/`vector_l2_ops`, usar raw SQL em migration com `&AnyConnection` (para permitir `CONCURRENTLY`).

### 4.2 Full-Text Search (`tsvector`) e Busca Híbrida (`laravel::search`)

- **FTS nativo no Query Builder e Migrations (`db/schema/blueprint.rs:484`, `schema/compile.rs:522-533`, `builder/compile.rs:1021-1050, 1564-1578`):**
  - `table.full_text(["title", "body"]).language("portuguese")` gera índice GIN:
    `CREATE INDEX ... USING gin ((to_tsvector('portuguese', coalesce("title", '')) || to_tsvector('portuguese', coalesce("body", ''))))`.
  - `db::search` suporta os modos PostgreSQL `Natural` (`plainto_tsquery`), `Phrase` (`phraseto_tsquery`) e `Websearch` (`websearch_to_tsquery`), além de ranking via `ts_rank(...)` e qualquer configuração de idioma ASCII/underscore válida (`portuguese`, `english`, `simple`, etc.).
- **Busca Semântica e Híbrida nativa via feature `search` (`laravel-rust-0.1.2/src/search.rs`, `laravel-rust-search-0.1.2/src/search/{query.rs, semantic.rs}`):**
  - Habilitando `features = ["search"]` em `laravel-rust`, o framework oferece `#[model(searchable(embedding(dimensions = N)))]` com `#[search]`, `#[search(prefix)]`, `#[search(full_text)]`, `#[search(weight = 3)]`, `#[search(filterable, sortable)]`.
  - Engine padrão é `database` (executa direto no PostgreSQL sem serviço externo!), com suporte opcional a Meilisearch, Typesense e Turbopuffer e sincronização assíncrona (`SEARCH_QUEUE=true`).
  - `Model::search(terms).semantic().min_similarity(0.5)` e `Model::search(terms).hybrid().weights(text, semantic)` fundem o ranking textual (`tsvector`) e o ranking vetorial (`<=>`) usando **Reciprocal Rank Fusion (RRF)** nativo (`RANK_CONSTANT = 60.0`, `FUSED = 1000`, `DEFAULT_MIN_SIMILARITY = 0.4` em `semantic.rs:24-31, 122-155`), bastando registrar um embedder com `app.search().embed_with(...)` (processado em batches de 100).
  - **Limitações de `laravel::search` para Wiki/Memory:**
    1. A coluna vetorial do modelo searchable é fixa como `embedding` (`EMBEDDING_COLUMN`).
    2. Filtros na API `Query::filter` aceitam apenas comparações simples por chamada (sem composições booleanas `&`/`|`/`!`), e buscas `.semantic()`/`.hybrid()` não aceitam `.order_by(...)` adicional (`query.rs:56-68, 573-606`).
    3. RRF é limitado aos top 1.000 hits de cada lado e faz 2 queries (`pluck(key)`) + 1 `find_many` em memória. Para queries complexas (ex.: decay temporal na pontuação de memórias ou `tsvector` pré-computado com pesos `setweight(A/B/C)`), usar `db::query!` raw SQL.

### 4.3 JSONB

- **Totalmente nativo (`db/schema/blueprint.rs:238-246`, `db/neutral/json.rs`, `db/builder/compile.rs:812-825, 906-995`):**
  - Migrations: `table.jsonb("payload")` e `table.json("...")`; índice GIN via `.index("payload").algorithm("gin")` (`schema/compile.rs:516-520`).
  - Tipagem Rust: `#[derive(db::Json)]`, `laravel::db::Json<T>`, `serde_json::Value` e `Vec<T>` para `T: JsonElement`.
  - Query Builder: leitura de caminhos JSON (`->` / `->>` com cast `::jsonb`), `json_contains` compilado para `coalesce(... @> $1, false)` e `json_has_key` compilado para `jsonb_exists(...)`.
  - Para índices parciais ou `jsonb_path_ops`, usar raw SQL na migration.

### 4.4 Migrations, Raw SQL e `LISTEN`/`NOTIFY`

- **Migrations (`laravel-rust-0.1.2/src/db/mod.rs:55-76`, `db/migrations.rs`):**
  - Arquivos Rust compilados no binário via `laravel::db::migrations!("database/migrations")`, **somente forward** (`pub async fn migrate(...)`).
  - Aceitam `&mut AnyTransaction<'_>` (transacional) ou `&AnyConnection` (fora de transação, obrigatório para `CREATE INDEX CONCURRENTLY`).
- **Raw SQL (`db.rs:191-250`):**
  - `db::query!("SELECT ... WHERE id = {id} AND role IN ({...roles})")` com bind parametrizado automático (sem risco de SQL injection), `#[derive(db::FromRow)]` com suporte a `#[db(json)]` e `#[db(rename = "...")]`.
  - Nota: a macro `db::query!` rejeita `?` literal (conflito com operadores JSONB `?`, `?|`, `?&` do Postgres); nesses casos usar `connection.query("...").bind(...)` ou funções equivalentes como `jsonb_exists(...)` (`db.rs:200-202`).
- **`LISTEN`/`NOTIFY` no PostgreSQL:**
  - **Não existe API high-level de Postgres `LISTEN/NOTIFY` no framework.** Atenção para não confundir: `laravel::db::listen` (`db.rs:1039`) é um callback de telemetria/debug para inspecionar queries SQL executadas.
  - **Acesso nativo sem crate extra:** `laravel::db::sqlx` re-exporta diretamente `sqlx` (`db.rs:379`, `laravel-rust-0.1.2/src/db/mod.rs:42`) já compilado com `sqlx/postgres` via feature `database-postgres`. Assim, `laravel::db::sqlx::postgres::PgListener::connect(&url)` (ou `connect_with` via `Connection<Postgres>::native_pool()`, embora `native_pool` seja `#[doc(hidden)]` em `connection.rs:139-146`) funciona sem adicionar dependências.
  - Ainda assim, quando Redis já estiver no stack, **`laravel::redis::Connection::{publish, subscribe}` é preferível a `LISTEN/NOTIFY`** por já trazer reconexão automática (`Subscription`) e não manter conexões dedicadas presas no PostgreSQL.

---

## 5. `auth` e `middleware` (Multi-Workspace + `Tailscale-User-*`)

### 5.1 O que existe nativamente

- **Session Guard (`laravel-rust-http-0.1.2/src/auth/mod.rs`, `guard.rs`, `middleware.rs`):**
  - `AuthConfig::session::<P>()` registra **um único session guard** por aplicação (`auth/mod.rs:525-540`; chamar duas vezes dá panic).
  - O guard armazena `_auth.web` na sessão com fingerprint HMAC da senha (trocar senha invalida sessões em outros dispositivos, `guard.rs:648-699`), suporta `remember_web` cookie criptografado (400 dias), `Auth<User>`, extractor `Authenticated<User>`, middleware `Authenticate`, `RedirectIfAuthenticated` e `#[policy]`.
  - Policies suportam `Access::deny_as_not_found()` (`policy.rs:61-64`), ideal para esconder existência de recursos entre workspaces (retornando `404` em vez de `403`).
- **Pipeline padrão de middleware (`laravel-rust-http-0.1.2/src/defaults.rs:12-30`):**
  - **Global:** `SecurityHeaders` -> `TrustHosts` -> `HandleCors` -> `SpoofMethods` -> `TrimStrings` -> `ConvertEmptyStringsToNull`.
  - **`web`:** `EncryptCookies` -> `StartSession` -> `PreventRequestForgery` (CSRF).
  - **`api`:** vazio por padrão.
  - `TrustProxies` roda no kernel **antes de qualquer middleware** (`proxies.rs:18-19`).
  - Middlewares customizados implementam `trait Middleware` ou usam `#[middleware]`, podendo extrair partes do request (`__extract` via `FromRequestParts`) e injetar extensões com `request.extensions_mut().insert(...)` (`pipeline.rs:48-75`).
- **`RequestGuard` (`auth/mod.rs:490-500`, `auth/middleware.rs:127-159`):**
  - Permite autenticação stateless por request (ex.: API keys, Bearer tokens de `Device` ou headers confiáveis) usando `Authenticate::via::<G>()`.
  - Insere `RequestUser<U>` nas extensões do request e limpa o `AuthCache` para que `Auth<U>`, `Authenticated<U>` e `request.user::<U>()` enxerguem o usuário autenticado pelo guard (`middleware.rs:143-158`, `guard.rs:336-367`).

### 5.2 Extensão para múltiplos `Workspace`s

O framework não tem multi-tenancy embutido, mas todas as primitivas se encaixam sem crates externas:

1. **Resolução do Workspace ativo:**
   - Via prefixo de rota (`/w/{workspace}/...` com `.scope_bindings()` para model binding automático escopado ao workspace) **e/ou** `current_workspace_id` salvo na `Session` (com drivers `database` ou `redis` nativos).
2. **Middleware + Extractor tipado:**
   - Middleware `ResolveWorkspace` (no grupo `web` autenticado e nas rotas de API) valida a associação `user <-> workspace` (usando `#[laravel::once]` para evitar queries duplicadas no mesmo request), insere `WorkspaceContext` (workspace + role do membro) em `request.extensions_mut()`.
   - Extractor `CurrentWorkspace(WorkspaceContext)` implementando `axum::extract::FromRequestParts<()>` para handlers lean, mais `HandleInertiaRequests` compartilhando o workspace atual e a lista de workspaces do usuário como props globais.
3. **Isolamento:**
   - Policies (`#[policy]`) recebendo `(&User, &Workspace, &Resource)` (policies aceitam até 3 argumentos além de `&User`, `policy.rs:145-148`) e retornando `Access::deny_as_not_found()` em violações cross-workspace.

### 5.3 Autenticação complementar via `Tailscale-User-*`

- **Dois padrões suportados nativamente:**
  1. **Browser / Inertia (`web`):** um middleware `AuthenticateTailscale` inserido no grupo `web` **depois** de `StartSession` e **antes** de `Authenticate`. Se o request vier de um proxy Tailscale confiável e trouxer `Tailscale-User-Login` (e `Tailscale-User-Name` / `Tailscale-User-Profile-Pic`), e o usuário ainda não estiver logado (ou estiver logado com outro login), faz lookup/JIT-provision do `User` e chama `Auth::<User>::of(request.parts()).await?.login(&user).await?`. Isso preserva 100% da sessão normal, CSRF, Inertia e `POST /broadcasting/auth` sem quebrar login tradicional por senha quando acessado fora do Tailscale.
  2. **API / CLI / Automação (`api`):** implementar `RequestGuard` (ex.: `TailscaleOrTokenGuard`) e proteger rotas com `Authenticate::via::<TailscaleOrTokenGuard>()`.
- **Achado crítico de segurança (`laravel-rust-http-0.1.2/src/http/middleware/proxies.rs:32-39, 96-107`):**
  - `TrustProxies::apply` remove apenas os 6 headers padrão (`forwarded`, `x-forwarded-for`, `x-forwarded-host`, `x-forwarded-port`, `x-forwarded-prefix`, `x-forwarded-proto`) quando o peer não é confiável.
  - **Ele NÃO remove `Tailscale-User-*`!**
  - Portanto, o middleware/guard de Tailscale **deve obrigatoriamente validar o endereço TCP do peer direto** (`request.extension::<axum::extract::ConnectInfo<SocketAddr>>()`) contra uma allowlist explícita configurada em `src/config/` (ex.: `127.0.0.1`/`::1` para `tailscale serve` no mesmo host, ou o CIDR interno do container sidecar Tailscale). Se o peer não estiver na allowlist, os headers `Tailscale-User-*` devem ser **completamente ignorados** (nunca confiar em `request.ip()`, pois `request.ip()` pode vir de `X-Forwarded-For`).

---

## 6. Implicações Arquiteturais para o Regents

1. **Streaming de agentes e logs:** usar `laravel::http::sse::EventStream::channel` + `Event::id` (com `Last-Event-ID`) para streaming Web (stdout, tokens, status de execução) — zero dependências extras, backpressure e shutdown gracioso já resolvidos. Reservar `laravel::broadcast` (+ feature `reverb`) apenas se a UI precisar de presença/live Inertia props em tempo real; para o túnel bidirecional com **`Device`s remotos**, adicionar **`axum` com feature `ws`** no próprio servidor do Regents + `tokio-tungstenite` no daemon + `laravel::redis` Pub/Sub para fan-out entre réplicas.
2. **HITL (aprovações humanas e pausas longas):** adotar **`laravel::workflow`** com `DatabaseStore` (`laravel::workflow::tables!()`) como backbone de execução durável de aprovações e orquestrações longas (`wait_for<ApprovalDecision>` + `.timeout(...)` + `PendingStart::claim` + `workflow::resume` transacional). Rodar `queue:work` e agendar `workflow:recover` + `workflow:prune`. Atenção ao teto de 1.000 leituras por `Inbox` em sessões conversacionais muito longas.
3. **Wiki e Memory (busca híbrida sem serviço extra):** habilitar a feature **`search`** em `laravel-rust` e usar PostgreSQL + `pgvector` nativo (`table.vector`, `table.vector_index` HNSW, `table.full_text` GIN + `laravel::search` com `.hybrid()` RRF). Isso elimina a necessidade de Meilisearch/Qdrant no MVP mantendo busca lexical + semântica no mesmo Postgres; recorrer a `db::query!` raw SQL apenas para `CREATE EXTENSION IF NOT EXISTS vector` e pontuações customizadas (ex.: decay temporal em Memory).
4. **Routines (agendamentos dinâmicos por Workspace):** manter 1 tick estático por minuto no `laravel::schedule` (`on_one_runner` + `without_overlapping`) consultando rotinas vencidas no Postgres com `FOR UPDATE SKIP LOCKED`, e adicionar **`cronexpr`** no `Cargo.toml` para validar expressões cron e calcular `next_run_at` com suporte a timezone do Workspace.
5. **Auth multi-workspace + Tailscale:** combinar o session guard único do `laravel::auth` com middleware/extractor `CurrentWorkspace`, `#[policy]` usando `Access::deny_as_not_found()` (404 cross-tenant), e um middleware `AuthenticateTailscale` (no grupo `web`, pós-`StartSession`) que valida obrigatoriamente `ConnectInfo<SocketAddr>` contra proxies Tailscale confiáveis antes de ler `Tailscale-User-*`.
