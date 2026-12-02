# Veredito — Opus julga **neon** (`prototypes/agent-avatars/neon/`)

**Método.** Abri o `index.html` num navegador (servidor local, 1280–1800px). Passei pelas 4 variantes em Dark e Light. Montei uma galeria ampliada dentro da página: 4 variantes × 4 estados × 3 CLIs × 16/20/24/72/110px, os 8 instrumentos do Naipe, os 4 stickers e 8 sementes. Testei as interações: digitar a semente (o foco continua no campo), "Sortear semente", trocar CLI/estado, os modos Upload/Semente da Estante, Aprovar/Recusar do `ApprovalRequest`, mover `Task` e inspecionar `Agent` pela sidebar. Também testei as teclas `1–4`, `←/→`, `R`, `T` e `?v=`. O console ficou limpo (0 erros). Comparei o CSS do picker com `PICKER.md`: é idêntico (a única diferença é a indentação).

## Notas por critério

| # | Critério | Nota | Justificativa |
|---|---|---|---|
| 1 | Cobertura do brief | **4** | Cobre os 4 pontos: três origens (semente, catálogo, upload/sticker/semente), três estratégias de CLI (agulha + emblema, fora do ícone, selo de canto, anatomia da haste), os 4 estados e uma escala de 16 a 56/80px em contexto real (mention, sidebar, message, card de `Task`). Mas o estado `ApprovalRequest` está quebrado (veja o problema 1). |
| 2 | Metáfora maestro/orquestra | **4** | É conceitualmente forte: o `Member` é "quem rege" (um círculo limpo), o `Agent` é "quem toca", o instrumento representa o papel (Naipe) e a batuta 32° fica reservada ao gesto humano no `ApprovalRequest`. Afinação é o ponto fraco: na prática é uma cabeça de robô com orelhas e antena, e a "agulha de metrônomo" parece uma antena. |
| 3 | Fofura | **3** | Colcheias e os stickers da Estante são fofos. Afinação na fila parece um capuz escuro com dois pontos brancos, o que fica mais sinistro do que fofo. Naipe é iconográfico e frio abaixo de 24px. |
| 4 | Diferenciação das referências | **2** | As 4 variantes usam a mesma cara: dois olhos de ponto e um sorriso. Colcheias é uma bolinha redonda com dois olhos e uma haste, exatamente o arquétipo que o brief proíbe. Afinação é uma cabeça de robô com orelhas/antena, o mesmo território de OpenBot e Grok. Os stickers (gato, polvo, coruja, raposa) são mascotes genéricos, e o "músico" quase não aparece. Só o Naipe escapa. |
| 5 | Agent × Member num relance | **4** | Nenhum `Agent` é um círculo: Afinação usa um trapézio, Naipe uma folha com canto dobrado e Estante um squircle com anel. A exceção é Colcheias, porque a cabeça é uma elipse quase circular e a partir de 32px ganha um halo circular (`staffHalo`, linha 2678). Nesse caso, só a haste separa o `Agent` do `Member`. |
| 6 | Legibilidade 16–24px | **3** | As silhuetas e os estados por cor funcionam (âmbar, tracejado e cinza). Mas a identidade some. No Naipe a 20px, os 8 instrumentos viram todos o mesmo "documento com cara". Na Afinação, as orelhas da semente são omitidas em `isMicro` (linha 2132), então a 16px dois `Agent`s só diferem pela cor. A batuta não aparece em nenhum tamanho. |
| 7 | Dark/Light e tokens Maestro | **4** | Os tokens vêm fiéis do `brand-direction` (`#0a0d12`, `#22d3ee`, `#0284c7`, `#fbbf24`/`#b45309`) e os dois temas funcionam em todas as variantes. Há três ressalvas: os SVGs duplicam as cores em hex dentro de `themeColors()` em vez de ler os tokens, o tema não segue `prefers-color-scheme` e o âmbar do Light pulsando em opacidade fica pálido. |
| 8 | Craft | **3** | Pontos a favor: picker verbatim, console limpo, entradas com `ease-out` em 200–220ms, bloco de `prefers-reduced-motion` completo e interações reais (upload com `FileReader`, HITL que muda o estado do `@agy-ui` na sidebar e no board). Pontos contra: (a) o bug da batuta; (b) cada clique num chip, estado ou cor chama `renderInPlace()`, que recria o `stage` inteiro e roda de novo o `enterUp` de todas as seções. A página inteira "pula" a cada micro-interação, o que viola a regra de frequência; (c) conteúdo morto: o `needleGroup` de `queued` é um template vazio (linha ~2158), e o comentário "VARIANT 3: ESTANTE" fica acima de `renderColcheiaAvatar` (linha ~2632). |
| 9 | Divergência real entre variantes | **4** | Forma e origem divergem de verdade (semente, catálogo, híbrido com upload, forma emocional). Mas a gramática de estado é a mesma nas 4: recolorir para âmbar com badge no canto, borda tracejada para a fila e cinza para offline. O eixo "como o estado vive no avatar" não foi explorado. |

