# Ticket 04: A Task sem sinal da nuvem pausa no prazo

Spec: `docs/specs/0001-cloudsession-por-webhook.md`. Plano: `00-plano.md` (decisões de design do plano valem para este ticket).

**Objetivo observável:** uma **Task** cuja **Run** terminou sem `complete` num Channel com repositório e que não recebe push no prazo fica pausada, e a Thread avisa.

**Bloqueado por:** Ticket 02

**Ponteiros de Contexto:**
- Modificar `src/actions/tasks.rs`, função `finish`: no ramo `Err(held)` com `held` igual a `Held::NoSignal`, quando a **Run** terminou `Completed` (`finish` só roda nesse caso), a Column é `ColumnKind::Agent` com Agent no Channel (`column_agent` devolve um Agent), o Channel raiz da **Task** tem `repository` e `cloud_waiting_since` está vazio, grava `cloud_waiting_since` e `cloud_last_event_at` com a hora do fim da **Run**. `Reject`, `Held::Paused`, `Held::Superseded` e `Held::Stale` não iniciam o relógio.
- Modificar `src/actions/tasks.rs`: extrair o corpo de `pause_task` para `pause(tx, thread, task, writer, notice)` (a função atual passa a chamá-la com `Writer::Member` e `Notice::TaskPaused`), que também limpa `cloud_waiting_since` e `cloud_last_event_at`.
- Modificar `src/actions/cloud_sessions.rs`: `expire() -> laravel::Result<()>`, que acha as **Task**s com `cloud_waiting_since` preenchido, não pausadas, com `cloud_last_event_at` anterior à hora de agora menos `CloudSessions.timeout_hours`, e para cada uma usa `act_for_event` e `pause` com `Writer::Agent` do Agent da Column e `Notice::CloudDeadline { hours }` no lugar de `TaskPaused`, uma só mensagem ("A sessão na nuvem não deu sinal em N horas. Olhe claude.ai/code e retome a Task."). Como o relógio só começa quando um Agent pode assinar, uma **Task** que perdeu o Agent da Column (Agent removido do Channel, Column reconfigurada) só tem o relógio limpo, sem pausa. E `prune_deliveries()`, que apaga `webhook_deliveries` com mais de 30 dias. Uma função `cloud_sessions_tick()` chama as duas.
- Modificar `src/app.rs`, em `with_ticks`: `ticks.every(10.minutes(), cloud_sessions_tick).name("cloud-sessions").when(|host| host.is_server())`, no formato das entradas que já existem.
- Modificar `src/models/notice.rs`: `CloudDeadline { hours }` em pt-BR e en, com o reconhecimento em pt-BR.

**Critério de Aceite em teste:**
- `tests/app/cloud_session_deadline.rs`, na Costura (testes chamam `expire` e `prune_deliveries` direto): uma **Run** `Completed` sem sinal, num Channel com repositório, inicia o relógio; sem repositório, **Run** com `complete`, **Run** com `reject`, **Run** `Failed`, **Task** pausada e **Task** que já esperava (o relógio não é reiniciado) não mudam o relógio; um push dentro do prazo renova "último evento aceito" (ticket 02); `expire` pausa a **Task** vencida, para as **Run**s em curso, grava a mensagem com o número de horas configurado (função nova `with_cloud_timeout(hours: &str)` em `src/testing.rs`, que define `REGENTS_CLOUD_SESSION_TIMEOUT_HOURS`) e limpa o relógio; não pausa a **Task** dentro do prazo nem a já pausada; um valor da variável menor que 1 ou inválido usa 6; `prune_deliveries` apaga só as entregas com mais de 30 dias.
