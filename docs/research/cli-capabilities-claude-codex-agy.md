# Capacidades Programáticas das CLIs `claude`, `codex` e `agy`

- **Ticket Wayfinder:** [rfl-designer/regents#3](https://github.com/rfl-designer/regents/issues/3)
- **Data da coleta:** 2026-12-01
- **Escopo:** Investigação contra fontes primárias (binários instalados localmente, JSON Schema gerado pelo binário e documentação oficial first-party) das capacidades programáticas/headless de `claude` (Claude Code), `codex` (OpenAI Codex CLI) e `agy` (Google Antigravity CLI) para execução remota controlada em um `Device`.

## Versões e binários inspecionados localmente

| CLI | Binário verificado na máquina | Versão |
| --- | --- | --- |
| `claude` | `/Users/rafaeloliveira/.local/bin/claude` (symlink para `~/.local/share/claude/versions/2.1.334`) | `2.1.334 (Claude Code)` |
| `codex` | `/opt/homebrew/bin/codex` (symlink para `@openai/codex/bin/codex.js`) | `codex-cli 0.172.0` |
| `agy` | `/Users/rafaeloliveira/.local/bin/agy` *(nota: não existe em `/opt/homebrew/bin/agy`; o instalador padrão posiciona em `~/.local/bin/agy`)* | `1.5.19` |

---

## Resumo Executivo

A principal descoberta arquitetural desta pesquisa é que **invocações one-shot puras (`claude -p`, `codex exec`, `agy -p`) NÃO oferecem paridade para HITL remoto, cancelamento limpo sem matar o processo nem streaming bidirecional**:

- **`claude -p`**, **`codex exec`** e **`agy -p`** são unidirecionais por padrão: se uma ferramenta exigir aprovação humana sem handler dedicado, `claude -p` nega a chamada, `codex exec` não expõe prompt interativo e `agy -p` aplica **soft-deny** silencioso (além de `agy --input-format stream-json` rejeitar explicitamente `control_request`/`control_response` com `exit 2`).
- Por outro lado, **todas as três CLIs já oferecem um protocolo bidirecional estruturado sobre `stdio` (JSONL / JSON-RPC 2.0)** que suporta sessões multi-turno, streaming de eventos, pausas para aprovação humana (HITL) e cancelamento limpo de turno mantendo a sessão viva:
  1. **`claude`**: `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages` (protocolo `control_request`/`control_response` usado pelo Claude Agent SDK) **ou** `PreToolUse` com `permissionDecision: "defer"` (exclusivo do Claude Code, permite encerrar o processo durante aprovações longas e retomar com `--resume`).
  2. **`codex`**: `codex app-server` (JSON-RPC 2.0 sobre `stdio://`, `unix://` ou `ws://` com auth; schema oficial exportável via `codex app-server generate-json-schema`).
  3. **`agy`**: `agy acp` (servidor **Agent Client Protocol v1** JSON-RPC 2.0 sobre `stdio`, com `--process-per-session` para isolamento e HTTP MCP configurado pelo cliente).

**Implicação direta para o Regents:** o daemon no `Device` deve abstrair um contrato comum de runtime bidirecional (`start_session`, `resume_session`, `send_turn`, `cancel_turn`, `respond_approval`, `stream_events`) com **3 adapters de protocolo dedicados** (`ClaudeStreamJsonAdapter`, `CodexAppServerAdapter`, `AgyAcpAdapter`), reservando os modos one-shot (`-p` / `exec`) apenas para jobs curtos sem HITL.

---

## Matriz Comparativa Consolidada

| Dimensão | `claude` (Claude Code `2.1.334`) | `codex` (Codex CLI `0.172.0`) | `agy` (Antigravity CLI `1.5.19`) |
| --- | --- | --- | --- |
| **1. Modo programático / headless** | One-shot: `claude -p` (`--print`); bidirecional: `--input-format stream-json --output-format stream-json` (+ Agent SDK TS/Python) | One-shot: `codex exec` (`-` para stdin); bidirecional: `codex app-server` (JSON-RPC 2.0 `stdio`/`unix`/`ws`) | One-shot: `agy -p` (`--print`/`--prompt`); multi-turno unidirecional: `--input-format stream-json`; bidirecional: `agy acp` (ACP v1 `stdio`) |
| **1. Working directory (`cwd`)** | Herda `cwd` do processo; `--add-dir <dirs...>`; `-w`/`--worktree` (sem flag `--cwd` no root) | `-C`/`--cd <DIR>` + `--add-dir` + `--worktree` em `exec`; `params.cwd` em `thread/start` e `turn/start` | Herda `cwd` do processo em `-p` (`--add-dir`, `--project`); `params.cwd` em `session/new` no `agy acp` |
| **1. Seleção de modelo** | `--model <alias\|id>`, `--fallback-model`, `--effort <low..max\|ultracode>` | `-m`/`--model` ou `-c model="..."`; `params.model` + `params.effort` em `app-server` (`model/list`) | `--model <slug>` (falha com exit 1 se inválido; listar com `agy models`), `--effort <low..max>`; session options em `acp` *(3P restrito a allowlist de clientes)* |
| **2. Streaming & eventos** | NDJSON (`stream-json`): `system/init`, `stream_event` (text/thinking/tool deltas com `--include-partial-messages`), `assistant`, `user`, `result`, `--forward-subagent-text`, `--include-hook-events`, `--json-schema` | `exec --json` (JSONL): `thread.started`, `turn.*`, `item.*`; `app-server`: JSON-RPC com deltas granulares (`agentMessage`, `reasoning/summaryTextDelta`, `reasoning/textDelta`, `commandExecution/outputDelta`, `turn/diff/updated`, `turn/plan/updated`) | `stream-json` (NDJSON): `init`, `step_update` (`text_delta`, `tool_info`, `subagent_info`, `usage`), `result`, `--json-schema`; `agy acp`: `session/update` (texto, tool calls, diffs inline, pensamentos, elicitation) |
| **3. Sessões & retomada** | JSONL local em `~/.claude/projects/<proj>/<id>.jsonl` (`CLAUDE_CONFIG_DIR`); `--resume <id\|name\|path>`, `--continue`, `--session-id <uuid>`, `--fork-session`, `--no-session-persistence`. **Atenção:** flags de runtime não persistem no `--resume` em `-p` | Rollout/SQLite paginado em `$CODEX_HOME`; `codex exec resume <id\|--last>`, `exec fork`, `--ephemeral`; `app-server`: `thread/resume` (`excludeTurns: true`), `thread/fork`, `thread/list`, `thread/compact/start`, `thread/revert` | SQLite em `~/.gemini/antigravity-cli` + `transcript.jsonl`; `--conversation`/`-r`/`--resume <id>`, `--continue`/`-c`; `agy conversations list\|clean\|compact`; `agy acp`: load/resume/list/close. Sem flag `--ephemeral` |
| **4. Injeção de MCP** | **Excelente per-run:** `--mcp-config <file\|json...>` + `--strict-mcp-config` (isolamento total). Suporta `stdio`, `sse`, `http`, `ws`. Erros reportados em `system/init.mcp_server_errors` | **Forte per-run:** `-c mcp_servers.<name>...` + `--ignore-user-config` em `exec`/`app-server`; `params.config` em `thread/start`. Suporta `stdio` e Streamable HTTP (`required = true`, `enabled_tools`, `default_tools_approval_mode`) | **Lacuna em `-p`:** sem `--mcp-config` nem `--strict-mcp-config` (só `~/.gemini/config/mcp_config.json`, `<ws>/.agents/mcp_config.json`, plugins). **Em `agy acp`:** `mcpServers` por sessão em `session/new` (requer `--process-per-session` para HTTP MCP). Apenas `stdio` e Streamable HTTP |
| **5. HITL remoto & hooks** | **3 mecanismos:** (a) `canUseTool` / `control_request` / `--permission-prompt-tool` (pausa indefinida); (b) `PreToolUse` com `decision: "defer"` (encerra processo e retoma depois via `--resume`, **apenas 1 tool call/turno**); (c) hooks `PreToolUse` e `PermissionRequest` (`command`, `http`, `mcp_tool`, timeout 600s). `--bare` desabilita hooks | **Em `exec`:** sem HITL bidirecional; hooks `PreToolUse`/`PermissionRequest` (`command`/`mcp_tool`, só `allow`/`deny`, sem `ask`/`defer`). **Em `app-server`:** HITL bidirecional nativo (`item/commandExecution/requestApproval`, `item/fileChange/requestApproval`, `item/permissions/requestApproval`, `item/tool/requestUserInput`, `mcpServer/elicitation/request`) | **Em `-p`:** sem HITL (soft-deny automático; `control_request` dá exit `2`); `PreToolUse` hook apenas `command` (timeout padrão 30s). **Em `agy acp`:** HITL bidirecional nativo via `session/request_permission` (pausa turno até Allow/Deny) + elicitation forms |
| **6. Tokens, custo USD e budget** | Emite `usage`, `modelUsage` (inclui subagentes; `usage` sozinho **exclui** subagentes) e `total_cost_usd` (estimativa client-side). **Único com `--max-budget-usd <amount>`**. Em assinatura, `total_cost_usd` é estimativa em preço de lista, não fatura | Emite tokens (`input`, `cached`, `cacheWrite`, `output`, `reasoning`, `total`, `modelContextWindow`) via `turn.completed` / `thread/tokenUsage/updated`. **Sem custo USD** e **sem `--max-budget-usd`**. Contas ChatGPT expõem `account/rateLimits/read` e `account/usage/read` no `app-server` | Emite `usage` (`input_tokens`, `output_tokens`, `thinking_tokens`, `cache_read_tokens`, `total_tokens`) por step e acumulado no `result`. **Sem custo USD** e **sem `--max-budget-usd`**. Planos usam cotas 5h/semanal + AI Credits (`/usage` indisponível em `stream-json`) |
| **7. Cancelamento limpo** | SDK `interrupt()` (`control_request`, mantém sessão viva, retorna `error_during_execution`); `SIGINT` (encerra turno limpo); `SIGTERM` (mata árvore Bash, roda `SessionEnd`, sai com código `143` sem `result`); `claude stop <id>` para `--bg` | **`app-server`:** `turn/interrupt` `{ threadId, turnId }` (encerra com `status: "interrupted"`, limpa aprovações pendentes, mantém thread viva); **`exec`:** `SIGINT`/`SIGTERM` no processo filho (hook `Interrupt`) | **`agy acp`:** `session/cancel` (encerra tool calls abertas e abandona `request_permission`, mantém sessão viva); **`-p`:** `SIGINT` (`status: "INTERRUPTED"` / `terminationReason: "USER_CANCELED"`), `--print-timeout`; fechar `stdin` em `stream-json` drena turno atual e sai com `0` |

---

## Análise Detalhada por Dimensão

### 1. Invocação não-interativa/headless, Working Directory e Seleção de Modelo

#### `claude` (Claude Code)
- **Invocação headless:** `-p` / `--print` executa sem TUI, pula o diálogo de workspace trust e sai com `0` em sucesso ou não-zero em erro ([Headless docs](https://code.claude.com/docs/en/headless.md)). Aceita stdin piped até **10 MB** (acima disso falha explicitamente). Não pode ser combinado com `--bg` nem `--cloud <descrição>`.
  - **Modo `--bare`:** reduz latência de startup pulando auto-descoberta de hooks, skills, plugins, MCP servers, auto-memory e `CLAUDE.md` (define `CLAUDE_CODE_SIMPLE=1`). **Restrição crítica:** em `--bare`, Claude Code **nunca lê OAuth nem keychain** (exige `ANTHROPIC_API_KEY`, `apiKeyHelper` via `--settings`, ou Bedrock/Vertex/Foundry) e **não executa hooks** de usuário/projeto/SDK — portanto `--bare` **não serve** quando o usuário roda via assinatura Claude Pro/Max ou quando o orquestrador depende de hooks ([Headless — bare mode](https://code.claude.com/docs/en/headless.md)).
- **Working directory:** não há flag `--cwd` no comando principal `claude` (apenas em `claude agents --cwd <path>`). O daemon precisa configurar `cwd` ao fazer `spawn` do processo. Diretórios extras são autorizados via `--add-dir <directories...>` e worktrees isolados via `-w` / `--worktree [name]`. Se o `cwd` for deletado no meio da sessão, o processo continua vivo emitindo warning em `stream-json`.
- **Seleção de modelo:** `--model <alias|full-name>` (ex.: `sonnet`, `opus`, `haiku`, `fable`, ou ID completo), `--fallback-model <csv>` (fallback automático quando o primário está indisponível/sobrecarregado) e `--effort <low|medium|high|xhigh|max|ultracode>` ([CLI reference](https://code.claude.com/docs/en/cli-reference.md)). Em sessões bidirecionais do SDK, o modelo também pode ser trocado mid-session (`setModel()`).

#### `codex` (OpenAI Codex CLI)
- **Invocação headless (`codex exec`):** subcomando dedicado para execução não-interativa (`codex exec [OPTIONS] [PROMPT]`, ou `codex exec -` para ler o prompt completo de `stdin`; se prompt e `stdin` forem fornecidos juntos, `stdin` é anexado como bloco `<stdin>`). Por padrão, `codex exec` **exige estar em um repositório Git** (use `--skip-git-repo-check` fora de repositórios Git) e roda em sandbox `read-only` ([Non-interactive mode](https://learn.chatgpt.com/docs/non-interactive-mode.md)).
  - **Mudança importante na v0.172.0:** a flag legada `--full-auto` **não é mais suportada**; deve-se usar `--sandbox workspace-write` ou `--approve-for-me`.
- **Invocação stateful (`codex app-server`):** servidor JSON-RPC 2.0 longo, pensado para clientes ricos (VS Code, JetBrains, integradores). Suporta `--listen stdio://` (padrão), `--listen unix://[PATH]` e `--listen ws://IP:PORT` (com `--ws-auth capability-token|signed-bearer-token`, `--ws-token-file` / `--ws-shared-secret-file` e health probes `/healthz`, `/readyz`), além de gerenciamento de daemon via `codex app-server daemon start|stop|restart|bootstrap` ([Codex App Server](https://learn.chatgpt.com/docs/app-server.md)).
- **Working directory:** `codex exec` aceita `-C, --cd <DIR>`, `--add-dir <DIR>` e `--worktree`. Em `codex app-server`, `cwd` é parâmetro explícito em `thread/start`, `thread/resume` e pode ser sobrescrito por turno em `turn/start` (`codex_app_server_protocol.v2.schemas.json`: `ThreadStartParams.cwd`).
- **Seleção de modelo:** `-m, --model <MODEL>` ou `-c model="..."` em `codex exec` (além de `--oss --local-provider lmstudio|ollama`). Em `app-server`, descobre modelos via `model/list` e define `model`, `effort` (`low|medium|high|...`) e `serviceTier` em `thread/start` e `turn/start`.

#### `agy` (Google Antigravity CLI)
- **Invocação headless (`agy -p` / `stream-json`):** `-p` (`--print` / `--prompt`) executa um único prompt, imprime a resposta em `stdout` e envia diagnósticos/progresso/avisos para `stderr` ([Headless mode](https://antigravity.google/docs/cli/headless.md)). Para múltiplos turnos no mesmo processo sem overhead de inicialização, usa-se `agy --input-format stream-json --output-format stream-json` — **não passar `-p` junto**, pois qualquer prompt via `-p` é descartado nesse modo.
  - Credenciais devem existir previamente em cache (login interativo via `agy` ou `agy acp --login`, ou `GEMINI_API_KEY` / ADC Vertex AI); sem credenciais em ambiente sem TTY, sai com erro `authentication required` em vez de travar.
- **Invocação stateful (`agy acp`):** inicia um servidor **Agent Client Protocol (ACP) v1** sobre `stdio` (JSON-RPC 2.0). Aceita `--sandbox`, `--dangerously-skip-permissions`, `--add-dir`, `--agent`, `--process-per-session`, `--log-file` e `--disable-telemetry` ([Other editors (ACP)](https://antigravity.google/docs/ide/extensions/acp.md)).
- **Working directory:** em `agy -p`, herda o `cwd` do processo (não há flag `--cwd`); `--add-dir` (repetível) adiciona diretórios extras ao workspace, e `--project <id|name>` / `--new-project` vinculam projetos configurados. Em `agy acp`, o cliente especifica `cwd` em `session/new` (além de suportar multi-root workspaces).
- **Seleção de modelo:** `--model <slug>` (listar slugs com `agy models`) e `--effort <low|medium|high|xhigh|max>`, além de `--agent <name>`. Diferente da TUI, `agy -p` **não faz fallback silencioso** se o modelo for desconhecido — falha com `exit 1` e `status: "ERROR"`.
  - **Restrição crítica em `agy acp`:** a documentação oficial registra que, embora modelos Gemini estejam disponíveis para qualquer cliente ACP, **modelos third-party (Claude/GPT via Antigravity) só são oferecidos a uma lista específica de clientes** (JetBrains IDEs, Android Studio, Android Performance Analyzer, Zed e Xcode) ([Other editors (ACP) — Models](https://antigravity.google/docs/ide/extensions/acp.md)). Um cliente ACP customizado (como o Regents) receberá apenas modelos Gemini via `agy acp` a menos que use `agy -p` ou verifique o comportamento de `clientInfo`.

---

### 2. Formatos de Streaming de Saída e Eventos Estruturados

#### `claude`
- `--output-format text | json | stream-json` (NDJSON).
- Com `--output-format stream-json --verbose --include-partial-messages`:
  - `system` (`subtype: "init"`): reporta `session_id`, `model`, `tools`, `mcp_servers`, `mcp_server_errors`, `plugins`, `plugin_errors` e `capabilities` (ex.: `interrupt_receipt_v1`, `interrupt_cancel_queued_v1`).
  - `system` (`subtype: "api_retry"`, `"status"`, `"permission_denied"`, `"plugin_install"`).
  - `hook_started` / `hook_progress` / `hook_response` (sempre para `SessionStart`/`Setup`; demais eventos com `--include-hook-events`).
  - `stream_event`: deltas brutos da Messages API (`text_delta`, `thinking_delta`, `input_json_delta` para tool calls).
  - `assistant` / `user`: blocos completos (`text`, `thinking`, `tool_use`, `tool_result`), com `parent_tool_use_id` para correlacionar subagentes (`--forward-subagent-text` inclui texto e thinking de subagentes aninhados).
  - `result`: envelope final por turno com `subtype` (`success`, `error_during_execution`, `error_max_budget_usd`, etc.), `stop_reason` (incluindo `"tool_deferred"`), `result`, `structured_output` (quando `--json-schema` é passado), `usage`, `modelUsage`, `total_cost_usd` e `permission_denials`.
- **Protocolo bidirecional (`--input-format stream-json`):** `stdin` recebe linhas NDJSON `{"type":"user","message":{"role":"user","content":...}}` (aceita texto e blocos `image` base64), além de envelopes `control_request`/`control_response` para permissões (`can_use_tool`), interrupção (`interrupt`) e mutações de sessão (`set_permission_mode`, `set_model`). `--replay-user-messages` ecoa mensagens de usuário em `stdout` como confirmação.

#### `codex`
- **Modo `codex exec --json`:** emite JSONL em `stdout` com tipos `thread.started` (`thread_id`), `turn.started`, `item.started`, `item.completed`, `turn.completed` (com `usage`), `turn.failed` e `error`. Os itens tipados incluem `agent_message`, `reasoning`, `command_execution`, `file_change`, `mcp_tool_call`, `web_search` e `plan`. Saída estruturada via `--output-schema <FILE>` e cópia da última mensagem em arquivo via `-o <FILE>` ([Non-interactive mode](https://learn.chatgpt.com/docs/non-interactive-mode.md)).
- **Modo `codex app-server`:** protocolo JSON-RPC 2.0 completo (sem o header `"jsonrpc":"2.0"` no fio; 1 objeto por linha em `stdio://` ou 1 frame de texto por mensagem em `ws://`). O binário local gera o contrato exato da versão com `codex app-server generate-json-schema --out <dir>` ou `generate-ts`.
  - **Lifecycle de turno e itens:** `thread/started`, `thread/status/changed`, `turn/started`, `turn/completed` (`completed | interrupted | failed`), `item/started`, `item/completed` (`userMessage`, `agentMessage` com `phase: commentary|partial_answer|final_answer`, `plan`, `reasoning` com `summary` e `content`, `commandExecution`, `fileChange`, `mcpToolCall`, `dynamicToolCall`, `collabToolCall`, `webSearch`, `contextCompaction`).
  - **Deltas em tempo real:** `item/agentMessage/delta`, `item/plan/delta`, `item/reasoning/summaryTextDelta`, `item/reasoning/summaryPartAdded`, `item/reasoning/textDelta` (pensamento bruto), `item/commandExecution/outputDelta` (stdout/stderr do shell em streaming), `turn/diff/updated` (unified diff agregado do turno) e `turn/plan/updated`.
  - **Controle de volume:** `initialize.params.capabilities.optOutNotificationMethods` permite suprimir notificações específicas por conexão.
  - **Steering em andamento:** `turn/steer` injeta nova entrada do usuário no turno ativo usando `expectedTurnId`.

#### `agy`
- **Modo `agy -p --output-format json | stream-json`:**
  - `json`: imprime 1 envelope JSON contendo `conversation_id`, `status` (`SUCCESS | ERROR | CANCELED | INTERRUPTED | INVALID | WAITING | RUNNING`), `response`, `error`, `duration_seconds`, `num_turns`, `structured_output`, `json_schema` e `usage` ([Headless mode](https://antigravity.google/docs/cli/headless.md)).
  - `stream-json` (NDJSON): emite exatamente 3 tipos de evento (`event` como discriminador):
    1. `init`: `{ cwd, tools, permission_mode, model?, agent?, json_schema? }` (1 vez no início da sessão).
    2. `step_update`: `{ conversation_id, step_index, state: "ACTIVE"|"DONE", step_type: "user_input"|"agent_response"|"tool"|"checkpoint", text_delta?, tool_name?, tool_info?: { name, parameters, output, error? }, subagent_info?, duration_seconds?, usage? }`.
    3. `result`: mesmo envelope do modo `json`, emitido uma vez por turno.
  - **Limitações de `--input-format stream-json`:** aceita apenas `{"event":"user","message":{"content": ...}}` com blocos do tipo `text` (qualquer outro tipo de bloco encerra com `exit 1`). Mensagens `control_request` / `control_response` e slash commands locais (`/model`, `/usage`) encerram a sessão com erro e **`exit 2`**.
  - **Pensamento/reasoning em `stream-json`:** os tokens de raciocínio são contabilizados em `usage.thinking_tokens`, mas o esquema documentado de `step_update` não expõe um campo `thinking_delta` separado para streaming de texto de pensamento.
- **Modo `agy acp`:** fala ACP v1 sobre `stdio`, enviando notificações `session/update` com texto incremental, tool calls em andamento, diffs inline de edições de arquivo, pensamentos, títulos de conversa, imagens/recursos embutidos, formulários de pergunta (elicitation) e steering mid-turn ([Other editors (ACP)](https://antigravity.google/docs/ide/extensions/acp.md); [ACP spec](https://agentclientprotocol.com)).

---

### 3. Gerenciamento e Retomada de Sessão

#### `claude`
- **Persistência local:** transcripts JSONL em `~/.claude/projects/<project-slug>/<session-id>.jsonl` (retenção padrão de 30 dias via `cleanupPeriodDays`). Pode ser isolado por tenant/projeto via `CLAUDE_CONFIG_DIR` + `CLAUDE_CODE_PROJECT_DIR_NAME` (v2.1.234+) e limitado em tamanho com `CLAUDE_CODE_TRANSCRIPT_LOCAL_GC` ([Manage sessions](https://code.claude.com/docs/en/sessions.md)).
- **Retomada e controle:**
  - `--session-id <uuid>`: define o UUID da nova sessão antecipadamente.
  - `--resume <session-id|name|transcript-path>` (`-r`) e `--continue` (`-c`). Nota: o picker interativo e `claude --continue` **omitem** sessões criadas com `-p`/SDK, mas `claude -p --continue` e `claude --resume <id>` encontram-nas (inclusive cross-project quando o ID é único na máquina).
  - `--fork-session`: cria novo ID copiando o histórico até aquele ponto. **Risco crítico de concorrência:** retomar o mesmo `session-id` em dois processos simultâneos faz ambos gravarem no mesmo JSONL e causa perda de mensagens — concorrência exige `--fork-session`.
  - `--no-session-persistence`: desativa escrita em disco em `-p`.
- **Armadilha crítica no `--resume` em `-p`:** Claude Code **NÃO** restaura flags de configuração ao retomar via `claude -p --resume` (`--mcp-config`, `--add-dir`, `--settings`, `--tools`, `--allowedTools`, `--disallowedTools`, `--permission-mode`, `--fallback-model`, `--plugin-dir`). O daemon do Regents **deve reenviar todas essas flags em toda retomada**. Já o system prompt fica congelado em snapshot na primeira requisição (`--system-prompt-snapshot on` é o padrão; passe `off` se precisar iterar/mutar o system prompt entre turnos).

#### `codex`
- **Persistência local:** salva rollouts/histórico paginado em `$CODEX_HOME` (`~/.codex/`). Desativável com `--ephemeral` (tanto em `codex exec` quanto em `thread/start.params.ephemeral`).
- **Em `codex exec`:** `codex exec resume <SESSION_ID> [PROMPT]` ou `codex exec resume --last [PROMPT]`, além de `codex exec fork`. Diferente do Claude Code, `codex exec resume` **reaproveita** o `cwd`, workspace roots e sandbox salvos (sobrescrevíveis passando `-C`/`--sandbox`/`--add-dir` antes de `resume`). Subcomandos auxiliares incluem `codex queue --thread <id> --message <txt>`, `codex archive` e `codex delete`.
- **Em `codex app-server`:** controle completo via RPC:
  - `thread/start`, `thread/resume` (por `threadId`, `path` ou `history` em memória — recomendado passar `excludeTurns: true` e paginar sob demanda com `thread/turns/list` e `thread/items/list`), `thread/fork`, `thread/list`, `thread/loaded/list`, `thread/read`, `thread/compact/start`, `thread/revert` (desfaz turnos no histórico sem alterar arquivos), `thread/inject_items`, `thread/archive`, `thread/unarchive` e `thread/delete`.
  - `thread.sessionId` aponta para a raiz da árvore (forks herdam o `sessionId` da raiz). Trocar o `modelProvider` ao retomar falha com erro `-32600` (`modelProviderMismatch`).

#### `agy`
- **Persistência local:** bancos SQLite sob `<app_data_dir>` (`~/.gemini/antigravity-cli`, com logs em `<app_data_dir>/brain/<conversationId>/.system_generated/logs/transcript.jsonl`), com escopo por diretório de trabalho ([Managing conversations](https://antigravity.google/docs/cli/conversations.md)).
- **Retomada:** `agy -p "..." --conversation <id>` (aliases `-r`, `--resume`) ou `--continue` (`-c`). Em `--input-format stream-json`, todos os turnos no mesmo processo compartilham automaticamente um único `conversation_id`.
- **Manutenção offline:** `agy conversations list [--sort size|age] [--limit N]`, `agy conversations clean [--older-than 30d] [--keep-recent N] [--min-size 100MB] [--dry-run] [--yes]` e `agy conversations compact` (com proteção contra sessões ativas e backup reversível).
- **Em `agy acp`:** suporta `load`, `resume` (reabre sem reenviar replay do histórico), `list` e `close` conforme ACP.
- **Lacuna:** não existe flag `--ephemeral` / `--no-session-persistence` nem `--fork-session` via CLI em `agy` (`/fork` existe apenas como slash command na TUI).

---

### 4. Injeção e Configuração de Servidores MCP por Execução/Projeto

#### `claude`
- **Injeção per-run (melhor ergonomia):** `--mcp-config <file-or-json...>` aceita caminhos de arquivo JSON ou strings JSON inline, repetível/separado por espaço. Combinado com **`--strict-mcp-config`**, ignora completamente `.mcp.json`, `~/.claude.json` e servidores de plugins, carregando **estritamente** os MCPs fornecidos pelo Regents naquela execução ([CLI reference](https://code.claude.com/docs/en/cli-reference.md)).
- **Transportes e gestão:** `stdio`, `sse`, `http` (Streamable HTTP) e `ws` (via `claude mcp add` / `claude mcp add-json` com escopos `local`, `user`, `project`).
- **Comportamento de inicialização em `-p`:** aguarda servidores pendentes até `MCP_TIMEOUT` (30s padrão) antes do primeiro turno; servidores inválidos são pulados silenciosamente sem falhar o processo, mas aparecem em `system/init.mcp_server_errors` — **o adapter deve inspecionar esse array para fail-fast**.
- **Risco de segurança:** sem `--strict-mcp-config` nem `--bare`, `claude -p` conecta automaticamente o `.mcp.json` do repositório clonado **sem prompt de trust**.

#### `codex`
- **Injeção per-run:** embora não exista uma flag `--mcp-config` dedicada, o Codex permite sobrescrever qualquer tabela TOML `[mcp_servers.<name>]` via `-c, --config <key=value>` na linha de comando (ex.: `-c mcp_servers.regents.command="node"` `-c 'mcp_servers.regents.args=["server.js"]'`) e isolar a configuração global via **`--ignore-user-config`** (mantendo apenas `auth.json` em `CODEX_HOME`). Em `codex app-server`, `thread/start` e `thread/resume` também aceitam `params.config` como mapa JSON de overrides por thread ([Model Context Protocol](https://learn.chatgpt.com/docs/extend/mcp.md); `ThreadStartParams` schema).
- **Escopo de projeto e segurança:** `.codex/config.toml` no repositório **só é carregado em projetos confiáveis** (ou quando `--trust` é passado explicitamente), mitigando execução acidental de MCPs maliciosos em repos não confiáveis.
- **Recursos úteis para automação:** suporta `stdio` e Streamable HTTP (`url`, `bearer_token_env_var`, `http_headers`, `env_http_headers`, `http_headers_helper`, OAuth CIMD/DCR), `required = true` (falha startup se o servidor não conectar), `startup_timeout_sec` (10s), `tool_timeout_sec` (60s), `enabled_tools` / `disabled_tools` e `default_tools_approval_mode` (`auto | prompt | writes | approve`).

#### `agy`
- **Escopos em arquivo:** `~/.gemini/config/mcp_config.json` (global), `<workspace>/.agents/mcp_config.json` (projeto) e plugins (`<plugin-root>/mcp_config.json`), gerenciáveis via `agy mcp add|remove|list|enable|disable`. Suporta `stdio` (`command`, `args`, `env`, `cwd`) e Streamable HTTP (`serverUrl`/`url`, `headers`, `oauth`, `authProviderType: "google_credentials"`). **Legado HTTP+SSE não é suportado.** Suporta `enabledTools`/`disabledTools`, lazy vs eager loading e `timeoutSeconds` (padrão 180s/chamada, 300s/conexão) ([MCP docs](https://antigravity.google/docs/mcp.md)).
- **Lacuna crítica em `agy -p`:** **não existe `--mcp-config` nem `--strict-mcp-config`** em `agy`! A flag `--settings` aceita apenas chaves de `settings.json` (não `mcpServers`). Em modo `-p`, injetar MCP por execução exigiria escrever `.agents/mcp_config.json` no workspace (sujando o repo) ou isolar `HOME`/config dir.
- **Solução nativa via `agy acp`:** o protocolo ACP permite enviar `mcpServers` diretamente nos parâmetros de `session/new` por sessão. **Requisito obrigatório documentado:** para servidores **HTTP MCP** configurados pelo cliente ACP, o servidor precisa ser iniciado com **`agy acp --process-per-session`** ([Other editors (ACP) — Flags](https://antigravity.google/docs/ide/extensions/acp.md)).

---

### 5. Controle de Permissões, Hooks e Interceptação para HITL Remoto

#### `claude` — Três mecanismos complementares (incluindo HITL assíncrono offline)
A ordem oficial de avaliação é: **Hooks (`PreToolUse`) → Deny rules → Ask rules → Permission mode → Allow rules → `canUseTool` / `--permission-prompt-tool`** ([SDK Permissions](https://code.claude.com/docs/en/agent-sdk/permissions.md)).

1. **HITL bidirecional em tempo real (`canUseTool` / `control_request` / `--permission-prompt-tool`):**
   - No protocolo `stream-json` bidirecional (ou Agent SDK), quando uma ferramenta requer aprovação (ou Claude chama `AskUserQuestion` / `ExitPlanMode`), o CLI emite um `control_request` e **pausa indefinidamente** até receber `control_response` (`allow` com `updatedInput` e `updatedPermissions` opcionais, ou `deny` com `message`).
   - Alternativamente, `--permission-prompt-tool mcp__<server>__<tool>` delega prompts de permissão em `-p` a uma ferramenta MCP externa (respeitando `MCP_TIMEOUT` no startup).
2. **HITL assíncrono sem processo residente (`PreToolUse` → `permissionDecision: "defer"`):**
   - Exclusivo do modo `-p`: um hook `PreToolUse` retorna `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"defer"}}`. Claude Code **não executa a ferramenta**, encerra o turno com `stop_reason: "tool_deferred"` e entrega `deferred_tool_use: { id, name, input }` no `result`, preservando o estado no transcript em disco (sem timeout, sujeito apenas à retenção de 30 dias) ([Hooks — Defer a tool call](https://code.claude.com/docs/en/hooks.md)).
   - Quando o humano aprova no Regents, o Device relança `claude -p --resume <session-id>` (sem prompt); `PreToolUse` dispara de novo para a mesma chamada e retorna `allow` (com `updatedInput` se necessário) ou `deny`.
   - **Limitação crítica documentada:** `"defer"` só é honrado quando Claude faz **uma única tool call no turno**; se o modelo emitir múltiplas tool calls paralelas, `"defer"` é ignorado com warning e cai no fluxo normal de permissão!
3. **Hooks `PreToolUse` e `PermissionRequest` (`command`, `http`, `mcp_tool`):**
   - Suportam **HTTP hooks nativos (`type: "http"`)**, que enviam JSON por HTTP POST diretamente para um endpoint e aguardam a decisão no response body — com **timeout padrão de 600 segundos (10 min)** ([Hooks reference](https://code.claude.com/docs/en/hooks.md)).
   - `PermissionRequest` dispara apenas quando uma chamada precisaria de aprovação (ou seria auto-negada em `-p`) e permite `allow` (com `updatedInput`/`updatedPermissions`) ou `deny` (com `interrupt: true` opcional).
   - **Atenção:** `--bare` desabilita todos os hooks de usuário/projeto/SDK; `--permission-mode bypassPermissions` / `--dangerously-skip-permissions` recusa rodar como `root`/`sudo` fora de sandbox reconhecida e ainda exige callback em certos casos (`ask` rules, remoções de critical paths, ferramentas marcadas `requiresUserInteraction`). Sem host nem hook, `-p` (modo `manual`/`default` desde v2.1.302) nega automaticamente qualquer prompt (`--permission-prompts none` explicita esse comportamento e remove `AskUserQuestion`).

#### `codex` — Separação nítida entre `exec` (política estática/hooks) e `app-server` (HITL nativo)
- **Em `codex exec`:** **não há canal interativo de aprovação no stream JSONL.** Depende de `--sandbox read-only|workspace-write|danger-full-access`, `--approve-for-me` (revisor automático em `workspace-write`), `--dangerously-bypass-approvals-and-sandbox` ou hooks locais em `hooks.json` (`--dangerously-bypass-hook-trust` se hooks do repo não estiverem pré-confiados).
  - Os hooks `PreToolUse` e `PermissionRequest` do Codex suportam handlers `command` e `mcp_tool`, mas **não** suportam `ask`, `defer` nem `interrupt` (`PreToolUse` suporta `allow` + `updatedInput` ou `deny`; `PermissionRequest` suporta apenas `allow` ou `deny`) ([Codex Hooks](https://learn.chatgpt.com/docs/hooks.md)).
- **Em `codex app-server`:** **HITL bidirecional completo** quando `approvalPolicy: "on-request"` (ou políticas granulares):
  - `item/commandExecution/requestApproval` → cliente responde `accept`, `acceptForSession`, `decline`, `cancel` ou `acceptWithExecpolicyAmendment` (também cobre aprovações de acesso de rede gerenciado via `networkApprovalContext`).
  - `item/fileChange/requestApproval` → cliente responde `accept`, `acceptForSession`, `decline`, `cancel`.
  - `item/permissions/requestApproval` → escopo `turn` ou `session` com subconjunto concedido.
  - `item/tool/requestUserInput` → perguntas estruturadas ao usuário (com `autoResolutionMs` opcional).
  - `mcpServer/elicitation/request` → formulários/URLs solicitados por servidores MCP.
  - Todas as resoluções (ou cancelamentos) emitem `serverRequest/resolved` ([Codex App Server — Approvals](https://learn.chatgpt.com/docs/app-server.md)).
  - **Restrição:** não há `defer` com encerramento do processo; o `app-server` (ou seu daemon) precisa permanecer ativo aguardando a resposta RPC.

#### `agy` — `agy -p` não suporta HITL; `agy acp` é obrigatório para aprovações remotas
- **Motor de permissões:** regras `action(target)` (`read_file`, `write_file`, `read_url`, `execute_url`, `download_url`, `command`, `mcp`) com precedência estrita **`Deny > Ask > Allow`**, combinadas com modos `--mode accept-edits|auto|plan` e `--sandbox` (ou `--dangerously-skip-permissions`) ([Agent permissions](https://antigravity.google/docs/permissions.md)).
- **Em `agy -p` / `--input-format stream-json`:** **HITL bidirecional inexiste.** Qualquer ação que resolva para `Ask` sofre **soft-deny** automático (o agente recebe a recusa, o run continua e termina com `exit 0`, logando aviso em `stderr`). Enviar `control_request`/`control_response` no `stdin` aborta a sessão com `exit 2`.
  - Os hooks `PreToolUse` (`.agents/hooks.json` ou `~/.gemini/config/hooks.json`, apenas `type: "command"`, timeout padrão `30s`, configurável por handler) retornam `decision: "allow" | "auto_approve" | "deny" | "ask" | "force_ask" | "deny_unless_prior_grant"` e `overwrite` ([Hooks](https://antigravity.google/docs/hooks.md)). Embora um script de hook possa tecnicamente bloquear aguardando resposta HTTP remota antes de retornar `auto_approve`/`deny`, isso exige timeout alto e acoplamento frágil via filesystem.
- **Em `agy acp`:** **HITL bidirecional nativo** via `session/request_permission` (pausa o turno até o cliente responder Allow/Deny; respeita regras `allow`/`deny` prévias) e suporte a perguntas via ACP elicitation forms ([Other editors (ACP)](https://antigravity.google/docs/ide/extensions/acp.md)).

---

### 6. Relato de Uso de Tokens, Custo Estimado e Assinatura vs Uso Medido

| Capacidade | `claude` | `codex` | `agy` |
| --- | --- | --- | --- |
| **Tokens de entrada/saída/cache** | Sim (`input_tokens`, `output_tokens`, `cache_read_input_tokens`, `cache_creation_input_tokens`) | Sim (`inputTokens`, `cachedInputTokens`, `cacheWriteInputTokens`, `outputTokens`, `reasoningOutputTokens`, `totalTokens`, `modelContextWindow`) | Sim (`input_tokens`, `output_tokens`, `thinking_tokens`, `cache_read_tokens`, `total_tokens`) |
| **Tokens de subagentes incluídos?** | Apenas em `modelUsage` e `total_cost_usd`; **`result.usage` EXCLUI subagentes** | Reportados por thread/item no `app-server` | Reportados por `step_update` e acumulados no `result` |
| **Custo estimado em USD no stream** | **Sim** (`total_cost_usd` + `modelUsage[m].costUSD` + `costBasis`: `list\|managed\|unknown`) — estimativa client-side | **Não** (somente tokens) | **Não** (somente tokens) |
| **Hard cap de budget por execução** | **Sim:** `--max-budget-usd <amount>` (em `-p`; inclui subagentes; não inclui gasto prévio restaurado de `--resume`) | **Não** | **Não** (apenas `--print-timeout` de tempo de parede) |
| **Comportamento em assinatura vs API** | Em Pro/Max/Ultra/Team/Enterprise, emite `total_cost_usd` em preço de lista, mas a doc alerta que uso na cota (5h/semanal) não é cobrado em USD; só usage credits excedentes geram cobrança. Suporta OpenTelemetry | Em assinatura ChatGPT, `app-server` expõe `account/rateLimits/read` (`usedPercent`, `windowDurationMins`, `resetsAt`, `credits`, `planType`) + `account/rateLimits/updated` e `account/usage/read`; **esses RPCs falham em API-key-only / Bedrock** | Em Google AI Pro/Ultra, consumo é em cotas 5h/semanal + AI Credits opcionais (`useG1Credits: true`). Sem BYOK sobre assinatura; API/Enterprise usa `GEMINI_API_KEY` ou Vertex AI (`agent-platform`). `/usage` é TUI-only (erro exit 2 em `stream-json`) |

**Pegadinhas críticas de contabilidade (obrigatório tratar no Regents):**
1. **Claude Code — double-counting em `--resume` e `stream-json`:** desde v2.1.277, `result.total_cost_usd` e `modelUsage` carregam o **total acumulado da sessão inteira** (incluindo execuções anteriores retomadas via `--resume`). Somar `total_cost_usd` entre turnos/chamadas da mesma sessão **duplica o custo**! Além disso, `output_tokens` em mensagens `assistant` intermediárias é placeholder de `message_start`, e chamadas de ferramentas paralelas compartilham o mesmo `message.id` (deduplicar por `message.id`) ([Cost tracking](https://code.claude.com/docs/en/agent-sdk/cost-tracking.md)).
2. **Claude Code — erro em crash vs budget:** em `error_max_budget_usd`, `usage` omite a resposta que estourou o teto, enquanto `total_cost_usd` e `modelUsage` a incluem; em crash (`error_during_execution`), todos os campos podem vir zerados, exigindo usar o penúltimo `result`.
3. **Antigravity (`agy`) — escopo cumulativo no `stream-json`:** em `--input-format stream-json`, `result.response` é do turno atual, mas `result.usage`, `result.num_turns` e `result.duration_seconds` são **cumulativos da sessão**; para calcular o delta de um turno, subtrair o `result.usage` anterior ([Headless mode](https://antigravity.google/docs/cli/headless.md)).
4. **Codex e Antigravity — ausência de USD e cap nativo:** como nem `codex` nem `agy` emitem `cost_usd` nem aceitam `--max-budget-usd`, **o Regents precisa manter sua própria tabela de preços por modelo/provider** (com flag indicando se a credencial do Device é `subscription` ou `metered_api`) e implementar **circuit breaker de budget no lado do daemon** monitorando os eventos de token em tempo real e disparando cancelamento (`turn/interrupt` / `session/cancel`) ao atingir o teto.

---

### 7. Cancelamento / Interrupção Limpa de uma Execução em Andamento

#### `claude`
- **Bidirecional (preferencial):** `interrupt()` via protocolo `control_request` (capacidades `interrupt_receipt_v1` e `interrupt_cancel_queued_v1` anunciadas em `system/init`) interrompe o turno mantendo o processo/sessão aberto e emite `result` com `subtype: "error_during_execution"` ([Streaming input — Interrupt](https://code.claude.com/docs/en/agent-sdk/streaming-vs-single-mode.md)).
- **Sinais OS em `claude -p`:**
  - `SIGINT`: encerra o turno atual de forma limpa antes de finalizar.
  - `SIGTERM`: mata a árvore de processos de comandos Bash ativos, registra o comando como killed no transcript, roda hooks `SessionEnd` (sem iniciar novas tools/requests) e sai com **exit code `143`** sem emitir `result`. Se estava aguardando aprovação, fechar `stdin` cancela o prompt imediatamente ([Headless — Stop a run with SIGTERM](https://code.claude.com/docs/en/headless.md)).
  - Na retomada (`--resume`), o turno interrompido permanece como está (defina `CLAUDE_CODE_RESUME_INTERRUPTED_TURN=1` para retomar automaticamente).
- **Sessões background (`--bg`):** `claude stop <id>` / `claude kill <id>` para o worker preservando o transcript para `--resume`.

#### `codex`
- **Via `codex app-server` (preferencial):** requisição JSON-RPC **`turn/interrupt`** `{ "threadId": "...", "turnId": "..." }`. Limpa aprovações/perguntas pendentes (emitindo `serverRequest/resolved`), finaliza o turno com `turn/completed` (`status: "interrupted"`) e mantém a thread intacta para novos turnos. Para processos de fundo órfãos na thread, o servidor também expõe limpeza de background terminals (`thread/cleanBackgroundTerminals`) ([Codex App Server — Interrupt a turn](https://learn.chatgpt.com/docs/app-server.md)).
- **Via `codex exec`:** não há comando de interrupção no stream; cancela-se via `SIGINT`/`SIGTERM` no processo filho (disparando o hook `Interrupt` se configurado).

#### `agy`
- **Via `agy acp` (preferencial):** `session/cancel` encerra o turno em curso, termina tool calls abertas, abandona `session/request_permission` pendentes e mantém a sessão ACP utilizável ([Other editors (ACP)](https://antigravity.google/docs/ide/extensions/acp.md); [ACP spec](https://agentclientprotocol.com)).
- **Via `agy -p` / `stream-json`:**
  - `SIGINT`: interrompe o turno em andamento, refletido como `status: "INTERRUPTED"` (ou `"CANCELED"`) e `terminationReason: "USER_CANCELED"` no hook `Stop`.
  - Fechar `stdin` em `--input-format stream-json`: **não cancela** o turno atual — apenas drena o turno em andamento e sai limpo com `0` ao final.
  - Limite rígido de tempo: `--print-timeout <duration>` (padrão `0s` = sem limite).

---

## Lacunas, Riscos Críticos e Restrições Arquiteturais

1. **Incompatibilidade de `agy -p` e `codex exec` com HITL remoto:**
   - Usar apenas `agy -p` ou `codex exec` impossibilita pausar para aprovação humana remota (soft-deny em `agy`, sem canal bidirecional em `codex exec`).
   - **Mitigação:** adotar **`codex app-server`** (para Codex) e **`agy acp --process-per-session`** (para Antigravity) como transportes primários no daemon do Device, além do protocolo bidirecional **`stream-json` / Agent SDK** para Claude Code.
2. **Assimetria de HITL de longa duração (horas/dias):**
   - Apenas **`claude -p`** suporta `PreToolUse` com `decision: "defer"` (desalocar o processo do Device enquanto aguarda aprovação humana e retomar dias depois via `--resume`), e ainda assim apenas para turnos com **1 tool call**.
   - `codex app-server` e `agy acp` exigem manter o processo/daemon vivo enquanto uma aprovação pende (se o Device reiniciar ou o processo cair, o turno é interrompido/perdido e precisa ser retomado com um novo prompt de recuperação).
3. **Restrição de modelos 3P em `agy acp`:**
   - Conforme a doc oficial do Antigravity, `agy acp` só expõe modelos third-party a clientes específicos (JetBrains, Android Studio, Zed, Xcode). Um cliente ACP próprio do Regents terá acesso garantido apenas a modelos Gemini via `agy acp` (precisará testar empiricamente ou cair para `agy -p` sem HITL caso exija modelos 3P via `agy`).
4. **Injeção de MCP sem poluir o repositório:**
   - `claude` resolve limpo com `--strict-mcp-config --mcp-config <json>`.
   - `codex` resolve limpo com `--ignore-user-config` + `-c mcp_servers.<name>...` (ou `params.config` no `app-server`).
   - `agy` **só** resolve limpo por sessão via `agy acp --process-per-session` (`session/new.mcpServers`); em `agy -p`, não há flag per-run.
5. **Segurança ao executar em repositórios não confiáveis:**
   - `claude -p` (sem `--bare`/`--strict-mcp-config`) carrega automaticamente `.mcp.json` e `.claude/settings.json` (incluindo hooks) do diretório de trabalho **sem prompt de trust**. O daemon do Regents deve passar `--strict-mcp-config` e controlar `--setting-sources` (ex.: não carregar `project` se o repo não for confiável).
   - `codex exec` protege por padrão (só carrega `.codex/config.toml` e MCPs de projeto se `--trust` ou projeto já confiável).
6. **Contabilidade de custo e budget enforcement heterogêneos:**
   - Apenas `claude` fornece `total_cost_usd` e `--max-budget-usd`. Em assinaturas (Claude Pro/Max, ChatGPT Plus/Pro, Google AI Pro/Ultra), valores em USD são inexistentes ou meramente indicativos (cota é por janela de 5h/semanal + créditos).
   - O Regents deve normalizar telemetria de uso em **tokens granulares** (`input`, `output`, `reasoning`, `cache_read`, `cache_write`), distinguir `billing_mode: subscription | api`, ler rate limits de assinatura onde disponíveis (`codex app-server` `account/rateLimits/read`), e aplicar **budget cap no próprio daemon** via cancelamento ativo quando em modo API.
7. **Estabilidade de contratos e descoberta de binários:**
   - `agy` está em `~/.local/bin/agy`, `claude` em `~/.local/bin/claude` e `codex` em `/opt/homebrew/bin/codex`. O Device daemon não pode assumir `/opt/homebrew/bin` fixo — deve resolver via `PATH` configurável + healthcheck (`--version`, `auth status`, `models`).
   - `codex app-server` ainda é rotulado `[experimental]` no CLI; o Regents deve fixar/validar compatibilidade usando o schema versionado (`codex app-server generate-json-schema`) e `claude`'s `system/init.capabilities` para feature detection.
   - Concorrência na mesma sessão corrompe histórico em `claude --resume` — o Regents deve impor **lock exclusivo por `session_id`/`thread_id`** no Device (ou exigir `fork` explícito).

---

## Recomendações para os Próximos Tickets do Regents

1. **Definir o contrato de `AgentAdapter` no Device com base em protocolos bidirecionais sobre `stdio`:**
   - **Claude Code:** `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --strict-mcp-config` (ou Agent SDK wrapper), reenviando sempre flags de configuração em `--resume` e usando `control_request` para HITL + `interrupt`. Avaliar `PreToolUse: defer` como otimização opcional para aprovações de longa duração.
   - **Codex CLI:** `codex app-server --listen stdio://` (ou `unix://` daemon local no Device), usando `thread/start|resume`, `turn/start|steer|interrupt`, `item/*/requestApproval` e `thread/tokenUsage/updated` + `account/rateLimits/read`.
   - **Antigravity CLI:** `agy acp --process-per-session` sobre `stdio`, usando `session/new` (com `cwd` e `mcpServers`), `session/prompt`, `session/cancel` e `session/request_permission`.
2. **Normalizar o modelo de eventos do Regents (`SessionEvent`)** cobrindo o mínimo denominador rico: `session_started`, `text_delta`, `reasoning_delta` *(opcional — nem sempre emitido em `agy -p`)*, `tool_started`, `tool_output_delta`, `tool_completed`, `diff_updated`, `approval_requested`, `approval_resolved`, `user_input_requested`, `usage_updated`, `turn_completed`, `error`.
3. **Implementar budget & quota tracking no Control Plane/Daemon:** armazenar sempre tokens brutos + `billing_mode` (`subscription` vs `metered_api`), aplicar deduplicação por `message.id` e cálculo de delta de sessão (evitando double-counting em Claude `--resume` e `agy stream-json`), e impor teto de gasto por turno/sessão no daemon para compensar a falta de `--max-budget-usd` em `codex` e `agy`.

---

## Referências (Fontes Primárias)

### Claude Code (Anthropic)
- Saída local auditada: `/Users/rafaeloliveira/.local/bin/claude --version` (`2.1.334`), `--help`, `mcp --help`, `agents --help`, `stop --help`, `auth --help`.
- Run Claude Code programmatically (Headless): <https://code.claude.com/docs/en/headless.md>
- CLI Reference: <https://code.claude.com/docs/en/cli-reference.md>
- Manage Sessions: <https://code.claude.com/docs/en/sessions.md>
- Hooks Reference (`PreToolUse`, `defer`, `PermissionRequest`, HTTP hooks): <https://code.claude.com/docs/en/hooks.md>
- Agent SDK — Permissions: <https://code.claude.com/docs/en/agent-sdk/permissions.md>
- Agent SDK — Handle Approvals & User Input (`canUseTool`): <https://code.claude.com/docs/en/agent-sdk/user-input.md>
- Agent SDK — Streaming Input & Interrupt: <https://code.claude.com/docs/en/agent-sdk/streaming-vs-single-mode.md>
- Agent SDK — Cost Tracking: <https://code.claude.com/docs/en/agent-sdk/cost-tracking.md>
- Manage Costs Effectively (Subscription vs API): <https://code.claude.com/docs/en/costs.md>

### OpenAI Codex CLI
- Saída local auditada: `/opt/homebrew/bin/codex --version` (`0.172.0`), `--help`, `exec --help`, `exec resume --help`, `app-server --help`, `app-server daemon --help`, `mcp --help`, `features list`, e JSON Schema v2 gerado via `codex app-server generate-json-schema`.
- Non-interactive Mode (`codex exec`): <https://learn.chatgpt.com/docs/non-interactive-mode.md>
- Codex App Server (JSON-RPC 2.0 protocol): <https://learn.chatgpt.com/docs/app-server.md>
- Codex SDK: <https://learn.chatgpt.com/docs/codex-sdk.md>
- Model Context Protocol (MCP): <https://learn.chatgpt.com/docs/extend/mcp.md>
- Hooks (`PreToolUse`, `PermissionRequest`, `Interrupt`): <https://learn.chatgpt.com/docs/hooks.md>
- Pricing & Usage (Subscription vs API): <https://learn.chatgpt.com/docs/pricing.md>

### Google Antigravity CLI (`agy`) & ACP
- Saída local auditada: `/Users/rafaeloliveira/.local/bin/agy --version` (`1.5.19`), `--help`, `acp --help`, `mcp --help`, `conversations --help`, `remote-control --help`.
- Antigravity CLI Headless Mode: <https://antigravity.google/docs/cli/headless.md>
- Antigravity CLI Reference: <https://antigravity.google/docs/cli/reference.md>
- Antigravity CLI — Agent Client Protocol (ACP): <https://antigravity.google/docs/cli/acp.md> e <https://antigravity.google/docs/ide/extensions/acp.md>
- Managing Conversations: <https://antigravity.google/docs/cli/conversations.md>
- Model Context Protocol (MCP): <https://antigravity.google/docs/mcp.md>
- Agent Permissions: <https://antigravity.google/docs/permissions.md>
- Hooks: <https://antigravity.google/docs/hooks.md>
- Plans, Quotas & AI Credits: <https://antigravity.google/docs/plans.md>, <https://antigravity.google/docs/cli/credits.md>, <https://antigravity.google/docs/cli/commands/usage.md>
- Agent Client Protocol (ACP) Specification: <https://agentclientprotocol.com>
