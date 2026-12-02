# Onboarding de primeiro uso — Opus (ticket #26)

Arquivo: `index.html`, autocontido. Só as fontes vêm do Google Fonts. Abra o arquivo direto no navegador.

- **Picker** (verbatim de `PICKER.md`, no topo porque o composer e o rodapé do wizard ocupam o centro de baixo): `1`/`2`/`3` ou `←`/`→` trocam a variante, e `R` remonta a variante. `?v=N` abre uma variante direto.
- **Barra do harness** (fora do protótipo): Dark/Light, Desktop/Celular, menu **Desvios** e **↺ Reiniciar jornada**.
- **Mobile**: clique em **Celular**. A variante abre numa moldura de 390 px. O layout usa *container queries* na `.app`, então a moldura e um celular real dão o mesmo resultado. Em largura real ≤ 760 px, a barra do harness desce para baixo do picker.
- **Estado compartilhado**: as 3 variantes leem o mesmo estado de domínio (conta, Devices, DeviceGrant, Agent, Invitation, Run). Cada variante só tem o seu próprio estado de UI. Troque de variante no meio da jornada para ver a mesma etapa nas 3 formas. Para percorrer uma variante do zero, use **Reiniciar jornada**.

## Variantes

| # | Variante | Eixo | Quando é a escolha certa | Custo |
| --- | --- | --- | --- | --- |
| 1 | **Prelúdio** | Wizard linear em tela cheia, **antes** do shell. Etapas pulam com "Pular por agora". No shell, cada etapa pulada volta como estado vazio no lugar onde faz falta, e o botão reabre só aquela parte do guia (um overlay com a cadeia de dependências: Device → DeviceGrant → Agent). | O Owner instala e configura numa sentada só, e quer um caminho sem decisões de navegação. O próprio wizard explica o modelo Device → DeviceGrant → Agent, uma ideia por tela. | O shell só aparece no fim: quem quer "ver o produto" primeiro espera 6 telas. Depois do wizard, não há uma visão única do que falta: as pendências ficam espalhadas pelos estados vazios. |
| 2 | **Partitura** | Checklist progressiva **dentro** do shell Bússola, em "Atenção imediata", abaixo das ApprovalRequests. Cada item abre um drawer (bottom sheet no celular). "Deixar para depois" mantém o item na lista, marcado em âmbar. O #geral vazio mostra o caminho até o primeiro Run e abre a próxima etapa. | O produto deve ensinar o shell desde o minuto 1. A triagem é a casa do que pede ação, e um setup pendente é uma pendência. No celular, que abre em Triagem, a checklist é a primeira coisa na tela. | A checklist disputa a sidebar com a triagem real. Ela fica até o fim e só some com "Ocultar o guia" depois de 7/7. O drawer de 420 px aperta formulários longos (o Agent rola bastante). |
| 3 | **Ensaio** | Guia conversacional **dentro** de #geral. O sistema ("Regents · guia de setup · só você vê") posta uma etapa por vez com um card interativo. Uma etapa feita vira recibo de uma linha. "Pular, faço depois" deixa um recibo âmbar com "Retomar". Uma faixa fixa mostra o progresso. O primeiro Run acontece logo abaixo, no mesmo fio. | O "momento aha" é a @menção. O setup ensina o gesto principal do produto (conversar num Channel) enquanto configura. O histórico do setup fica legível no próprio fio. | Mistura configuração e conversa no mesmo lugar. Os cards são efêmeros ("só você vê") para não vazar caminhos de Device para os Members, e isso é mais uma regra para implementar. Um formulário longo dentro de um fio de chat cansa no celular. Retomar uma etapa antiga obriga a rolar para cima. |

## Decisões comuns (valem para as 3)

