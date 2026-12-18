# Spec 0001: CloudSession — o Regents dispara a sessão e a Task volta ao Board pelo GitHub

Origem: Task 62. Decisões: DecisionDocument "Task 62 · Decisões: feat: sessões no claude --cloud" (Wiki do Channel), GLOSSARY.md (**CloudSession**) e ADR 0024.

## 1. Problema e Comportamento Observável

Hoje, o código de uma **Task** só nasce nos **Devices**, com as credenciais da máquina. O Agent de uma Column com Agent passa a poder entregar o código a uma **CloudSession**, uma sessão do Claude Code em claude.ai. O Regents não assiste à sessão. Quando a sessão faz push no branch da **Task** com a linha de etapa no último commit, o Regents move a **Task** para a Column seguinte, e os Agents locais continuam dali. Se nada chega do GitHub no prazo, a **Task** pausa e a **Thread** avisa.

## 2. Vocabulário de Domínio

- **CloudSession**: sessão do Claude Code em claude.ai, iniciada por um Agent a partir de um **Device**, para uma **Task**, no branch `regents/task-<id>` (GLOSSARY.md). Não é uma **Session**.
- **Task**, **Column**, **Thread**, **Handoff**, **Agent**, **Device**, **TaskWorktree**, **Budget**, **PublicAccess**, **AutonomyLevel**, **ApprovalRequest**, **AuditEvent**, **ChannelRoot**: como no GLOSSARY.md.
- **Column com Agent**: Column que roda um Agent (`runs_agent`). Column de revisão humana, passiva e a InteractivePlan não contam. Nenhum nome de Column é obrigatório.
- **Destino da Column**: o destino configurado da Column, o mesmo que o **Handoff** usa.
- **Última Column**: a Column de maior posição do **Board**.
- **Channel da Task**: o Channel raiz da **Thread** da **Task**.
- **Evento do GitHub**: um envio assinado da GitHub App. Esta Spec trata só do tipo `push`.
- **Linha de etapa**: última linha não vazia da mensagem do `head_commit` do push, no formato `Regents-Etapa: <nome>`. A palavra `Regents-Etapa` não distingue maiúsculas. Espaços nas pontas, `\r\n` e linhas finais em branco são ignorados. `<nome>` casa com o nome da Column em que a **Task** está depois da normalização NFD sem marcas combinantes, sem diferença de maiúsculas e de espaços repetidos. Se o **Board** tiver duas Columns com o mesmo nome normalizado, vale a de menor posição.
- **Repositório do Channel**: o par `dono/nome` que o Channel da **Task** guarda. Cada Channel guarda no máximo um. A comparação com o `repository.full_name` do evento ignora maiúsculas.
- **Relógio da nuvem**: dois dados da **Task**, "esperando desde" e "último evento aceito". Uma **Task** com "esperando desde" preenchido está **esperando a nuvem**.
- **Prazo da nuvem**: horas sem evento aceito, contadas do "último evento aceito", depois das quais a **Task** pausa. Padrão: 6 horas.

## 3. Fronteira do Sistema

### 3.1 Rota do webhook (entrada pública)

- Ponto de entrada: uma rota `POST` pública no caminho `/webhooks/github`, fora do grupo `/api`, do login, do código TOTP e da proteção CSRF. Ela passa pelo Funnel como as rotas que não são de **Device**; as rotas de **Device** continuam a recusar o Funnel.
- Pré-requisito: o **PublicAccess** ligado. Com ele desligado, o `guard_funnel` responde `403` a todo pedido do Funnel, antes de qualquer regra da rota.
- Entradas: o corpo exato do pedido (no máximo 25 MB, o limite do GitHub; acima disso, `413` antes da assinatura) e os cabeçalhos `X-Hub-Signature-256`, `X-GitHub-Event` e `X-GitHub-Delivery`.
- Validação, nesta ordem:
  1. Sem segredo configurado no host (variável ausente ou vazia), a rota recusa todo pedido (`404`). O segredo é a variável de ambiente `REGENTS_GITHUB_WEBHOOK_SECRET`.
  2. Assinatura HMAC SHA-256 do corpo exato, comparada em tempo constante. Ausente ou errada: `401`, sem ler mais nada.
  3. `X-GitHub-Delivery` já processado: `200`, sem efeito.
  4. Tipo de evento diferente de `push` e de `ping`: `200`, sem efeito. `ping` responde `200`.