## Melhor variante: **Naipe**

É a única que foge de verdade do "bichinho de chat". O instrumento representa o papel (`Diapasão` = QA, `Tambor` = Deploy, `Synth` = Frontend), o que dá informação de produto e não só decoração. A folha de partitura com canto dobrado é uma silhueta musical, não circular, e continua clara a 16px. Manter a CLI fora do ícone mantém o avatar limpo nos tamanhos pequenos. Ela perde em fofura e em identidade abaixo de 24px, mas é a direção que tem mais chance de sobreviver em produção.

## Os 3 problemas mais graves

1. **A batuta 32° (o centro da metáfora) não aparece em nenhuma variante.** Em `renderRegentBatonBadge` (linha 1816), o `<g>` recebe ao mesmo tempo `transform="translate(cx cy) rotate(32) scale(1.18)"` e `class="svg-baton-cue"`. O keyframe `batonBeckon` (linhas 490–494) aplica `transform: rotate()` em CSS, e esse valor substitui o atributo SVG. Medição no navegador: num avatar de 52px o badge está em (35,35), mas a batuta está em (−1,−5), cortada no canto superior esquerdo. O usuário vê só um círculo âmbar vazio e um risco preto solto no canto. A batuta só aparece corretamente com `prefers-reduced-motion`. **Correção:** separar os dois em grupos aninhados: `<g transform="translate(...) rotate(32) scale(1.18)"><g class="svg-baton-cue">…</g></g>`, com `transform-box: fill-box` só no grupo interno.

2. **As caras convergem para o arquétipo proibido.** As 4 variantes usam dois olhos de ponto e um sorriso. Colcheias é uma bolinha com olhos, e Afinação é uma cabeça de robô com orelhas. **Correção:** a cara deve sair do próprio instrumento. Por exemplo, os efes do violino viram os olhos e a campana da trompa vira a boca. Na Colcheia, tirar a cara da cabeça da nota e passar a emoção para a postura da haste e da bandeirola. Abaixo de 24px, retirar a cara e deixar a silhueta carregar a personalidade.

3. **A identidade individual some de 16 a 24px.** No Naipe, o instrumento fica ilegível a 20px. Na Afinação, as orelhas da semente são omitidas em `isMicro`, então só a cor separa os `Agent`s. Em Colcheias e na Afinação, a CLI a 16px depende só de matiz. **Correção:** criar uma arte micro dedicada para ≤24px: uma silhueta de instrumento em um traço, sem dobra de folha e sem cara, com um entalhe de 2px na cor da CLI. Testar com 4 `Agent`s lado a lado na sidebar, não um por vez.

Problema extra de craft: trocar `renderInPlace()` por uma atualização localizada (o padrão `updateLabLiveSlots` já existe e funciona para a semente) ou remover `.anim-enter` nas re-renderizações que não são troca de variante.

## Uma ideia para usar na decisão final

**A batuta 32° como gesto exclusivo do humano: ela só aparece sobre um `Agent` quando ele espera o Regent.** É uma regra semântica e não um enfeite. A marca do produto vira o sinal visual de "sua vez, maestro", amarra o `ApprovalRequest` à identidade da marca e não precisa de texto. O bug acima é de implementação, não da ideia. Fica em segundo lugar a CLI como anatomia da nota da Colcheias (colcheia, semicolcheia, fermata).

## Nota geral: **6/10**

O conceito é bem pensado e o protótipo está completo, com um contexto real ótimo (channel, approval e board vivos). Mas o sinal central da metáfora não aparece na tela, e 3 das 4 variantes caem no "mascote com dois olhos" que o brief pedia para evitar.

---
*Não verifiquei: layout em largura de celular (há media queries, mas não testei) nem desempenho com muitos avatares animados ao mesmo tempo.*