### Ordem das etapas
1. **Conta e Workspace** (URL de setup). Única etapa obrigatória e sem volta.
2. **Aprovar regents-vps**: a VPS já está pré-pareada pelo instalador. O daemon conecta (simulado, ~2 s), e a tela mostra o código do terminal do instalador para conferir.
3. **Parear outro Device**: `curl …/device/install.sh | sh` → o instalador recusa `~` e aceita `~/code` → `regents-device pair <url>` → o código entra no navegador → a tela confere e mostra os detalhes → aprovar.
4. **DeviceGrant**: Device, pastas dentro do DeviceRoot (a validação recusa caminhos de fora, como `/etc`), teto de AutonomyLevel (padrão `Edits allowed`), trava "só eu decido" (ligada) e Budget opcional (janela e teto).
5. **Agent**: nome → `@handle`, kit Aro (forma × cor × olhos, a semente vem do id, há "Sortear" e o kit recusa gêmeos de forma + cor), raiz fixa do DeviceGrant, CLI do inventário, AutonomyLevel limitado pelo teto, AgentSecrets só de escrita (nomes reservados recusados), "Convidar para #geral" marcado.
6. **Convidar um Member**: papel `Member`/`Admin`, link de uso único, Copiar, Revogar, estado pendente → aceita.
7. **Primeiro Run**: a @menção no #geral, com streaming.

A Invitation fica **antes** do Run de propósito: o aceite depende de outra pessoa abrir o link. Se o link sai antes do Run, a pessoa aceita enquanto o Owner faz o primeiro Run (a simulação aceita em ~7 s). Mesmo assim, a etapa 6 nunca bloqueia a 7.

### O que pode ficar para depois
- **Obrigatória**: só a etapa 1.
- **Opcionais**: 2 e 3, mas o DeviceGrant precisa de **um** Device aprovado (o da VPS ou o outro). 4 e 5 são opcionais para entrar no Workspace, mas sem elas não há Run. 6 é sempre opcional.
- Uma etapa com dependência pulada fica **bloqueada**. Ela mostra o motivo e os botões que resolvem ("Aprovar regents-vps" / "Parear outro Device"), sem beco sem saída.
- O primeiro Run não tem botão "pular": ele é o fim natural. Sem Agent, a etapa diz o que falta.

### Estados vazios do shell Bússola
- **Atenção imediata**: "Sem ApprovalRequests pendentes." Na Partitura, a checklist mora logo abaixo.
- **Agents**: "Nenhum Agent." O botão depende da variante: overlay do guia (Prelúdio), drawer da etapa (Partitura) ou "Continuar o guia em #geral" (Ensaio).
- **Devices**: "regents-vps aguarda aprovação" (enquanto o daemon espera) e "Parear outro Device".
- **Members**: "Só você aqui." e "Convidar um Member". Uma Invitation pendente aparece como linha âmbar.
- **#geral**: no Prelúdio, "#geral está vazio" com "Criar o primeiro Agent". Na Partitura, o card "Caminho até o primeiro Run". No Ensaio, o próprio guia. Com Agent e sem Run, uma linha acima do composer oferece "Usar a sugestão".
- **Board / Routines / Budget / Wiki**: só texto, sem botão morto. O Board explica que é opcional e por Channel. Budget mostra o teto do DeviceGrant quando existe. No celular, Wiki fica em "Ops e Wiki".