- Com tudo válido, a rota extrai do corpo e enfileira: `repository.full_name`, `ref`, `head_commit` (id, mensagem e autor) e o id da entrega, e responde `202`. Se o enfileiramento falhar, responde `500`, para o GitHub reenviar.
- Valores que o cliente controla e o Regents não confia: o branch, a mensagem do commit e o nome do repositório. Só a assinatura prova a origem. Nenhum deles escolhe uma **Task** sem passar pelas regras da seção 4.
- Autorização: a assinatura é a única. O segredo existe só no host e na configuração da GitHub App, e nunca aparece em tela, log ou **AuditEvent**.

### 3.2 Campo do repositório no Channel

- Fica junto da configuração do **ChannelRoot**, na tela de configuração do Channel. Só quem configura o **Board** (`Owner`, `Admin` e quem criou o Channel) o edita.
- Aceita `dono/nome` (sem `.git`, sem barras extras) ou vazio. Outro formato é recusado com mensagem.
- A mudança gera um **AuditEvent** com o sujeito `Channel`, a ação `Updated` e os valores anterior e novo em texto simples. O GLOSSARY.md já lista `Channel` entre os sujeitos do **AuditEvent**.

### 3.3 Instrução da Column com Agent (texto, não código)

O texto da Column que o Agent lê diz, em ordem: (1) publicar o branch da **Task** no origin com push; (2) iniciar a **CloudSession** pelo shell, com um prompt que traz o objetivo, o nome do branch, o critério de aceite e o formato exato da linha de etapa; (3) encerrar a **Run** sem o sinal `complete`. As Columns seguintes dizem ao Agent para fazer fetch e fast-forward do branch no origin antes de trabalhar. Esse texto é configuração do **Board**, não funcionalidade do servidor.

### 3.4 Mensagens do Regents na Thread

Todas são `Notice`s, em pt-BR e en, escritas na **Thread** da **Task** em nome do Agent da Column onde a **Task** está. Não disparam **Mention** nem **Run**. Há quatro:
- push registrado (branch, commit curto e autor);
- **Task** movida pelo evento (Column de origem e de destino);
- aviso de etapa (linha de etapa de outra Column, **Task** pausada ou Column sem destino), com o motivo;
- prazo vencido: "A sessão na nuvem não deu sinal em N horas. Olhe claude.ai/code e retome a Task."

## 4. Módulo Profundo e Costura

### Costura pública (nova): aplicar um push à Task

Hoje a movimentação de uma **Task** exige um **Member** ou um **Handoff** de uma **Run**. A Costura nova é uma ação do servidor, chamada só pelo job que processa o evento.

- Entrada: nome do repositório, `ref`, id e mensagem do `head_commit`, autor do `head_commit` e id da entrega.
- Retorno: um de `Movida`, `Registrada`, `Ignorada` ou `Avisada`.
- Regras, em ordem, dentro de uma transação que também grava o id da entrega:
  1. O id da entrega já foi gravado: `Ignorada`, sem aviso.
  2. `ref` que não começa com `refs/heads/`, branch fora do padrão `regents/task-<número>`, ou push sem `head_commit` (branch apagado): `Ignorada`, sem registro.
  3. Nenhuma **Task** com esse número, ou **Task** fora de um **Board**: `Ignorada`.
  4. O repositório do evento difere do repositório do Channel (Channel sem repositório configurado também difere): `Ignorada`.
  5. **Task** na última Column ou em Column sem Agent: só grava a mensagem de push na **Thread** (`Registrada`), sem mudar o relógio da nuvem.
  6. **Task** pausada: só grava a mensagem de push (`Registrada`), sem mexer no relógio da nuvem. Com linha de etapa, o resultado é `Avisada`, e uma pessoa retoma e move.
  7. Todo push aceito atualiza o "último evento aceito" e, se "esperando desde" estiver vazio, o preenche. Grava a mensagem de push na **Thread**.
  8. Com linha de etapa:
     - `<nome>` diferente do nome da Column atual: `Avisada`, sem mover.
     - Column sem destino: `Avisada`.
     - Caso contrário: a **Task** vai para o destino da Column. A **Run** em curso da Column de origem para, como em qualquer saída de Column. Entrar na Column de destino dispara a **Run** do Agent dela, como hoje. `Movida`.
  9. Sem linha de etapa: `Registrada`.
- Invariantes:
  - O mesmo evento processado duas vezes move a **Task** no máximo uma vez: o índice único das entregas vistas impede a segunda gravação, e o job que falha antes de gravar não perde a entrega.
  - Nenhum evento escolhe a Column de destino: ela vem da configuração da Column.
  - A mudança de Column por evento não é um **Handoff**: não incrementa `handoffs` e não passa pelo limite do **Board**. `moved_by_member_id` fica vazio, e a contagem de entradas (`entry`) cresce como em qualquer entrada de Column.
  - Mover limpa o relógio da nuvem.
  - O Regents nunca faz push nem chama a API do GitHub.

