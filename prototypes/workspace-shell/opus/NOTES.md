# Shell do Workspace — Opus (ticket #18)

Arquivo: `index.html` (autocontido; só Google Fonts é externo). Abra direto no navegador.

- **Picker** (topo, no centro): `1`/`2`/`3` ou `←`/`→` trocam a variante. `R` ou `↻` reinicia a variante (estado e streaming). `?v=N` abre a variante N.
- **Controles do protótipo** (canto direito; abaixo do picker em telas estreitas):
  - **Tema**: Dark/Light.
  - **Viewport**: Desktop/Celular. Celular põe o app num quadro de 390 × 844 px.
  - **Ver como**: Rafael/Diego. Diego é o dono do `vps-prod-01`, que tem a trava no `DeviceGrant`.
  - **↻ Reiniciar streaming**: roda o cenário de novo.
- **Como ver o mobile**: use **Viewport: Celular** ou abra o arquivo numa janela com menos de 700 px. O layout usa *container queries* no quadro do app, por isso os dois caminhos dão o mesmo resultado.

## Cenário (o mesmo nas 3 variantes)

O cenário mostra o Workspace "Regents Core" (há também "Maré Studio" e "Casa"), com 5 `Agent`s em 4 `Device`s:

1. Aos 0,6 s, Rafael menciona `@claude-backend` e `@codex-review` no `#regents-core`.
2. `claude-backend` (AutonomyLevel `Supervised`) mostra o pensamento, chama ferramentas e escreve texto em streaming. Depois para em **2 `ApprovalRequest`s paralelos** (2 edições com diff). Após a aprovação, roda os testes e para de novo num 3º pedido (`cargo test`).
3. `codex-review` espera na fila: a raiz `~/code/regents` está travada por `claude-backend` (ADR 0005).
4. Aos 2,4 s, Diego devolve T-138 para "Revisão de código". Aos 3,8 s, Bianca move T-141 para "Implementação". As duas `Task`s entram nas filas FIFO (ADR 0002).
5. A ordem de execução segue o horário do trigger. Depois das aprovações vem a cascata: `codex-review` revisa a menção, depois T-138, e faz o `Handoff` para "Revisão humana". Em seguida `claude-backend` pega T-141, que pede aprovação de novo; depois do `Handoff`, `codex-review` revisa T-141.
6. Também há pedidos pausados quando a tela abre:
   - `agy-docs` na DM: `McpServer` `github.create_pull_request`, com 20 min restantes.
   - `codex-front` no `#infra`: `DeviceMcpServer` `playwright.browser_take_screenshot`, com a trava do `DeviceGrant`. Só Diego decide.
   - Histórico com os outros estados do card: aprovado por Diego, expirado (contou como rejeição) e cancelado (Run parado).
7. Outros gatilhos funcionam: menção livre no composer (com autocomplete `@`), DM com `Agent`, `Thread` de mensagem, `Thread` da `Task` e "Executar agora" da `Routine`.
   - O `Firing` fica pendente enquanto `codex-front` aguarda Diego (ADR 0012).
   - Mencionar `@claude-infra` descarta o trigger: o `Budget` do `DeviceGrant` `mini-casa` está esgotado (ADR 0011).

## Variantes

| # | Variante | Eixo | Quando é a escolha certa | Custo |
| --- | --- | --- | --- | --- |
| 1 | **Abas** | O `Board` é uma **aba** do `Channel` e substitui a conversa. A central de aprovações é uma **página** da sidebar. `Thread`, `Task` e `Agent` abrem num painel à direita. No celular: navegação em pilha (lista → conversa → painel) e uma tab bar (Início, Aprovações, Wiki, Routines, Budget). | O time trabalha "uma coisa por vez": conversa **ou** Kanban. Quer o modelo mental do Slack/Discord, com custo de aprendizado zero, e o mobile mais previsível. | O estado vivo do `Board` some enquanto você conversa (só o avatar com anel e a sidebar o mostram). Aprovar exige ir até a página ou rolar até o card no canal. A troca de aba é uma troca de contexto. |
| 2 | **Palco** | Conversa e `Board` **lado a lado**, com divisor arrastável e botão para ocultar o Board. Abrir uma `Task` ou `Thread` **troca a conversa** pelo Thread dela, e o `Board` continua visível. As aprovações ficam numa **bandeja** na barra do topo, com contador. Wiki, Routines e Budget abrem numa gaveta à direita. No celular: dois painéis com swipe (scroll-snap) e um seletor Conversa/Board; a sidebar vira gaveta; a bandeja e a gaveta viram bottom sheets. | O `Board` é o centro do trabalho: os Members veem os `Handoff`s acontecerem enquanto falam com os `Agent`s. Funciona bem em monitor largo. | Precisa de ≥ 1200 px para respirar: as Columns ficam estreitas e os cards de aprovação ficam altos na coluna da conversa. No celular, o swipe esconde metade do palco. A bandeja é um popover: fecha ao clicar fora e some da vista. |
| 3 | **Pódio** | Centrada no `Agent` (a orquestra). No topo do canal, uma **faixa de músicos** mostra cada `Agent` com anel de estado e uma linha viva do Run. Abaixo, o `Board` aparece como **faixa-resumo** (Column, responsável e um ponto por `Task` com o estado) e abre por cima da conversa. À direita fica o **Pódio fixo**: aprovações pendentes (a que expira primeiro vem antes), Runs ao vivo e as decisões recentes. No celular: a orquestra vira um dock embaixo, e um botão âmbar abre a **triagem** (um card por vez, anterior/próximo). | O Regent rege vários `Agent`s ao mesmo tempo e a principal tarefa humana é **decidir**: aprovações nunca ficam fora da vista, e o estado de cada músico é lido de relance. | A tela é mais densa (3 colunas + 2 faixas). O card de aprovação aparece duas vezes no desktop (no canal e no Pódio). O `Board` completo é um overlay, não um lugar fixo. Em telas de 1024–1200 px a conversa fica estreita. |

