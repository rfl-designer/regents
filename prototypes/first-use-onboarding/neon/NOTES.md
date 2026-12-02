# Onboarding de Primeiro Uso — Neon (Ticket #26)

Arquivo autocontido: [`index.html`](./index.html) (CSS e JS inline; apenas Google Fonts externo).

## Como abrir e testar

- **Trocar variantes (picker verbatim de `PICKER.md`)**: clique em **Pórtico**, **Roteiro** ou **Estreia** na pílula inferior, pressione `1`–`3` ou `←`/`→`, ou abra diretamente com `?v=1`, `?v=2` e `?v=3`.
- **Reiniciar a jornada**: pressione `R`, clique em `↻` no picker ou clique em **↻ Reiniciar** na barra superior.
- **Ver o mobile (PWA)**:
  1. No desktop, clique em **Mobile PWA (390px)** na barra superior do harness para emular o quadro de `390px` com navegação inferior e alvos de toque `≥ 44px`.
  2. Em largura real de celular (`≤ 820px`, por exemplo DevTools em `390 × 844`), o layout entra no modo PWA automaticamente e abre o shell Bússola na aba **Triagem**.
- **Tema e desvios**: alterne **Dark / Light** e use o seletor **Desvio** na barra superior para disparar:
  - `Token de setup expirado` (bloqueia etapa 1 e orienta `regents setup-link`);
  - `Código de pareamento expirado` (expira o código do `macbook-pro-m4` e permite gerar outro);
  - `Device offline (> 45 s)` (anel cinza neutro `--off-ring`, nunca `--danger`, bloqueia novo `Run`);
  - `CLI sem login (bloqueia Agent)` (exibe o motivo, o comando na máquina e o botão de simulação).
- **Estados vazios do shell**: clique em **Pular tudo (shell vazio)** na barra superior para entrar no shell Bússola com todas as etapas opcionais adiadas e inspecionar cada superfície vazia.

## Variantes (Fase 5)

| # | Variante | Eixo | Quando é a escolha certa | Custo |
| --- | --- | --- | --- | --- |
| 1 | **Pórtico** | Wizard linear em tela cheia antes do shell (trilho de 6 passos + saída antecipada **"Entrar no Workspace agora"**) que entrega o usuário pronto no `#geral` do shell Bússola. | O `Owner` acabou de instalar o Regents na VPS e quer concluir a infraestrutura (`Device`, `DeviceGrant`, `Agent`, `Invitation`) com foco total, sem a densidade do shell competindo por atenção. | Atrasa a chegada ao shell e à conversa real; quem prefere explorar o `Workspace` primeiro precisa acionar a saída antecipada. |
| 2 | **Roteiro** | Entrada imediata no shell Bússola após a URL de setup + checklist viva em **Atenção imediata** e faixa de progresso no `#geral` + drawer contextual à direita (sheet no mobile). | O `Owner` aprende a geografia do shell Bússola desde o primeiro minuto, distingue o caminho mínimo das etapas **"Quando quiser"** e vê `Agent`s e `Member`s surgirem na sidebar ao vivo. | Mais informação na tela logo na entrada; exige absorver a navegação do Bússola enquanto configura `Device`s e `DeviceGrant`s. |
| 3 | **Estreia** | Setup conversacional dentro da linha do tempo do `#geral`: cartões de sistema interativos que se compactam em histórico conforme concluídos ou pulados, conduzindo direto ao compositor do primeiro `Run`. | Prioriza sensação imediata de conversa, ensina na prática o padrão de cartões inline da timeline (o mesmo dos `ApprovalRequest`s) e oferece fluxo vertical limpo em celular/PWA sem drawers aninhados. | Mistura configuração de infraestrutura (`Device`, `DeviceGrant`, `Invitation`) no histórico inicial do `#geral`, o que pode parecer informal para quem espera telas administrativas separadas. |

## Decisões comuns (ordem, pular/voltar e estados vazios)

### 1. Ordem das etapas e o que pode ficar para depois

