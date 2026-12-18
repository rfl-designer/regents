# Ticket 05: Retomar uma Task que esperava a nuvem não inicia outra sessão

Spec: `docs/specs/0001-cloudsession-por-webhook.md`. Plano: `00-plano.md` (decisões de design do plano valem para este ticket).

**Objetivo observável:** quando uma pessoa retoma uma **Task** que estava esperando a nuvem na hora da pausa, a pausa sai e nenhuma **Run** entra na fila.

**Bloqueado por:** Ticket 03 e Ticket 04

**Ponteiros de Contexto:**
- Criar `database/migrations/2026_12_31_000004_add_cloud_paused_while_waiting_to_tasks.rs`: `tasks.cloud_paused_while_waiting`, `boolean`, padrão falso. Modificar `src/models/board.rs` (`Task`).
- Modificar `src/actions/tasks.rs`, função `pause` extraída no ticket 04: se `cloud_waiting_since` está preenchido na hora da pausa (de pessoa ou do prazo), grava `cloud_paused_while_waiting` verdadeiro antes de limpar o relógio.
- Modificar `src/actions/tasks.rs`, função `resume_task`: se `cloud_paused_while_waiting` é verdadeiro, tira a pausa, zera `handoffs`, limpa o campo, grava `Notice::TaskResumed` em nome do `Member` e retorna `Ok(Ok(None))` sem chamar `start`; `act` ainda publica o **Board**. Qualquer outra retomada fica como hoje.
- Modificar `src/actions/tasks.rs`, função `enter`: limpar também `cloud_paused_while_waiting`, junto dos dois campos do ticket 03.

**Critério de Aceite em teste:**
- `tests/app/cloud_session_deadline.rs`, na Costura: pausar pelo prazo e retomar não cria **Run** e deixa o relógio limpo; pausar à mão uma **Task** esperando a nuvem e retomar também não cria **Run**; pausar e retomar uma **Task** que não esperava continua criando a **Run** do Agent; um push aceito depois da retomada recomeça o relógio; mover a **Task** de Column limpa o campo.
- `tests/app/boards.rs`: o teste atual de retomada de uma **Task** comum continua verde.
