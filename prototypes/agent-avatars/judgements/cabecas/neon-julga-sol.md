# Veredito — Rodada 3 (Cabeças): `sol`

Avaliado em navegador real (Dark e Light nas 3 variantes, interações de seleção de `Agent`, estado, `CLI`, atalhos de teclado e inspeção de console/DOM) a partir de [index.html](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html) e [NOTES.md](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/NOTES.md).

## Notas por critério (1–5)

1. **Cobertura do brief — 3/5**
   Entrega todos os contextos exigidos (mention 16 px, sidebar de 5 `Agent`s, card de `Task`, perfil, escala 16/24/32/48/96 px, `Member` ao lado, Dark/Light, CLI só em texto e 4 estados sem `danger`), mas falha nas regras de zero gêmeos, visor só com olhos e divergência nos eixos de forma e expressão ocular.

2. **Fidelidade à gramática pedida (cabeça 2D de formas variadas + anel colorido + visor escuro só com olhos) — 2/5**
   Viola diretamente a regra de "visor escuro só com olhos" ao desenhar um glifo `mark` em `y=65–76` ([index.html:109-110](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L109-L110)) que parece uma boca em todos os tamanhos `> 24 px` (contradizendo [NOTES.md:10](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/NOTES.md#L10)), além de o arco de `Dueto` vazar para fora do anel e da própria carcaça ([index.html:110](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L110)).

3. **Fofura (vinda dos olhos) — 2/5**
   Os olhos ([index.html:108](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L108)) são dois retângulos rígidos sem brilho nem expressividade (`Run` e `ApprovalRequest` quase não diferem entre si), o único olho simpático (`Na fila`) comunica alegria em vez de fila, a piscada usa apenas `opacity: .15` em sincronia total entre todos os `Agent`s ([index.html:2](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L2)), e o `mark` inferior suja o rosto.

4. **Diferenciação das referências (agentes chat, OpenBot, Grok bot, Dots) e da personagem da referência — 4/5**
   Evita copiar a cabeça ovóide/corpo da referência ([referencia-eve.png](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/referencia-eve.png)) e foge de blobs, antenas ou orelhas dos mascotes citados com carcaças geométricas flat limpas, embora o resultado fique frio e genérico demais (lembrando câmera/interfone).

5. **Agent x Member num relance — 3/5**
   No Dark mode a cabeça geométrica clara se separa bem do `Member` circular roxo, mas no Light mode a carcaça `#e2e9ee` some contra `--bg: #F4F7FA` fazendo o `Agent` parecer circular em 16–32 px ([index.html:2](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L2), [index.html:110](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L110)), enquanto a batuta a 32° do `Member` cruza por cima da letra `R` ([index.html:2](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L2)).

6. **Legibilidade em 16–24 px (LOD) — 2/5**
   Há LOD dedicado em `size <= 24` com sinal único no visor ([index.html:108](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L108), [index.html:110](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L110)), mas `Na fila` (`M42 46h16v7H42Z`) e `Device offline` (`M40 47h20v6H40Z`) são barras horizontais quase idênticas em dois cinzas muito próximos, os tokens Light (`#a76300`, `#0284C7`) perdem contraste sobre o visor `#101c29`, e o arco de `Dueto` estoura o anel `r=32`.

7. **Dark/Light e tokens Maestro — 3/5**
   O toggle Dark/Light funciona e respeita cinza próprio para offline sem `danger`, porém vários tokens divergem de [brand-direction/index.html](/Users/rafaeloliveira/Projects/regents/prototypes/brand-direction/index.html#L135-L231) (`--fg-subtle` Dark `#92a1b4` vs `#64748b`, `--warn-fg` Light `#a76300` vs `#b45309`, `--panel` e `--line` alterados), as fontes Maestro não são carregadas (cai em fallback do sistema) e o `fill="#e2e9ee"` fixo da carcaça falha no Light.

8. **Craft (motion, reduced-motion, picker verbatim, console, interações reais, estado coerente por Agent, sem gêmeos) — 3/5**
   Console limpo, picker CSS/JS copiado verbatim ([index.html:3-100](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L3-L100), [index.html:113-165](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L113-L165)), `prefers-reduced-motion` atendido, foco preservado sem replay ([index.html:167](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L167)) e estado coerente nas 11 presenças; perde pontos graves pelos trigêmeos de hash (`Luma`, `Nori`, `Íris`), pelo botão `↻` mantido mesmo sem animação de entrada (contrariando [PICKER.md:132](/Users/rafaeloliveira/Projects/regents/.agents/skills/prototype/PICKER.md#L132)), pela ausência de estilo visual para `.state-buttons button[aria-pressed=true]` ([index.html:2](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L2)) e pela falta de `padding-bottom` no `body` (o picker cobre a faixa inferior).

9. **Divergência real entre as variantes — 2/5**
   As 3 variantes compartilham exatamente a mesma origem de forma (hash sobre o mesmo array `shapes`), os mesmos olhos, o mesmo `mark` e o mesmo LOD — diferindo apenas na regra de cor do anel (`v===1` / `v===2`) e num deslocamento `(h+v)%5` ([index.html:106-110](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L106-L110)), o que contradiz as descrições distintas prometidas em [NOTES.md:9-11](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/NOTES.md#L9-L11).

10. **Significado da cor da borda: claro, útil e sem conflito com os estados — 3/5**
    Os 3 modelos de anel (`Linhagem`, `Semáforo`, `Dueto`) são claros no papel, mas na prática a paleta de identidade (`#a8bafa` azul claro e `#f5ae82` pêssego, [index.html:106](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L106)) aproxima-se de `--accent` (Light) e `--warn-fg`, gerando ruído especialmente em `Dueto`.

---

## Melhor variante e por quê

**`Semáforo` (variante 2)** é a melhor *como entregue*.
- Diferente de **`Dueto`**, não sofre do erro geométrico do arco vazando para fora do anel e da carcaça.
- Diferente de **`Linhagem`**, comunica o estado operacional num relance sem depender do `mark` intruso abaixo dos olhos (que precisa ser removido para respeitar o brief).
- Embora perca a cor fixa de identidade — fraqueza agravada artificialmente pelo bug dos trigêmeos na sidebar —, é a única variante cujo anel entrega sinal claro e sem conflito cromático entre duas cores competindo no mesmo traço.

---

## Os 3 problemas mais graves e como corrigir

1. **Trigêmeos por colisão de hash (`Luma`, `Nori` e `Íris`)** — [index.html:102](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L102), [index.html:105-106](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L105-L106), [index.html:110](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L110)
   - *Problema*: `hash('agent-27')`, `hash('agent-31')` e `hash('agent-59')` produzem todos `h % 5 === 4`. Como cor e silhueta usam o mesmo `h % 5`, 3 dos 5 `Agent`s recebem a mesma cabeça e a mesma cor `#a8bafa` em todas as variantes (e 2 das 5 formas nunca aparecem), contradizendo o brief e [NOTES.md:13](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/NOTES.md#L13).
   - *Correção*: Extrair silhueta, cor e variação ocular de bits/salts independentes do hash (ex.: `h % 5`, `(h >>> 3) % 5`, `(h >>> 6) % 4`) e garantir unicidade/permutação sem repetição no elenco de 5 `Agent`s.

2. **Violação de "visor só com olhos" + arco estourado em `Dueto`** — [index.html:109-110](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L109-L110)
   - *Problema*: Acima de 24 px, o `<path d="${mark}">` em `y=65–76` funciona visualmente como boca dentro do visor escuro. Além disso, em `Dueto` (`v===2`), o arco usa raio `A33 33` com `stroke-width="7"` sobre um anel de raio `26..33`, projetando-se 3.5 unidades para fora do círculo e ultrapassando a borda inferior (`y=84`) das cabeças retangulares horizontais (`49 + 33 + 3.5 = 85.5`).
   - *Correção*: Remover completamente `mark` em `> 24 px` e levar a fofura e a expressão de estado para os próprios olhos (geometria, inclinação, pupilas/brilho e piscada por `scaleY` com delays escalonados por `Agent`). Em `Dueto`, desenhar o arco exatamente no raio médio do anel (`r = 29.5` em `> 24 px`, `r = 27.5` em `<= 24 px`, ou mascarado por `clip-path` na coroa do anel) com 2 px de separação entre cor de identidade e cor de estado.

3. **Carcaça invisível no Light mode + LOD ambíguo (`Na fila` vs `Device offline`) e contraste interno fraco** — [index.html:2](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L2), [index.html:110](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L110)
   - *Problema*: A carcaça `fill="#e2e9ee"` sem contorno tem contraste ~1.13:1 sobre `--bg: #F4F7FA`, fazendo a silhueta não-circular desaparecer em 16–32 px no Light mode; no LOD `<= 24 px`, `Na fila` e `Device offline` são ambos traços horizontais cinzas quase indistinguíveis; e os sinais dentro do visor escuro `#101c29` herdam tokens escuros do Light (`#a76300`, `#0284C7`), perdendo legibilidade.
   - *Correção*: Usar variáveis de superfície/borda na carcaça adaptadas ao tema (com `stroke` sutil no Light para manter a silhueta nítida em 16 px); diferenciar geometricamente o LOD `Na fila` (ex.: três pontos ou relógio mínimo) de `Device offline` (traço cortado/apagado); corrigir os tokens Maestro para os valores exatos de [brand-direction/index.html](/Users/rafaeloliveira/Projects/regents/prototypes/brand-direction/index.html#L135-L231) e manter luminância alta nos glifos que vivem *dentro* do visor escuro mesmo no Light mode. (Em paralelo, adicionar estilo de ativo em `.state-buttons button[aria-pressed=true]`, remover o botão `↻` ocioso e dar `padding-bottom: 88px` ao `body`.)

---

## 1 ideia que vale roubar para a decisão final

- **O anel bipartido de `Dueto` (identidade no arco principal + estado no quadrante inferior)** combinado com a técnica de **`refresh()` com preservação de foco sem replay** ([index.html:167](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/sol/index.html#L167)): reservar ~270° do anel para a cor fixa do `Agent` e ~90° inferiores para o token de estado Maestro resolve a tensão central entre reconhecer o `Agent` e ler sua operação sem precisar adicionar badges externos — desde que o arco respeite o raio médio do anel, tenha respiro visual e a paleta de identidade exclua faixas próximas ao ciano e ao âmbar.

---

## Nota geral: **5 / 10**