### Simulações e desvios
- **Timers**: o daemon da VPS conecta (2,2 s); o terminal do `pair` escreve linha a linha e mostra o código; o inventário de CLIs chega ~1,5 s depois da aprovação; a Invitation é aceita por "Bruna Reis" (~7 s); o Run faz streaming de pensamento → `Read` → `Read` → ApprovalRequest de `cargo test -q` → saída → texto.
- **Token de setup expirado**: Desvios → "Abrir um link de setup expirado". A tela manda rodar `regents setup-link` no host.
- **Código de pareamento expirado**: Desvios → "Expirar o código", ou espere 10 min. A tela pede o `pair` de novo.
- **Código errado**: digite qualquer coisa: "Este código não confere…".
- **Device offline**: Desvios → "Derrubar macbook-pro-m4" (ou regents-vps). A criação do Agent fica bloqueada (o inventário não é confiável), e a tela mostra o comando para reiniciar o daemon. Um Run mencionado fica "Na fila" até o Device voltar. Um Run em curso para e retoma (o daemon guarda os eventos).
- **CLI sem login**: no macbook, o `codex` vem sem login e o `agy` não está instalado. Na VPS, nenhuma CLI tem login. Escolha a CLI → "Bloqueado…" com o comando → "Pronto, verificar de novo" simula o novo inventário.
- **Agent fora do Channel**: desmarque "Convidar para #geral". A menção responde com "Convidar Atlas para #geral".
- **ApprovalRequest**: Aprovar, Aprovar até o fim do Run, ou Rejeitar com motivo (o Run continua com a negação). Com `Autonomous` (só se o teto do DeviceGrant permitir), não há pedido.

### Craft
- **Sem re-render total**: um *morph* de DOM (≈40 linhas) aplica só a diferença. O foco e o cursor sobrevivem a cada tique do streaming e a cada letra digitada. Isso atende à correção 1 do #18.
- **@menção**: a escolha troca o token `@…` em curso e põe o cursor no fim (correção 5). Enter escolhe a primeira sugestão.
- **Mobile**: todos os botões visíveis têm altura ≥ 44 px (medido no Chromium, lista vazia). O app abre em Triagem na Partitura (como a Bússola). Depois do wizard (Prelúdio), o app vai para #geral, porque o próximo gesto é a menção. O Ensaio abre em #geral porque o guia mora lá.
- **Movimento**: entradas de 220 ms com `cubic-bezier(.23,1,.32,1)`; drawer de 280 ms e sheet de 300 ms; a troca de variante é instantânea. `prefers-reduced-motion` desliga entradas, anel girando, piscar e caret.

## Verificado
Os testes rodaram no Chromium headless (Playwright), com um script que percorre as jornadas:
- **Prelúdio**: caminho feliz completo (setup → VPS → pair com código errado e depois certo → DeviceGrant recusa `/etc` e aceita `~/code/site` → Agent → Invitation aceita → Run com aprovação → "Run concluído"). Depois: pular tudo → estados vazios → overlay "Criar o primeiro Agent" começa no Device.
- **Partitura**: VPS para depois → código expirado → pair de novo → DeviceGrant → `codex` sem login → verificar de novo → Device offline bloqueia "Criar" → AgentSecret `PATH` recusado → `SENTRY_DSN` aceito → `@lu` + Enter vira `@lucia-revisora ` com o foco no composer → Run com "Aprovar até o fim do Run".
- **Ensaio**: pular VPS → pair → DeviceGrant → Agent → pular Invitation → "Usar a sugestão" → Run com rejeição e motivo → "Retomar" na faixa.
- **Token expirado** → "Simular: abrir o link novo".
- **Desktop e Celular, Dark e Light**: screenshots de cada variante. Console sem erros nem avisos em toda a execução.

## Não verificado
- `prefers-reduced-motion` foi conferido só no CSS. O teste não emulou essa preferência.
- Só Chromium. Safari e Firefox não foram testados (*container queries* e `:focus-visible` são recentes, mas suportados).
- Leitores de tela: há `aria-label`, `aria-pressed`, `aria-current` e foco no título de cada etapa ou drawer, mas não houve teste com VoiceOver.
- Os comandos do `agy` (Antigravity) são genéricos ("instale o Antigravity CLI", "rode `agy` e entre com a sua conta"): não conferi o instalador nem o login reais. O `launchctl kickstart … dev.regents.device` supõe um label de launchd que ainda não existe.
- A tela de aceite da Invitation (com "Vincular meu login Tailscale" marcado quando o header chega) não aparece: a jornada é a do Owner, e o aceite só é simulado.
- A semente do kit evita gêmeos só contra Agents existentes. Na jornada, o primeiro Agent nunca encontra conflito.
