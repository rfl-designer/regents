# Shell Principal do Workspace — Neon (Ticket #18)

Arquivo autocontido: [`index.html`](./index.html) (CSS e JS inline; apenas Google Fonts externo).

## Como abrir e testar

- **Troca de variantes (picker verbatim de `PICKER.md`)**: clique em **Palco**, **Mesa** ou **Bússola** no picker flutuante, use as teclas `1`–`3` ou `←`/`→`, ou abra diretamente via URL `?v=1`, `?v=2` e `?v=3`.
- **Reiniciar streaming ao vivo**: pressione `R`, clique em `↻` no picker ou clique em `↻ Stream` / `↻ Reiniciar`.
- **Modo Mobile / PWA**:
  1. No desktop, clique em **Mobile PWA** na barra superior do harness para abrir o shell em um quadro de `390px` com navegação inferior de PWA.
  2. Em largura real de celular (`≤ 820px`, ex.: DevTools em `390 × 844`), o layout entra automaticamente no modo PWA sem precisar do alternador.
- **Tema e trava de `DeviceGrant`**: alterne **Dark / Light** e a visão **Rafael / Bianca** na barra superior para testar a trava de dono do `DeviceGrant` no `Device` `vps-prod-01` (dona: `Bianca Torres`).

## Variantes (Fase 5)

| # | Variante | Eixo | Quando é a escolha certa | Custo |
| --- | --- | --- | --- | --- |
| 1 | **Palco** | Foco modal no centro (`Conversa` · `Board` · `Aprovações`) + rail de `Workspace` + faixa fixa de `ApprovalRequest` + drawer contextual à direita (`Thread` e governança do `Agent`). | O `Member` trabalha em blocos longos de conversa ou em um `Board` de 4+ `Column`s e precisa da largura total da tela sem perder visibilidade das aprovações pendentes. | Não exibe a conversa em streaming e o `Board` ao mesmo tempo; exige troca de aba entre os dois. |
| 2 | **Mesa** | Bancada dividida ao vivo (`Conversa` e `Board`/fila HITL lado a lado com proporção `65/35`, `50/50`, `35/65`) + barra superior unificada + `Agent`s agrupados por `Device`. | Quem conduz vários `Agent`s em paralelo quer mover `Task`s (`Handoff`), abrir a `Thread` da `Task` à esquerda e resolver `ApprovalRequest`s enquanto observa o streaming continuar ao vivo. | Densidade visual maior em telas de `1280–1440px`; `Column`s do `Board` ficam em grade compacta quando os dois painéis dividem a largura. |
| 3 | **Bússola** | Triagem primeiro: inbox operacional à esquerda (`Atenção imediata` com cronômetros de `ApprovalRequest` acima dos `Channel`s) + faixa expansível do `Board` no topo da conversa + lente dedicada de triagem HITL. | Uso assíncrono e intenso em mobile/PWA, em que o papel principal do `Member` é resolver `ApprovalRequest`s, checar `Run`s, `Routine`s e `Budget` e intervir em `Thread`s específicas. | Hierarquia menos convencional que um shell clássico de chat; times que preferem o `Board` completo sempre aberto precisam abrir a lente `Board`. |

## Decisões comuns aplicadas nas três variantes