## Decisões comuns às 3

- **Card de `ApprovalRequest`** (ADR 0009, #14):
  - Ações: Aprovar, Aprovar até o fim do `Run` (vale para o mesmo tipo de ação no resto daquele Run) e Rejeitar com motivo opcional (campo de texto antes de confirmar).
  - Conteúdo:
    - Tipo: Comando, Edição, `DeviceMcpServer` ou `McpServer`.
    - Comando completo, ou caminho + diff, ou ferramenta + JSON. Diff e JSON são truncados em 6 linhas, com botão para mostrar tudo.
    - Motivo da CLI, `Device` (com indicador online), raiz, hora do pedido e contagem regressiva de 30 min com barra. A expiração conta como rejeição; o relógio roda e expira de verdade.
  - Cada chamada paralela tem o seu card dentro do próprio tool-call.
  - Card resolvido: "Aprovado por X", "Aprovado até o fim do Run #N por X", "Rejeitado por X · motivo", "Expirou sem resposta" ou "Cancelado: Run parado por X".
  - Com a trava do `DeviceGrant`, quem não é o dono vê um aviso no lugar das ações.
  - O rodapé do card tem o seletor de `AutonomyLevel` do Agent. As opções acima do teto do `DeviceGrant` ficam desativadas, e a mudança vale do próximo Run. Em `McpServer`, o rodapé explica que o risco vem do Admin.
  - O mesmo seletor aparece no perfil do Agent.
- **Cabeças Aro** (#33): copiei `head()` da referência `cabecas/opus` (`?v=2`).
  - O anel mostra só o estado: porcelana em repouso, `--accent` girando em Run, `--fg-subtle` tracejado na fila, `--warn-fg` no `ApprovalRequest`, cinza próprio quando o Device está offline (sem `--danger`).
  - **Novo**: filete âmbar entre o visor e o anel no `ApprovalRequest`.
  - Humor dos olhos só a partir de 32 px; arte estática ≤ 24 px.
  - 6 Agents com forma, cor e olhos únicos.
  - `Member` = círculo com a batuta a 32°. CLI só em texto.
- **Streaming**: pensamento recolhível ("Pensou por N s"), tool-calls com estado (executando, ok, aguarda aprovação, rejeitado, cancelado) e texto com caret. O cabeçalho mostra `Run #N`, um cronômetro e o botão **Parar**, que cancela os pedidos pendentes do Run.
  - Só o corpo da mensagem é re-renderizado a cada tick. A estrutura re-renderiza preservando scroll, foco e cursor.
  - As animações de entrada (painel, sheet, bandeja) rodam só na primeira aparição.
- **Domínio**:
  - Um Run por `Agent` com fila FIFO visível no perfil.
  - Trava de raiz entre `Agent`s com raízes sobrepostas, com o motivo na sidebar.
  - `Column` passiva, de `Agent` (responsável + instrução + contagem em Run e na fila) ou de revisão humana (Concluir/Devolver).
  - Mover uma `Task` (arrastar ou pelo seletor no Thread) cancela o Run dela e a tira da fila.
  - `Handoff` automático; cada `Task` tem `Thread` dedicada.
  - `Routine` com `Firing` em `Thread` nova e "Executar agora" bloqueado enquanto houver `Firing` pendente.
  - `Budget` em tokens (âmbar ≥ 80 %, hard stop a 100 %), em `Agent` e em `DeviceGrant`.
  - Wiki com busca de texto completo.
- Só termos do `GLOSSARY.md`. Nada de "bot", "card" de Task ou "DM" na UI: a UI escreve `DirectMessage`.

## Verificado

Chromium headless (playwright-core), 1440 × 900 e 390 × 844:

- As 3 variantes renderizam em Dark e Light, desktop e celular. O console fica limpo (zero erros e zero warnings), inclusive durante todo o roteiro de interações.
- Interações testadas por script:
  - aprovar e "aprovar até o fim do Run" nos 2 cards paralelos;
  - rejeitar o comando com motivo, e o Agent segue o ramo de rejeição;
  - cascata de fila, trava e `Handoff`;
  - arrastar T-143 para "Implementação": a Task entra na fila de `claude-backend`;
  - abrir `Task` e `Thread`; página e bandeja de Aprovações; triagem no celular;
  - "Executar agora" da Routine, que fica pendente;
  - autocomplete `@` com Enter;
  - trigger descartado por `Budget`;
  - "Ver como Diego" mostra as ações no pedido com trava, e a aprovação libera o Run e o Firing;
  - troca de `AutonomyLevel`, com `Autonomous` bloqueado pelo teto;
  - Parar Run cancela os pedidos;
  - divisor do Palco; troca de Workspace;
  - navegação mobile: pilha do Abas, swipe e gaveta do Palco, sheet do Pódio.

## Não verificado

- `prefers-reduced-motion`: conferido só no CSS. O preview não emula essa preferência.
- Leitor de tela: os rótulos ARIA existem, mas não testei com VoiceOver.
- Navegação só por teclado entre Columns: dá para abrir uma Task com Enter, mas não para movê-la pelo teclado sem o seletor do Thread.
- O arrastar com toque no celular não funciona (HTML5 drag & drop). No celular, mova a `Task` pelo seletor "Column" no Thread dela.
- O dono do `DeviceGrant` e a visibilidade de `DirectMessage` não filtram a central quando você "vê como Diego". O protótipo mostra todos os pedidos do Workspace.
- Contraste do `--warn-fg` Light sobre o visor escuro no filete: perto de 3:1, como na rodada #33.
