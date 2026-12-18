# Plano: CloudSession por webhook (Spec 0001)

Ordem das Fatias: 01 → 02 → 03 e 04 (em paralelo) → 05. Tickets: `01-repositorio-do-channel.md`, `02-webhook-registra-push.md`, `03-linha-de-etapa-move-a-task.md`, `04-prazo-da-nuvem.md`, `05-retomar-sem-nova-sessao.md`.

Spec aprovada: `docs/specs/0001-cloudsession-por-webhook.md`. Termos: `GLOSSARY.md`. Decisões: `docs/adr/0024-cloud-sessions-are-started-by-an-agent-and-followed-by-signed-github-events.md`.

## Throughput Checkpoint

1. **Fundação bloqueante:** só o ticket 01 (campo do repositório no Channel). O webhook compara o repositório do evento com esse campo, então o ticket 02 só existe com ele.
2. **Frentes paralelizáveis:** depois do 02, os tickets 03 (mover pela linha de etapa) e 04 (relógio e prazo) não disputam funções. O 05 depende do 03 (a limpeza em `enter`) e do 04 (a função `pause`).
3. **Estado mutável compartilhado:**
   - `src/models/notice.rs`: os tickets 02, 03 e 04 acrescentam variantes de `Notice`. Cada ticket muda só as suas variantes; quem fecha por último resolve o conflito de merge nos `match`.
   - `src/actions/tasks.rs`: o 02 acrescenta `act_for_event` e `post_event_notice`, o 03 acrescenta `move_by_event` e muda `enter`, o 04 muda `finish` e extrai o corpo de `pause_task`, o 05 muda `pause_task`, `resume_task` e `enter`. Serialize 03, 04 e 05 no merge.
   - `src/actions/cloud_sessions.rs` (novo): criado no 02, ampliado no 03 e no 04.
   - `src/testing.rs`, `tests/app/main.rs`, `src/routes/web.rs`, `src/app.rs`: cada ticket acrescenta linhas próprias. `database/migrations/`: um arquivo por ticket, com carimbo crescente.
4. **Menor decomposição segura:** 5 tickets. Ordem de execução: 01, 02, 03, 04, 05. Os tickets 03 e 04 podem andar em paralelo. Os tickets 04 e 05 saem juntos: só com o 04, retomar uma **Task** pausada pelo prazo ainda cria **Run**, e a Spec só fica inteira depois do 05.

## Teste do `claude --cloud` sem terminal (18/12/2026)

Rafael rodou, na VPS, `env -i HOME=... PATH=... bash -c 'claude --cloud "<prompt>" < /dev/null'`. O comando criou a sessão, imprimiu `Created cloud session: <título>`, `View: https://claude.ai/code/session_...` e `Resume with: claude --teleport session_...`, e saiu com código 0, sem perguntar nada. A decisão de que o Agent da Column dispara o comando pelo shell continua valendo. Falta confirmar que a sessão fez push com a linha `Regents-Etapa` no último commit.

## Decisões de design do plano

A Spec deixa estas decisões abertas. O plano as toma, e cada ticket as repete onde vale.

- **Colunas e tabelas novas:**
  - `channels.repository`: `string` anulável, até 200 caracteres. Guardado como digitado.
  - `tasks.cloud_waiting_since` e `tasks.cloud_last_event_at`: `timestamp` anulável.
  - `tasks.cloud_paused_while_waiting`: `boolean`, padrão falso. A Spec pede esse dado sem nomeá-lo: a retomada precisa saber que a **Task** esperava a nuvem quando foi pausada, e a pausa já limpou o relógio.
  - Tabela `webhook_deliveries`: `id`, `delivery_id` (`string` de 100, único), `created_at`.
