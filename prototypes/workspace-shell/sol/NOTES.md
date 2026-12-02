# Workspace shell · Sol · ticket #18

Protótipo estático do shell completo do Regents. O escopo inclui navegação, conversa, streaming, Threads, ApprovalRequests e Board. A exploração termina na Fase 5. Não há mudança em produção.

Abra `index.html` no Chrome. Use `?v=1`, `?v=2` ou `?v=3` para abrir uma direção. O picker também aceita `1` / `2` / `3`, `←` / `→` e `R`. O replay reinicia os dados da demonstração. O botão “Reiniciar stream” reinicia apenas o streaming.

## Fase 5 · conjunto para avaliação

| # | Variante | Eixo | Quando é a escolha certa | Custo |
| --- | --- | --- | --- | --- |
| 1 | Dueto | Navegação lateral persistente; conversa principal com Board ao lado; aprovações em painel sobreposto | O Member coordena Agents pela conversa e precisa acompanhar Tasks sem trocar de superfície | Três áreas disputam largura. O Board tem rolagem horizontal em desktop menor. |
| 2 | Mesa | Navegação horizontal; Board ocupa a maior área; conversa fica em uma faixa lateral; mobile abre no Board | O trabalho começa pela escolha de uma Task e pelo responsável da Column | A conversa estreita exige mais rolagem. Agents, pastas e acessos do Workspace ficam no menu. |
| 3 | Foco | Uma superfície por vez; conversa central; Board e aprovações têm páginas próprias; navegação sob demanda | O Member precisa ler streaming ou decidir aprovações com atenção, em desktop e PWA | Trocar de superfície esconde o contexto anterior. O estado geral do Board exige uma ação. |

## Decisões comuns

- Tokens Maestro Dark e Light, Bricolage Grotesque, Inter e IBM Plex Mono. O botão de sol/lua troca o tema. A única dependência externa do HTML é Google Fonts.
- Picker copiado da skill, com nomes próprios. Markup, CSS e wiring de referência permanecem. Em mobile, o atributo permitido `data-position="top"` evita cobrir a navegação inferior. Há 64 px reservados para o harness.
- Avatares Aro: reutilização de `rpoly`, formas, famílias de olhos, `head`, `member` e `markMaestro` das referências. Cada Agent tem kit distinto. Anel = estado; CLI em texto. Device offline usa cinza próprio. Olhos estáticos até 24 px; olhar para cima em ApprovalRequest a partir de 32 px. Member usa círculo e batuta a 32°.
- Navegação oferece dois Workspaces, três Channels, DirectMessages, cinco Agents com CLI, Device, online/offline e raiz. Wiki, Routines e Budget têm painéis utilizáveis. O segundo Workspace usa o mesmo conjunto de dados de demonstração e informa isso ao trocar.
- Conversa: Mention por `@` ou pelo botão; envio por Enter; Shift + Enter preserva quebra de linha. A Message fica visível. O gatilho de um Agent ocupado é informado como entrada na fila FIFO.
- Streaming simulado por timers: pensamento, duas tool-calls e texto incremental. “Reiniciar stream” repete a sequência. O Run da demonstração termina essa sequência em pausa por aprovação. Pensamento e conteúdo completo podem ser expandidos com teclado.
- ApprovalRequests AR-128 e AR-129 pertencem a chamadas paralelas do mesmo Run. Cada uma tem card e decisão própria. A ação pode ser aprovada uma vez, aprovada até o fim do Run ou rejeitada com motivo opcional. Não há edição de parâmetros nem aprovação em lote.
- Cada card mostra tipo, conteúdo completo expansível, motivo da CLI, Agent/CLI, origem, Run, Device, raiz e relógio de 30 minutos. A expiração produz recusa e conserva o card. Aprovação mostra “Aprovado por Rafael”. Há histórico de expirado e cancelado.
- A central inclui um DeviceMcpServer de outro Device. Seu DeviceGrant restringe a decisão a Bianca. O Member atual, Rafael, vê o conteúdo e a explicação da trava, sem ações. O histórico inclui um McpServer com argumentos JSON.
- Perfil do Agent expõe AutonomyLevel. `Autonomous` está desabilitado acima do teto `Edits allowed` do DeviceGrant. A mudança é informada para o próximo Run.
- Board tem Column passiva, Column de Agent e Column de revisão humana. Cada Task abre sua Thread dedicada. O seletor de Column move a Task. Entrar na Column do Agent informa entrada na fila. Mover T-42 cancela os ApprovalRequests pendentes do Run anterior.
- `codex-review` aguarda a raiz usada por R-84, conforme ADR 0005. T-44 espera na fila do mesmo Agent, conforme ADR 0002. Não há representação de Runs concorrentes no mesmo Agent.
- DirectMessage não tem Board. O botão mobile correspondente fica indisponível. Threads de Message e de Task permitem enviar respostas.
- Budget usa tokens e mostra Agent e DeviceGrant. Salvar teto abaixo do consumo atual interrompe o Run e cancela os ApprovalRequests; novas Mentions exibem aviso de gatilho descartado. Routine permite um Firing pendente, sem disparo duplicado. Wiki mantém a revisão editada durante a variante atual.
- No rodapé desktop, “Simular queda” e “Simular reconexão” mostram a recuperação por snapshot. Não há transporte SSE real neste HTML.
- Painéis têm nome acessível, foco inicial, contenção de Tab, Escape e botão de fechar. Motion usa entrada de 180 ms com ease-out; reduced-motion remove animações. Troca de variante é instantânea.

