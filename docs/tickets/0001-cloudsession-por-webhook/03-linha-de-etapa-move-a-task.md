# Ticket 03: A linha de etapa move a Task para a Column seguinte

Spec: `docs/specs/0001-cloudsession-por-webhook.md`. Plano: `00-plano.md` (decisões de design do plano valem para este ticket).

**Objetivo observável:** um push com `Regents-Etapa: <Column atual>` move a **Task** para o destino da Column, e a Thread mostra a mudança.

**Bloqueado por:** Ticket 02

**Ponteiros de Contexto:**
- Modificar `src/actions/cloud_sessions.rs`: função pura `step_of(message: &str) -> Option<String>` (última linha não vazia; `Regents-Etapa` sem diferença de maiúsculas; espaços nas pontas e `\r\n` ignorados) e `same_step(name: &str, column: &str) -> bool` (NFD sem marcas combinantes com `unicode-normalization`, como `src/models/channel.rs` já faz; minúsculas; espaços repetidos reduzidos a um). A comparação é sempre com a Column atual da **Task**.
- Modificar `src/actions/cloud_sessions.rs`, regra 8 da Spec, nesta precedência: **Task** pausada `Warned` (`Paused`); nome diferente da Column atual `Warned` (`OtherColumn`); Column sem destino `Warned` (`NoDestination`); caso contrário `Moved`. Em `Moved` e em `Warned`, a mensagem de push (ticket 02) é gravada primeiro, e a de movimento ou de aviso depois.
- Modificar `src/actions/tasks.rs`: `pub(crate) async fn move_by_event(tx, root, thread, task, from: &BoardColumn, to: &BoardColumn, agent: &Agent) -> laravel::Result<Option<i64>>`, chamada de dentro de `act_for_event`. Ela grava `moved_by_member_id: None` e não mexe em `handoffs`, posta `Notice::CloudStepMoved` com `post_event_notice` e chama `enter` (que para as **Run**s da Column de origem com `RunCause::TaskMoved`, cresce `entry` e põe na fila a **Run** do Agent do destino). Devolve o `Device` a despachar.
- Modificar `src/actions/tasks.rs`, função `enter`: limpar `cloud_waiting_since` e `cloud_last_event_at` em toda entrada de Column (movimento de pessoa, `finish` e evento).
- Modificar `src/models/notice.rs`: `CloudStepMoved { from, to }` ("Moveu a Task de **De** para **Para** por um push na nuvem.") e `CloudStepWarned { reason: CloudWarning }`, com `CloudWarning` igual a `OtherColumn { named, current }` (os dois nomes tratados como o autor, no plano) ("A linha de etapa pede **named**, mas a Task está em **current**; nada foi movido."), `Paused` ("A Task está pausada; retome-a e mova-a à mão.") e `NoDestination` ("A Column não tem destino configurado; nada foi movido."). Textos em pt-BR e en, com o reconhecimento em pt-BR.

**Critério de Aceite em teste:**
- `tests/app/cloud_sessions.rs`, na Costura: linha certa move para o destino, grava primeiro a mensagem de push e depois a de movimento, não muda `handoffs`, deixa `moved_by_member_id` igual a `None` (mesmo quando uma pessoa a tinha movido antes), limpa o relógio, para a **Run** em curso da Column de origem e põe na fila a **Run** do Agent do destino; maiúsculas, acentos, espaços repetidos e `\r\n` casam; linha de outra Column, **Task** pausada e Column sem destino avisam e não movem, com a precedência do plano (pausada com linha de outra Column avisa `Paused`); `Regents-Etapa: @maestro` não gera **Mention**; a mesma entrega duas vezes move uma só vez; push sem linha de etapa continua `Recorded`; uma **Task** numa Column de nome repetido no **Board** casa pelo nome dela; mover à mão (`move_task`) também limpa o relógio.
- `src/actions/cloud_sessions.rs`, testes unitários de `step_of` e `same_step`.
- `src/models/notice.rs`: ida e volta das novas variantes.
