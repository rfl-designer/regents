# Veredito: opus julga `neon`, Rodada 3 (Cabeças)

Arquivos avaliados: `prototypes/agent-avatars/cabecas/neon/index.html` (2833 linhas) e `NOTES.md`.
Método: servi o arquivo por `http`, abri no navegador e passei por Sinal, Paleta e Estúdio em Dark e Light. Testei a sidebar, os botões de estado, o CLI, o seed, as cores do kit, o HITL (Aprovar/Devolver) e o tema (`T`). O console ficou limpo durante todo o teste. Também li o código das partes que não dá para ver na tela (hash, LOD, animações).

## Notas por critério

| # | Critério | Nota | Justificativa |
|---|---|---|---|
| 1 | Cobertura do brief | **4** | Todos os contextos estão presentes: mention 16 px, sidebar com 5 `Agent`s, card de `Task` com revisor `Member`, perfil 96 px, escala 16/24/32/48/96 com `Member` ao lado, matriz dos 4 estados e CLI só em texto (`renderVariantControls`, `renderBenchScaleMarkup`, `renderStatesMatrixMarkup`). Falta apenas o estado persistir entre recargas, o que não foi pedido. |
| 2 | Fidelidade à gramática | **4** | As 6 cabeças são flat e não circulares, e todas têm anel + visor escuro + só olhos, sem boca nem antena (l. 1746–1810, 2015–2023). Mas em ≤ 24 px o `Escudo` (octógono) e o `Prisma` (hexágono) ficam quase redondos, e em `Device offline` o octógono escuro chega perto do círculo do `Member`. |
| 3 | Fofura (vinda dos olhos) | **3** | No Run, as 6 famílias de olhos são simpáticas. Mas em `Na fila`, `ApprovalRequest` e `Offline`, `renderEyesMarkup` troca os olhos de cada `Agent` por formas genéricas iguais para todos (l. 1859–1893). Assim a personalidade some em 3 dos 4 estados. |
| 4 | Diferenciação das referências | **3** | As formas geométricas e a ausência de corpo afastam o resultado de OpenBot, Grok e Dots. Mas o Run repete a tríade cromática da EVE: casca porcelana branca (l. 182–186), visor preto e olhos ciano. Os olhos `Arcos` (^ ^) também são a expressão “feliz” clássica dela. No perfil 96 px do Sinal, a primeira leitura é “EVE quadrada”. |
| 5 | Agent x Member num relance | **4** | No Dark o contraste é imediato: cabeça porcelana clara e angulosa contra o círculo escuro com batuta. No Light, a porcelana (`--shell-0` #eaeff5) e o `--human-bg` (#e2e8f0) ficam quase iguais, e só a silhueta separa os dois. |
| 6 | Legibilidade em 16–24 px (LOD) | **3** | O Sinal lê bem, porque o anel inteiro é o único sinal de estado. O Paleta põe o estado só na cor dos olhos, com ~1,5 px a 16 px, e não dá para separar Run de `Na fila` na mention. O Estúdio põe duas cores no mesmo anel (identidade + arco), que viram ruído em 16 px. O LOD dedicado existe (anel e traço mais grossos, olhos ×1,12; l. 1750, 1855–1857), mas é tímido. |
| 7 | Dark/Light e tokens Maestro | **4** | Os anéis de estado usam `--accent`, `--ring-queued`/`--fg-subtle`, `--warn-fg` e um cinza próprio, sem danger. Os olhos usam tokens próprios (`--eye-run` #38bdf8 no Light ≠ `--accent` #0284c7, l. 267), o que é defensável dentro do visor escuro, mas não é o token Maestro. O problema grave é a colisão da paleta de identidade (critério 10). |
| 8 | Craft | **3** | O picker é verbatim, tem `prefers-reduced-motion`, as transições são ease-out < 300 ms, o console está limpo, não há replay da entrada ao trocar de `Agent`/estado (`syncUI` faz update in place) e o estado é coerente entre sidebar, board, canal e perfil. Mas há bugs reais. (a) Depois de “Aprovar Run” o foco cai no `BODY`, porque `syncUI` recria o `channel-body` com `innerHTML` (l. 2589). Confirmei no navegador. (b) No Estúdio, `.eye-look` sobrescreve `.eye-blink` no mesmo elemento, e o `animationName` computado é só `eyeLook`: a piscada some (l. 382–392, 1896). (c) `.ring-orbit` gira em torno de `32px 32px`, mas o `Casulo` tem `cy = 30.8`, e o arco orbita fora do centro (l. 395 vs 1782). (d) O hover `.eye-hover-lift` perde para a animação de transform. |
| 9 | Divergência real entre as variantes | **3** | A origem da forma (hash, kit, upload) e o significado do anel (estado, identidade, bipartido) divergem com clareza. O terceiro eixo pedido, a expressão de estado nos olhos, é o mesmo `renderEyesMarkup` nas três, e só o Estúdio acrescenta `eyeLook`. Os 5 tons de “porcelana” do Sinal (#e9eff6, #dde7f3, #e0eeec, #e8e5f5, #eef1f5) não se distinguem a olho nu, então a promessa de “identidade por porcelana” fica vazia. |
| 10 | Significado da cor da borda | **3** | No Sinal o significado é claro e útil. No Paleta e no Estúdio, a paleta de identidade colide com os estados: `--id-cyan` é **idêntico** a `--accent` nos dois temas (#22d3ee / #0284c7, l. 162 vs 206 e 235 vs 279), `--id-emerald` é igual a `--success` e menta/cobalto ficam próximos do accent. Um `Agent` ciano no Paleta parece “Run” para sempre. No Estúdio, com ciano, o arco de Run desaparece sobre o anel. Testei no navegador, e o rótulo “sem âmbar” esconde o conflito com o accent. |

## Melhor variante: **Sinal**

É a única em que a borda tem um significado só e inequívoco: o estado vivo, com os tokens Maestro. Em 16–24 px ela entrega exatamente “um único sinal de estado dentro da caixa”. Não precisa de configuração e não tem gêmeos entre os 5 `Agent`s padrão: calculei o FNV-1a e saem 5 formas diferentes (wide, square, tall, trapezoid, chamfer). O ponto fraco é a identidade: com os olhos trocados por formas genéricas fora do Run e a porcelana invisível, a identidade fica só na forma, e com 6 formas os gêmeos são garantidos a partir do 7º `Agent`.

## Os 3 problemas mais graves

1. **Os olhos perdem identidade e fofura fora do Run** (l. 1859–1893). `Na fila`, `ApprovalRequest` e `Offline` desenham olhos genéricos, iguais para todos os `Agent`s. Isso quebra a tese de que “a fofura vem dos olhos” e reduz a identidade à forma.
   **Correção:** manter a família de olhos de cada `Agent` em todos os estados e mudar só a postura: achatar ou desviar o olhar em `Na fila`, aumentar e subir em `ApprovalRequest`, fechar como traço na forma da família em `Offline`, e trocar a cor.
2. **A paleta de identidade colide com os tokens de estado** (l. 205–211, 278–284). `--id-cyan` = `--accent`, `--id-emerald` = `--success`, e menta/cobalto ficam muito próximos. No Paleta, a cor de identidade se lê como estado. No Estúdio, o arco de Run fica invisível.
   **Correção:** tirar ciano e menta, validar uma distância mínima de cor (ΔE) de cada cor de identidade contra `--accent`, `--warn-fg`, `--danger` e `--success` nos dois temas, e bloquear no picker as cores reservadas.
3. **Bugs de craft que o brief cobra explicitamente.** O foco se perde no HITL (l. 2589). A piscada do Estúdio é anulada (l. 382–392 + 1896). O arco orbita fora do centro no `Casulo` (l. 395). O hover conflita com a animação.
   **Correção:** atualizar o `hitl-card` in place, ou guardar `data-action` e devolver o foco depois do `innerHTML`. Pôr `eyeBlink` e `eyeLook` em `<g>` aninhados. Usar `transform-origin: 32px ${geom.cy}px` inline. Pôr o hover num `<g>` externo ao que anima.

## Uma ideia que vale roubar

O **filete âmbar interno do visor** do Paleta no `ApprovalRequest` (l. 1972–1975): um aro fino `--warn-fg` entre o visor e o anel. É um sinal de “preciso de você” que funciona com **qualquer** significado do anel (estado, identidade ou bipartido), não briga com a cor da borda e continua visível em 24 px. Combinado com o anel = estado do Sinal, resolve o `ApprovalRequest` sem precisar de selo externo.

## Nota geral: **6/10**

É um protótipo amplo e bem montado: cobre todos os contextos, o picker é verbatim, o estado é coerente entre as telas e o console está limpo. O Sinal é uma base sólida. Mas a fofura e a identidade, que deviam vir dos olhos, somem em 3 dos 4 estados. A paleta de identidade colide de verdade com `--accent`. E o Run repete a tríade cromática da EVE. Com as 3 correções acima, sobe para 7–8.