## Como ver o mobile

Reduza a janela para até 760 px ou use o modo responsivo do navegador em **390 × 844**. Não é preciso servidor. Dueto abre na conversa; Mesa abre no Board; Foco abre na conversa. A barra inferior troca conversa, Board e aprovações. “Workspace” abre a navegação completa. No Board, role horizontalmente para acessar as três Columns. Os painéis ocupam a largura disponível. O picker fica acima do shell.

## Verificado

Chrome headless local, via Chrome DevTools Protocol. O preview compartilhado não estava disponível; o fallback foi local. Foram capturadas 12 imagens em `screenshots/`: 3 variantes × Dark/Light × desktop **1440 × 1000** / mobile **390 × 844**.

Em todas as 12 combinações: render do shell; ausência de overflow horizontal da página; uma seleção ativa no picker; central com trava do DeviceGrant; histórico expirado; aprovação única; rejeição com motivo; abertura da Thread da Task; mudança de Column; DirectMessage sem Board; envio de Message; timer de streaming; teto de AutonomyLevel; Firing de Routine. A inspeção final não registrou erros de JavaScript ou de console.

Checks adicionais: aprovação até o fim do Run; expiração real da função de relógio com avanço simulado de 30 minutos; hard stop de Budget com cancelamento; aviso de reconexão; seleção do picker por teclado com atualização de `?v`; edição e incremento de revisão de WikiPage. Inspeção visual das capturas desktop e mobile confirmou a hierarquia e o posicionamento do picker.

## Não verificado e limites

- Sem backend, autenticação real, enforcement de DeviceGrant, CLI, SSE, armazenamento persistente, isolamento real entre Workspaces ou execução real de Routines. Esses comportamentos são estados locais para comparar layouts.
- Não há instalação PWA, service worker, push ou teste em iOS/Android físico. Mobile foi verificado no Chromium com viewport emulado.
- A movimentação de Task usa seletor de Column, sem drag-and-drop. O Handoff automático não é simulado.
- AutonomyLevel usa um valor de demonstração compartilhado entre perfis. Conteúdo e contadores de alguns resumos são fixos; não constituem uma projeção completa do domínio.
- Reduced-motion foi conferido no CSS; não houve ensaio com leitor de tela, auditoria formal de contraste ou teste de todas as larguras intermediárias.
- Os dados são reiniciados ao trocar a variante, usar replay ou recarregar. A URL guarda a direção, não as alterações de demonstração.