1. **Criar primeiro `User` (`Owner`) e `Workspace` via URL de setup (24 h, uso único)**: única etapa obrigatória. Sem ela não existe sessão nem `Workspace`. Inclui "Lembrar-me" marcado, sem SMTP e sem 2FA. Se o header `Tailscale-User-Login` estiver presente, explica que o vínculo nunca ocorre por e-mail igual e fica disponível explicitamente no perfil (ADR 0007).
2. **Aprovar a VPS pré-pareada (`regents-vps`) como `Device`**: pulável. Um timer simula o daemon `regents-device` (`systemd --user`, não-root) conectando via `wss://` e reportando `DeviceRoot`s e inventário de CLIs. Exibe o aviso obrigatório de que `DeviceRoot` não é sandbox.
3. **Parear outro `Device` (`macbook-pro-m4`)**: opcional ("Quando quiser"). Mostra o instalador servido pela instância (`macOS arm64` / `Linux amd64`), valida `DeviceRoot` recusando `/` e `$HOME` inteiro, simula `regents-device pair` com código de *device authorization* e exige confirmação no navegador já logado.
4. **Conceder um `DeviceGrant` ao `Workspace`**: pulável, mas depende de ao menos um `Device` aprovado (quando falta `Device`, oferece atalhos diretos para aprovar a VPS ou parear outro `Device`). Só o dono do `Device` concede; teto padrão `Edits allowed`; trava "Só o dono decide `ApprovalRequest`s" ligada por padrão; `Budget` de tokens opcional (ADR 0001, ADR 0009, ADR 0011).
5. **Criar o primeiro `Agent`**: pulável, mas depende de um `DeviceGrant`. Lê o inventário real do `Device` e **bloqueia** a criação quando a CLI está ausente ou sem login (exibe motivo, comando exato na máquina e simulação de correção). Inclui o **kit Aro** (ticket #33: 7 formas não-circulares × 6 pastéis × 6 olhos, semente determinística e recusa de gêmeos), seletor de `AutonomyLevel` limitado pelo teto do `DeviceGrant`, `AgentSecret`s opcionais só de escrita (recusa nomes reservados `PATH`, `HOME`, `SHELL`, `LD_*`, `DYLD_*`, `NODE_OPTIONS`, `*_PROXY`) e convite ao `#geral`.
6. **Convidar o primeiro `Member` (`Invitation`)**: opcional ("Quando quiser"). Link de uso único, 7 dias, revogável, papel `Member` ou `Admin` (`Owner` só por promoção), sem e-mail preso. Mostra estados `Pendente`, `Aceita` e `Revogada` e inclui prévia interativa da tela de aceite de `Bianca Torres` com a caixa **"Vincular meu login Tailscale"** já marcada.
7. **Primeiro `Run` em `#geral`**: `@Mention` ao `Agent` no compositor (substituindo o token `@...` em curso com cursor no fim), streaming ao vivo (`Pensamento`, `tool-call`s, texto com cursor), `ApprovalRequest` inline quando `AutonomyLevel` ≠ `Autonomous` (com **Aprovar**, **Aprovar até o fim do `Run`** e **Rejeitar**) e fechamento com contagem de tokens.

### 2. Estados vazios do shell Bússola quando o usuário pula etapas

- **Atenção imediata (topo da sidebar)**: concentra as pendências acionáveis na ordem de dependência (aprovar VPS → conceder `DeviceGrant` → criar `Agent` → disparar primeiro `Run`, mais `Invitation` pendente e `Device` offline), servindo como caminho de retorno único.
- **Lista de `Agent`s na sidebar**: quando vazia, explica exatamente qual pré-requisito falta e exibe o botão direto para essa etapa.
- **Lista de `Member`s na sidebar**: quando há apenas o `Owner`, exibe estado vazio enxuto com botão **Gerar `Invitation`**.
- **Timeline e compositor do `#geral`**: continuam ativos para `Message`s humanas; quando não há `Agent`, mostram um cartão de estado vazio apontando o próximo passo mínimo até o primeiro `Run`, e o menu `@` avisa que nenhum `Agent` está convidado ao `Channel`.
- **Faixa do `Board`**: indica que `#geral` ainda não tem `Board` (criação opcional); quando criado, permanece recolhida no celular para não empurrar a primeira `Message`.
- **Lentes da rail (`Aprovações`, `Devices`, `Wiki`, `Routines & Budget`)**: todas abrem com estados vazios claros e caminho de retorno ao `#geral`.

### 3. Craft, identidade e correções obrigatórias do ticket #18

- **Identidade Maestro + Avatares Aro**: tokens Dark (`#0A0D12` / `#22D3EE`) e Light (`#F4F7FA` / `#0284C7`), `Bricolage Grotesque` + `Inter` + `IBM Plex Mono`, marca com batuta a `32°`, avatares Aro com anel de estado vivo (incluindo filete âmbar no `ApprovalRequest` e cinza neutro `--off-*` em `Device` offline), `Member` circular com batuta a `32°`, CLI exibida apenas em texto.
- **Sem re-render total**: cliques em listas, digitação em campos, menu `@Mention` e chunks de streaming atualizam apenas as regiões `[data-region="..."]` ou o nó da `Message` ativa, preservando foco e posição do cursor.
- **Alvos de toque `≥ 44px` no mobile**: botões, itens de triagem, opções de kit Aro, seletores de `AutonomyLevel` e abas da barra inferior PWA respeitam `min-height: 44px` em `≤ 820px` e no modo `Mobile PWA (390px)`.

## O que foi verificado e o que não foi verificado

### Verificado (Chromium headless via Playwright)

- Renderização e interação ponta a ponta das 3 variantes (`?v=1`, `?v=2`, `?v=3`) em Desktop (`1440 × 900`), Mobile simulado (`390px`) e Mobile real (`390 × 844`), em temas **Dark** e **Light**.
- Console limpo: `0` erros de console e `0` exceções de página em toda a bateria.
- Jornada completa das 7 etapas: URL de setup, timer de conexão da VPS, validação de `DeviceRoot` recusando `/`, pareamento do `macbook-pro-m4` com código, `DeviceGrant`, bloqueio por CLI sem login + simulação de resolução, recusa de `AgentSecret` reservado (`PATH`), recusa de gêmeos no kit Aro, `Invitation` + modal de aceite de `Bianca Torres` (com Tailscale marcado), `@Mention` sem duplicação de `@`, streaming do primeiro `Run` e resolução do `ApprovalRequest` inline.
- Todos os 4 desvios (`token_expired`, `pair_expired`, `device_offline`, `cli_no_login`) e botão **Pular tudo (shell vazio)**.
- Conferência de geometria: alvos de toque mobile `≥ 44px` e ausência de sobreposição do picker inferior sobre o compositor ou a barra mobile.
- Inspeção visual de screenshots nas 3 variantes, Dark/Light e Mobile real.

### Não verificado

- Emulação em runtime de `prefers-reduced-motion: reduce` (coberto via `@media (prefers-reduced-motion: reduce)` no CSS para todas as animações, incluindo anel giratório, pontos pulsantes e cursor de streaming).
- Navegação completa por leitor de tela (VoiceOver/NVDA), além de atributos `role`, `aria-label`, `aria-pressed`, `aria-expanded` e `aria-current`.
- Cópia para a área de transferência (`navigator.clipboard`) em contexto `file://` com restrições de permissão do navegador (o feedback visual "Copiado ✓" funciona como fallback).
