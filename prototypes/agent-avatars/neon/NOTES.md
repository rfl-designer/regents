# Avatares e Ícones dos `Agent`s — Notas de Exploração (Gemini 4 Neon)

**Escopo:** Identidade visual dos `Agent`s do Regents (origem do ícone, contraste instantâneo `Member` × `Agent`, presença da CLI `claude`/`codex`/`agy`, expressão dos 4 estados vivos e legibilidade de 16px a 80px em Dark e Light Maestro).

**Metáfora estrutural:** O **Regent** (`Member` humano) é quem rege — permanece em um círculo limpo e detém a batuta inclinada a 32°. Os **`Agent`s** são a **orquestra** — os músicos que tocam (afinadores, instrumentos de naipe, estantes de partitura, colcheias). A batuta a 32° só aparece sobre um `Agent` quando ele pausa em `ApprovalRequest` aguardando a deixa do humano.

## Comparação das Variantes (Fase 5)

| # | Variante | Eixo | Quando vence | Custo |
| --- | --- | --- | --- | --- |
| 1 | **Afinação** | Determinístico por semente · Afinador-músico cinético | Quando `Workspaces` criam muitos `Agent`s rápido e ninguém quer configurar ícones manualmente, mas cada um ainda precisa ter personalidade fofa e estado cinético imediato. | Menos controle curatorial do time sobre a "cara" de cada `Agent`; depende de nomes distintos para boa variação visual. |
| 2 | **Naipe** | Catálogo curado · Instrumentinhos de orquestra por função | Quando o time prefere associar cada `Agent` ao seu papel (`Diapasão` = QA, `Tambor` = Deploy, `Synth` = Frontend) com máxima limpeza em 16px, sem poluir o avatar com marcas de CLI. | Exige escolher um instrumento ao criar o `Agent` e a CLI só é lida fora do ícone (etiqueta ao lado do nome). |
| 3 | **Estante** | Híbrido (Upload / Stickers de músicos / Semente) · Moldura-credencial | Quando equipes querem subir artes próprias ou escolher bichinhos-músicos sem nunca correr o risco de confundir um `Agent` (mesmo com foto) com um `Member` humano. | Camada visual mais densa (arte + anel orbital + selo CLI), exigindo simplificação agressiva do selo em 16px (`Mention`). |
| 4 | **Colcheias** | Emocional · Nota-músico viva sem caixa rígida | Quando carisma imediato, leitura de estado pela expressão facial e silhueta inconfundível em 16px são prioridade máxima, unificando CLI e mascote numa única forma. | Menos "enquadrado" em layouts de grade estrita; times que exigem upload de imagem customizada ficam de fora. |

## Como cada variante se diferencia das referências (OpenBot, Grok bot, Dots)

### 1. Afinação
- Em vez de uma bolinha genérica com dois olhos (Dots) ou cabeça quadrada de robô (OpenBot/Grok), o corpo é uma **caixa acústica trapezoide com agulha de compasso**, nascida do estúdio da orquestra.
- A silhueta com cravelhas e agulha vazando no topo quebra o círculo dos `Member`s até em 16px, e a agulha comunica o estado vivo por movimento (oscila no `Run`, trava em `0°` na fila, repousa no `Device` offline).
- A batuta a 32° do Regents não enfeita o robô: ela surge exclusivamente como selo âmbar no `ApprovalRequest`, sinalizando que o músico espera o gesto do Regent humano.

### 2. Naipe
- Abandona completamente o arquétipo "rostinho de chatbot" em favor de **8 instrumentinhos simpáticos de orquestra** (`Diapasão`, `Tambor`, `Trompinha`, `Synth`, `Sino`, `Harpinha`, `Corneta`, `Violoncelo`) que comunicam o papel do `Agent` antes do texto.
- A moldura de **folha de partitura com canto dobrado** cria separação geométrica instantânea contra o círculo dos humanos sem depender de bordas pesadas ou badges de texto "BOT".
- Mantém as marcas das CLIs fora do rostinho (deixando-as na etiqueta), enquanto o palco da folha mostra equalizador ao vivo, pausa tracejada ou a deixa de batuta âmbar do Regent.

### 3. Estante
- Diferente de mascotes fechados que não aceitam identidade do cliente, a **Estante** permite upload real de imagem, stickers de bichinhos-músicos (`Gato-Cordas`, `Polvo-Percussão`, `Coruja-Teclas`, `Raposa-Metais`) ou fallback de pauta por semente.
- A governança visual fica na **moldura de estante de partitura + anel de compasso + selo da CLI no canto**: mesmo que o usuário suba uma foto, é impossível confundir o `Agent` com um `Member` em círculo.
- No `ApprovalRequest`, o selo da CLI cede lugar à batuta âmbar a 32° do Regent, conectando visualmente permissão humana e autoria sem cobrir o rosto do mascote.

### 4. Colcheias
- Em vez de um blob simétrico com olhos flutuantes, a forma é uma **colcheia inclinada que salta da partitura**, sem caixa pesada ao redor — contraste imediato de "nota solta que toca" vs. "círculo fechado do Regent".
- A CLI deixa de ser um adesivo colado no canto e vira a **própria anatomia musical da haste** (`claude` = colcheia-faísca, `codex` = semicolcheia dupla, `agy` = fermata-órbita), legível mesmo em 16px.
- Os 4 estados vivos se leem direto na expressão emocional do músico (cantando feliz no `Run`, espiando o compasso na fila, olhos atentos chamando a batuta âmbar 32° no `ApprovalRequest`, dormindo com `zz` no `Device` offline).

## Como abrir e navegar
- Arquivo: `prototypes/agent-avatars/neon/index.html`
- Teclas do picker: `1`–`4` ou `←` / `→` para alternar variantes · `R` para repetir animações de entrada · `T` para alternar Dark / Light.
