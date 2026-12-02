# Rodada 2: Robôs-Músicos dos `Agent`s — Notas de Exploração (Gemini 4 Neon)

**Escopo:** Avatares de **robôs fofinhos e músicos da orquestra** para os `Agent`s do Regents, mantendo todas as regras do ticket #33 (`Member` × `Agent` num relance, 4 estados vivos, escala `16px`→`72px`, Dark/Light Maestro) e aplicando todos os aprendizados da Rodada 1.

**Regras aplicadas nesta rodada:**
- **Regent (`Member`) vs. Orquestra (`Agent`):** Todo `Member` humano é um **círculo com a batuta 32°** acoplada no canto; nenhum `Agent` é circular.
- **Defesa do sinal de `ApprovalRequest` (Batuta 32° em `--warn-fg`):** Escolhi a **batuta inclinada a 32°** (em vez de fermata) porque ela já é o símbolo proprietário da marca Regents e cria uma ponte semântica imediata entre quem rege (`Member`) e o momento exato em que o robô-músico pausa pedindo a deixa humana. O bug da rodada 1 foi corrigido separando posicionamento (`translate`/`rotate(32)`) e animação CSS (`.svg-baton-cue`) em dois `<g>` aninhados, com verificação de bounding box no navegador.
- **Independência da CLI:** A CLI (`claude`, `codex`, `agy`) aparece exclusivamente em texto ao lado do nome; trocar a CLI não altera 1 pixel do robô.
- **LOD dedicado para `≤ 24px`:** Em `16px`–`24px` (`Mention`, Sidebar, `Task`), toda variante troca para uma arte micro sem cara, com silhueta individual reforçada e um único sinal de estado **dentro** da caixa (incluindo a batuta 32° desenhada no centro em `ApprovalRequest`), mantendo as superfícies densas estáticas.
- **Escopo por `Agent` e tokens CSS:** Semente, peças de kit e upload são armazenados e aplicados **por `Agent`** (com 5 `Agent`s simultâneos na Sidebar), todos os SVGs leem tokens Maestro (`var(--accent)`, `var(--fg-subtle)`, `var(--warn-fg)`, `var(--offline-stroke)` calibrado para Light/Dark), e cliques internos não re-disparam animações de entrada.

## Comparação das Variantes (Fase 5)

| # | Variante | Eixo | Quando vence | Custo |
| --- | --- | --- | --- | --- |
| 1 | **Modulares** | Robô **é** o instrumento · Sintetizador modular por semente | Quando o `Workspace` cria muitos `Agent`s sem querer configurar cada um manualmente, valorizando estética tátil de estúdio (knobs + osciloscópio) e variação automática por semente. | Menos controle curatorial do time sobre a "cara" individual; nomes gerados ao acaso exigem sortear se o time preferir outra combinação de módulos. |
| 2 | **Autômatos** | Robô é **peça mecânica** · Kit montável de caixinha de música | Quando times gostam de montar identidade própria por `Agent` combinando corpo, peça musical de topo e esmalte dentro de um sistema coerente e encantador de relojoaria. | Adiciona 3 escolhas na criação do `Agent` (corpo, topo, cor) e depende de boas combinações para não repetir silhuetas em times grandes. |
| 3 | **Orquestrão** | Robô **segura/veste** o instrumento · Catálogo curado de naipes | Quando o papel do `Agent` (`Trompetista` = Backend, `Afinador` = QA, `Tecladista` = Frontend, `Percussão` = Deploy, `Violinista` = Docs) precisa ser reconhecido antes mesmo de ler o nome, com 6 silhuetas inconfundíveis em `16px`–`24px`. | Catálogo finito de 6 arquétipos — `Workspaces` com mais de 6 `Agent`s vão repetir o instrumento diferenciando apenas pela cor de naipe. |
| 4 | **Pianolas** | Híbrido por `Agent` · Realejo de cartão perfurado + placa custom | Quando equipes precisam suportar **upload de imagem individual** por `Agent` sem jamais quebrar a fronteira visual contra `Member`s humanos, mantendo fallback fofo de cartão perfurado. | Em `≤ 24px` (LOD), a imagem enviada sai de cena para preservar legibilidade, ficando apenas a coroa de tubos + cor + estado da janela. |

## Como cada variante se diferencia das referências (OpenBot, Grok bot, Dots)

### 1. Modulares
- Em vez de uma cabeça quadrada com antena e dois olhos de LED (OpenBot/Grok), o robô é um **mini sintetizador horizontal de rack** com alças laterais, pés de borracha e módulos de topo (cabo patch, alça, 3 teclas ou válvula).
- A expressividade nasce de **pareidolia mecânica real**: dois knobs analógicos giram seus ponteiros conforme o estado vivo, enquanto o visor de osciloscópio desenha a forma de onda como voz.
- Em `≤ 24px`, remove os knobs e mantém o módulo superior único da semente + a forma de onda/sinal de estado dentro da tela, afastando-se totalmente do blob circular do Dots.

### 2. Autômatos
- Troca o robô futurista genérico por uma **caixinha de música de corda** com chave borboleta lateral, corpo facetado (octógono, cúpula, caixa ou baú) e peça musical no topo — uma silhueta que só faz sentido no universo da orquestra do Regents.
- Não há "dois pontos e um sorriso" colados por cima: o olhar vem de **dois carretéis/engrenagens com raios** e a boca é a **fenda do pente metálico** cujos pinos acendem em `--accent` durante o `Run`.
- A chave de corda na lateral direita cria um gancho assimétrico que distingue o `Agent` do círculo do `Member` humano até em `16px`.

### 3. Orquestrão
- Abandona completamente o conceito de "rostinho de chatbot" para colocar **6 instrumentos da orquestra como anatomia facial do robô**: efes (`f`) no Violinista, medidores VU no Tecladista, 3 pistões no Trompetista, grade acústica no Gramofone, ponteiro de afinação no Diapasão e barras no Tímpano.
- Cada `Agent` carrega o instrumento na própria silhueta externa (campana, corneta, baquetas cruzadas, arco em "U", cintura de violoncelo), garantindo reconhecimento imediato entre 5+ `Agent`s lado a lado na Sidebar a `24px`.
- O contraste contra o círculo humano com batuta é 100% estrutural e semântico: quem segura a batuta rege; quem veste o instrumento toca.

### 4. Pianolas
- Em vez de uma moldura genérica em torno de um upload, o robô é um **totem-pianola com coroa de tubos de órgão escalonados no topo e tira de cartão perfurado saindo na base**.
- Quando sem upload, o rosto nasce de **duas fendas de leitura óptica + furos perfurados** que pulsam em sequência durante o `Run`, sem jamais recorrer a olhos de emoji.
- Mesmo quando um `Agent` usa imagem customizada no peito (por `Agent`, sem afetar os outros), a coroa de tubos assimétricos e a tira inferior tornam impossível confundi-lo com um `Member`.

## Como abrir e navegar
- Arquivo: `prototypes/agent-avatars/robos/neon/index.html`
- Teclas do picker: `1`–`4` ou `←` / `→` para alternar variantes · `R` para repetir animações de entrada · `T` para alternar Dark / Light.