### Relógio da nuvem

- Começa quando a **Run** de um Agent numa Column com Agent termina sem o sinal `complete`, num Channel com repositório configurado: "esperando desde" e "último evento aceito" recebem a hora do fim da **Run**.
- Cada push aceito (regra 7) o renova.
- Qualquer pausa da **Task**, de pessoa ou do prazo, o limpa. Um novo push aceito depois da retomada o recomeça pela regra 7.
- Não cobre Columns sem Agent.

### Retomar uma Task

Retomar uma **Task** que estava esperando a nuvem no momento da pausa tira a pausa, mantém o relógio limpo e não põe nova **Run** na fila. Quem quiser outra **CloudSession** a pede com uma mensagem na **Thread** ao Agent. A retomada de qualquer outra **Task** pausada continua como hoje.

### Costuras pequenas

- **Entregas vistas**: guarda o id de cada entrega, com índice único.
- **Verificação agendada, a cada 10 minutos**: (a) pausa cada **Task** esperando a nuvem sem evento aceito dentro do prazo, para as **Run**s em curso como a pausa de uma pessoa, e grava a mensagem de prazo vencido; (b) apaga as entregas vistas com mais de 30 dias.
- **Variáveis do host**: `REGENTS_GITHUB_WEBHOOK_SECRET` e `REGENTS_CLOUD_SESSION_TIMEOUT_HOURS`. A segunda é um inteiro maior ou igual a 1; ausente ou inválida, vale 6. O dono da instância as define à mão; o instalador não as grava nesta entrega.
- **Repositório do Channel**: um campo opcional do Channel.

Justificativa: a ação de mover por evento é nova porque a movimentação existente pressupõe uma pessoa ou uma **Run**. O resto é CRUD simples na Fronteira.

## 5. Plano de Testes

Na Costura (ação "aplicar um push à Task"), com banco real e fake de fila:
- push com linha de etapa certa move a **Task** para o destino, grava as mensagens na **Thread**, não conta como **Handoff** e limpa o relógio;
- repetir a mesma entrega não move duas vezes e não gera aviso;
- push sem linha de etapa registra, atualiza o último evento e preenche "esperando desde";
- linha de etapa de outra Column, **Task** pausada e Column sem destino avisam e não movem;
- repositório diferente, Channel sem repositório, tag, branch apagado, branch fora do padrão, **Task** inexistente: nada muda;
- **Task** em Column sem Agent ou na última Column: só registra;
- a linha de etapa tolera maiúsculas, acentos, espaços repetidos e `\r\n`; Columns de mesmo nome normalizado escolhem a de menor posição;
- o relógio começa no fim de uma **Run** sem `complete`, e um push dentro do prazo o renova;
- o prazo vencido pausa a **Task**, para as **Run**s e grava a mensagem;
- retomar uma **Task** que esperava a nuvem não cria **Run**; retomar outra continua criando;
- a verificação agendada apaga entregas com mais de 30 dias.

Na Fronteira (HTTP):
- assinatura válida enfileira e responde `202`; assinatura errada ou ausente responde `401`; sem segredo (ausente ou vazio) responde `404`; corpo acima de 25 MB responde `413`; falha ao enfileirar responde `500`;
- entrega repetida responde `200` sem enfileirar; `ping` responde `200`;
- a rota aceita o pedido via Funnel sem login quando o **PublicAccess** está ligado e responde `403` quando está desligado; uma rota de **Device** via Funnel continua recusada;
- editar o repositório do Channel: só `Owner`, `Admin` e o criador conseguem; formato inválido é recusado e a mudança gera **AuditEvent** com o sujeito `Channel`.

Sem teste de navegador: a única tela nova é um campo de configuração.

## 6. Fora de Escopo

- Campo de dependência entre **Tasks**, orquestração de várias sessões, modo sombra e métricas de velocidade e de reverts.
- Eventos `pull_request`, `check_suite` e `workflow_run`. O PR é aberto por um Agent local numa Column seguinte.
- Limite de **CloudSession**s ao mesmo tempo.
- Contar o gasto da nuvem no **Budget**.
- Mais de um repositório por Channel.
- Indicador de "esperando a nuvem" no **Board**.
- Chamar a API do GitHub, guardar a chave privada da App ou reenviar entregas perdidas.
- Criar, instalar e configurar a GitHub App e o webhook no GitHub (passo manual do dono da instância), e gravar o segredo pelo instalador.
- O teste de `claude --cloud` sem terminal na VPS (pendência de uma pessoa, antes da implementação).
- Mudar o daemon ou o ADR 0017.