- **Identidade visual Maestro**: tokens Dark (`#0A0D12` / `#22D3EE`) e Light (`#F4F7FA` / `#0284C7`), tipografia `Bricolage Grotesque` + `Inter` + `IBM Plex Mono`, raios suaves e marca com batuta a `32°`.
- **Avatares de `Agent` (direção Aro, ticket #33) e `Member`**: cabeça 2D flat não circular (6 formas × 6 tons pastéis × 6 famílias de olhos, sem gêmeos) → anel de estado vivo (`porcelain` no ócio, `--accent` girando em `Run`, `--fg-subtle` tracejado na fila, `--warn-fg` + filete âmbar entre visor e anel em `ApprovalRequest`, cinza neutro próprio em `Device` offline, nunca `--danger`) → visor escuro → só olhos. LOD estático em `≤ 24px`. `Member` humano usa círculo com batuta a `32°`. CLI (`claude`, `codex`, `agy`) aparece apenas em texto.
- **Card de `ApprovalRequest` (ADR 0009, ticket #14)**:
  - Três ações: **Aprovar**, **Aprovar até o fim do `Run`** e **Rejeitar** (com campo opcional de motivo); sem edição de parâmetros.
  - Exemplos reais dos 4 tipos de ação: `Comando`, `Edição` (com diff unificado), `DeviceMcpServer` e `McpServer` (com argumentos JSON), todos truncados com botão **Expandir completo**.
  - Chamadas paralelas do mesmo `Run` (`claude-backend`, Run `#412`) usam cards independentes.
  - Exibe motivo informado pela CLI, `Device`, raiz, contagem regressiva viva de 30 min (expira como rejeição) e seletor de `AutonomyLevel` limitado pelo teto do `DeviceGrant` (opções acima do teto ficam desabilitadas).
  - Cards resolvidos (`Aprovado por X`), expirados e cancelados permanecem visíveis (compactos na linha do tempo com botão **Detalhes** e na aba **Histórico** da central).
  - Trava de dono no `DeviceGrant` (`vps-prod-01`): quando visto como `Rafael`, os botões somem e surge o aviso de restrição para `Bianca Torres`.
- **Domínio e ADRs**:
  - **ADR 0002 / 0005**: fila FIFO por `Agent` e lock exclusivo em raízes sobrepostas (`agy-docs` em `~/code/regents/docs` aguarda `claude-backend` liberar `~/code/regents`; ao aprovar ambos os cards de `claude-backend`, o lock libera e o estado atualiza).
  - **ADR 0006**: indicador de stream `SSE · snapshot` e streaming ao vivo simulado (`Pensamento`, tool-calls com tempo e saída, texto com cursor e contagem `in · out · reason`).
  - **ADR 0011**: tela de `Budget` de tokens por `Agent` e por `DeviceGrant`, barra âmbar em `≥ 80%` (`claude-backend` a `84%`) e hard stop em `100%` (`claude-infra`).
  - **ADR 0012**: tela de `Routine`s com limite de 1 `Firing` ativo/pendente por vez (botão **Executar agora** bloqueado enquanto ativo), `Thread` nova com `Session` limpa e registros `skipped` / `dropped`.
  - **Board e `Task`s**: 3 tipos de `Column` (`Passiva`, `Agent` com instrução de estágio e `Revisão humana`); mover uma `Task` (`Handoff`) atualiza a fila e cancela `ApprovalRequest`s pendentes daquela `Task`; clicar em **Thread** abre a `Thread` dedicada da `Task`.

## O que foi verificado e o que não foi verificado

### Verificado (Chromium headless via Playwright)
- Renderização completa das 3 variantes (`?v=1`, `?v=2`, `?v=3`) em Desktop (`1440 × 900`) e Mobile real (`390 × 844`), mais o quadro simulado `Mobile PWA (390px)`.
- Temas **Dark** e **Light** com inspeção visual de screenshots.
- Console limpo (`0` erros de console e `0` exceções de página), inclusive ao abrir diretamente por `file://` e ao usar teclas `1`, `2`, `3`, `←`/`→` e `R`.
- Fluxos interativos testados: aprovação simples, rejeição com motivo, trava de dono do `DeviceGrant` (Rafael vs. Bianca), limite de `AutonomyLevel` pelo teto do `DeviceGrant`, `Handoff` no `Board`, abertura de `Thread` dedicada de `Task`, menu `@Mention` e envio de `Message`, busca na `Wiki`, `Routine`s e `Budget`.
- Ausência de sobreposição do picker inferior sobre o compositor de mensagens ou a barra de abas mobile.

### Não verificado
- Comportamento de `prefers-reduced-motion: reduce` em runtime (implementado via media query CSS, não emulado na captura do Chromium).
- Drag-and-drop por ponteiro/toque no `Board` (o movimento de `Task` usa botões explícitos `←` / `Handoff →` para funcionar igual em desktop e mobile sem depender de arraste).
- Navegação completa por leitor de tela (VoiceOver/NVDA), além de atributos `role`, `aria-label`, `aria-pressed` e `aria-current`.