- **Configuração:** seção `CloudSessions` em `src/config/services.rs`, com `webhook_secret` (`REGENTS_GITHUB_WEBHOOK_SECRET`, opcional, vazio conta como ausente) e `timeout_hours` (`REGENTS_CLOUD_SESSION_TIMEOUT_HOURS`, padrão 6; valor inválido ou menor que 1 usa 6).
- **Onde o repositório é lido:** do Channel raiz da Thread da **Task** (`Channel::root_id()`), nunca da Thread.
- **Column com Agent:** só `ColumnKind::Agent`. A InteractivePlan não conta, embora `runs_agent()` a inclua; os tickets testam `column.kind == ColumnKind::Agent` e não `runs_agent()`.
- **Quem assina as mensagens do Regents:** o Agent da Column atual da **Task** (`column_agent`, `Writer::Agent`), em Column `ColumnKind::Agent`. **Quando nenhum Agent pode assinar** (Column de outro tipo, última Column, Agent fora do Channel), o push é `Ignorada`, sem mensagem. Isto emendou a regra 5 da Spec (que mandava registrar) e tirou o caso da regra 6. O plano também tira da Spec a regra "Columns de mesmo nome normalizado escolhem a de menor posição" (seção 2) e o teste que a cita (seção 5): a comparação é sempre com a Column atual da **Task**, então a regra nunca age. As duas emendas foram aprovadas por Rafael Oliveira e já estão na Spec.
- **Entrega repetida:** dentro de `act_for_event`, depois de achar a **Task** e de passar as regras de `ref`, de branch e de repositório, `apply_push` insere o id da entrega com uma inserção que ignora conflito (sem erro de índice dentro da transação). Conflito significa entrega já vista: `Ignorada`, sem aviso. As entregas ignoradas antes disso (tag, branch fora do padrão, **Task** inexistente, repositório diferente) não gravam nada: o reenvio delas é inofensivo.
- **Tentativas do job:** 3, com recuo. `Err` repete o job; `Ok(_)`, inclusive `Ignorada`, o conclui. A transação desfeita não deixa o id gravado, então o reenvio do GitHub funciona.
- **Texto que vem de fora:** o autor do commit entra nas mensagens sem `@`, sem crases, sem quebras de linha e com no máximo 60 caracteres; o commit entra com 7 caracteres hexadecimais; o branch só entra depois de casar com `regents/task-<número>`. O nome da Column que a linha de etapa cita (`named`) e o da Column atual (`current`) passam pelo mesmo tratamento do autor. A rota corta a mensagem do commit para os últimos 1000 caracteres antes de enfileirar, porque a linha de etapa é a última.
- **Cabeçalhos e corpo:** `push` sem `X-GitHub-Delivery` responde `400`; assinatura sem o prefixo `sha256=` ou não hexadecimal responde `401`; o corpo é lido como JSON seja qual for o `Content-Type`, e um corpo que não é JSON (inclusive form-encoded) responde `400`.
- **Precedência dos avisos do ticket 03:** **Task** pausada (`Paused`), depois nome diferente (`OtherColumn`), depois Column sem destino (`NoDestination`). Todo aviso vem depois da mensagem de push e do relógio da regra 7.
- **AuditEvent do Channel e Channel privado:** o evento grava `channel_id` nos valores, como o de `ChannelRoot`, e `src/actions/audit_trail.rs` esconde o `subject_name` (`HIDDEN`) e os valores de quem não lê o Channel, no mesmo ramo que já trata `ChannelRoot`.
- **O movimento por evento:** não conta como **Handoff**; `moved_by_member_id` vira `None` (as mensagens de falha de **Run** que leem o campo, em `src/actions/run_origin.rs` e `src/actions/run_alerts.rs`, deixam de ter destinatário nesse caso; é o que a Spec pede); `entry` cresce como em qualquer entrada.
- **O relógio da nuvem:** começa só no fim de uma **Run** `Completed` sem sinal, no ramo `Held::NoSignal` de `finish`, e só quando `cloud_waiting_since` está vazio. **Run**s `Failed`, `Interrupted` e `Stopped`, e as `Held::Paused` e `Held::Superseded`, não o iniciam. Toda entrada em Column (`enter`) o limpa.
- **Limite de corpo:** `LimitBody` do framework (`laravel::http::middleware`), com 25 MB, na rota do webhook; `LimitUploads` só vale para multipart e não serve.
- **Rota e CSRF:** `POST /webhooks/github` em `src/routes/web.rs`, na parte pública do topo, com `.without_middleware::<PreventRequestForgery>()` (tipo de `laravel::http::middleware`). Com a funcionalidade `workspace` desligada, `src/app.rs` registra outras rotas web e o webhook não existe; isso é aceito, porque sem `workspace` não há **Board**.
- **Agendamento:** `ticks.every(10.minutes(), ...)` em `src/app.rs`, com `.when(|host| host.is_server())`, como `approval_expiry` e `fire_due`. Não há comando de console novo.
- **Instrução da Column (Spec 3.3):** é configuração do **Board** que quem administra o **Board** escreve; não tem ticket.
- **Emenda de documentos:** o ticket 02 acrescenta "Amended by ADR 0024." ao fim do ADR 0022 e ajusta a definição de **PublicAccess** no `GLOSSARY.md`, que hoje diz que o **User** entra só com senha e código e que nenhum outro acesso existe; a definição passa a citar a rota do webhook, autenticada só pela assinatura.
