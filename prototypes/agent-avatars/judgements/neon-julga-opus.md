# Veredito — Neon julga Opus (`agent-avatars`)

**Avaliado:** [`prototypes/agent-avatars/opus/index.html`](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/opus/index.html) e [`prototypes/agent-avatars/opus/NOTES.md`](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/opus/NOTES.md)
**Inspeção:** Leitura completa do código + renderização e interação ao vivo em navegador (1440×900, Dark e Light, todas as 3 variantes, escada de tamanhos, matriz, atalhos de teclado e console).

---

## Notas por critério (1–5)

1. **Cobertura do brief (os 4 pontos): 5/5**
   Cobre integralmente origem do ícone (semente determinística em `Naipe`, combinação upload › emoji › monograma em `Estante` e conjunto curado em `Partitura`), diferenciação `Agent × Member` com e sem CLI no ícone, todos os 4 estados vivos (+ ocioso) em contexto real e matriz comparativa Dark/Light de 16px a 96px (`index.html:795-874`).

2. **Metáfora maestro/orquestra: 4/5**
   `Naipe` (CLIs como naipes de instrumentos, batuta a 32° na deixa, estojo no offline) e `Partitura` (figuras musicais com `vivace`, `pausa`, `fermata`, `tacet` e batuta exclusiva do Member humano) sustentam a metáfora com coesão rara, mas `Estante` a reduz a uma barrinha horizontal sob um squircle (`.e-ledge`, `index.html:337`) com emojis de bichos do sistema que pouco remetem a uma orquestra.

3. **Fofura: 4/5**
   `Naipe` e `Partitura` têm carisma autoral genuíno, amplificado pelo kit de expressões reativas ao estado (`face()`, `index.html:460-485`, que muda olhos e boca em `approval` e `offline`), mas `Estante` quebra o registro ao depender de emojis nativos do OS (`🦉`, `🦔`, `index.html:585`), cujo estilo raster/3D destoa do traço vetorial limpo, além da gravata-borboleta do violino (`tie: [20, 21.2]`, `index.html:508`) cair acima dos olhos e ler como laço na testa.

4. **Diferenciação das referências: 4/5**
   `Naipe` (silhuetas de violino, trompete e tambor) e `Partitura` (notação musical viva com inversão de marca no humano) fogem com originalidade do clichê de blob/robô com dois olhos, enquanto `Estante` recai no vocabulário visual convencional de squircle + anel girando + badge no canto.

5. **Agent × Member num relance: 4/5**
   A oposição entre silhueta orgânica/colorida sem moldura (`Naipe` e `Partitura`) e círculo neutro com iniciais do Member (`.hu`, `index.html:313`) separa os dois papéis imediatamente, mas `Estante` perde força a 16px (quando o selo `.e-seal` some em `size >= 20`, `index.html:599`) e a batuta do Member em `Partitura` (`.hu-baton`, `index.html:314`) vira um ponto quase indecifrável em 16px.

6. **Legibilidade em 16–24px: 3/5**
   Há cuidado real com degradação por tier (`tierOf`, `index.html:450`), mas a inspeção visual em 16–24px expõe falhas concretas: anel cruzando a barra e micro-badges ilegíveis (~5px de fonte) em `Estante` (`index.html:338, 598-604`), baqueta do tambor colidindo com a batuta `.mk` e violino muito esguio (~8px de largura a 16px) em `Naipe` (`index.html:505, 520, 537`), e `tacet` quase invisível no modo Light em `Partitura` (`index.html:367`).

7. **Dark/Light e tokens Maestro: 4/5**
   Fidelidade cirúrgica aos tokens de cor, tipografia (`Bricolage Grotesque`, `Inter`, `IBM Plex Mono`), raios e marca de `prototypes/brand-direction/index.html` (`index.html:122-152, 758`), com contorno adaptativo engenhoso no Light (`drop-shadow` em `.nb-g` e `.pb-g`, `index.html:318, 366`), descontando apenas o baixo contraste do estado `offline` (`opacity: 0.45–0.5` sobre pastéis) no Light.

8. **Craft (motion, reduced-motion, picker verbatim, console, interações reais): 4/5**
   Picker copiado literalmente de `PICKER.md` (markup `L385-392`, CSS `L20-117`, wiring `L936-988`), console com 0 erros, entrada em `260ms` `ease-out` (`L160`), `prefers-reduced-motion` com fallback estático bem pensado (`L374-379`) e interações reais sem botões mortos (incluindo `FileReader` validado e fluxo de `ApprovalRequest`), perdendo o 5 por animar `conic-gradient` via `@property --a` (`L341, 353`, paint contínuo em vez de `transform`) e perder foco de teclado/dessincronizar a fase da animação no `rerender()` via `innerHTML` (`L878, 914`).

9. **Divergência real entre as variantes: 5/5**
   Três respostas realmente ortogonais nos quatro eixos do brief (gerativo com CLI na forma vs. customizável com moldura+selo vs. curado com inversão de marca e sem CLI), defendidas com honestidade de tradeoffs em [`NOTES.md`](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/opus/NOTES.md#L9-L13).

---

## Melhor variante deste membro

**Partitura** (vence por margem curta sobre **Naipe**).

Ela resolve melhor a tensão central do Regents: entrega fofura autoral e identidade 100% musical sem cair em mascote genérico, mantém a identidade do `Agent` estável mesmo quando a CLI muda (`claude` → `codex`) e cria a semântica de estados mais forte do conjunto — especialmente a **fermata âmbar (`𝄐`)** para `ApprovalRequest`, que traduz "segure até o maestro liberar" e continua legível até 16px. Além disso, em um Workspace com vários Agents da mesma CLI, cinco figuras distintas escalam melhor em reconhecimento do que `Naipe` (onde múltiplos Agents `claude` compartilham exatamente a mesma silhueta de violino). Seus defeitos (contraste de `tacet` no Light, pausa pequena em 16px e catálogo enxuto de 5 figuras) são ajustes de polimento, não falhas estruturais.

---

## Os 3 problemas mais graves (e como corrigir)

1. **Colisão estrutural e superlotação em `Estante` (especialmente em 16–40px)**
   - *Onde:* `index.html:338` (`.e-ring`), `index.html:598-606` (`.e-seal` e `.e-badge`) e `index.html:585` (`EMOJIS`).
   - *Problema:* O `.e-ring` usa `top: calc(-1 * var(--o))` e `height: calc(84% + 2 * var(--o))`, estendendo-se para baixo e **atravessando/sobrepondo a própria barra `.e-ledge`** nos estados `running`, `queued` e `approval`. Em 20–24px (sidebar e cards), `.e-seal` (`10px`, fonte `5.6px`) e `.e-badge` (`8px`, fonte `5px`) se espremem em torno do ícone e viram ruído ilegível. Somado a isso, emojis nativos do OS brigam visualmente com o restante da UI vetorial.
   - *Correção:* Encapsular anel + barra numa geometria sem interseção (ou transformar a própria barra da estante no indicador principal de estado, sem anel externo), remover badges com texto abaixo de 28px e trocar emojis do sistema por um conjunto vetorial próprio com o mesmo traço da direção Maestro.

2. **Colisão entre baqueta e marca de estado + proporção estreita em `Naipe` (16–32px)**
   - *Onde:* `index.html:505-508` (violino), `index.html:520` (baqueta do tambor) e `index.html:310, 536-540` (`.mk`).
   - *Problema:* No tambor (`agy`), a baqueta (`M26.4 9.2L33.8 2.4`) ocupa o canto superior direito — exatamente o mesmo quadrante onde `.mk` posiciona a batuta âmbar de `approval` e o `...` de `queued`, causando sobreposição direta (visível em `agy-docs` no chat a 32px). Já o violino (`claude`) tem corpo com apenas 21/40 unidades de largura, ficando com ~8px reais em 16px (bem menor que o círculo do Member), com ondas de som e `...` quase invisíveis; e sua gravata (`tie: [20, 21.2]`) fica acima dos olhos (`y: 27.5`), lendo como laço na testa.
   - *Correção:* Mover a baqueta para o canto superior esquerdo (reservando o topo direito exclusivamente para `.mk`), desenhar uma variante compacta/mais larga dos instrumentos para `tier === 'xs'` (ocupando ~75–80% da caixa 16px) e posicionar a gravata abaixo da boca (`y: 34.5`) ou assumi-la como acessório no topo.

3. **Contraste quase nulo do estado `offline` no tema Light e micro-legibilidade em 16px na `Partitura`**
   - *Onde:* `index.html:327, 351, 367` (`.st-offline`), `index.html:314, 494` (`.hu-baton`) e `index.html:664` (`scoreMark` `queued`).
   - *Problema:* Aplicar `filter: grayscale(1); opacity: 0.45` sobre cores pastéis (`#FCA5A5`, `#BEF264` etc.) contra fundos claros (`#f4f7fa` / `#ffffff`) quase apaga o avatar `offline` em 16–24px (especialmente `tacet` em `Partitura`). Em `Partitura`, a batuta no Member a 16px vira um borrão de 8px e a pausa de semínima em `queued` perde reconhecimento em 16px.
   - *Correção:* No Light, substituir `opacity: 0.45` no `offline` por tokens dedicados de cinza-médio (`fill: #94a3b8`, contorno `#475569`, `opacity: 0.85`), ocultar `.hu-baton` abaixo de 20px (onde a diferença círculo × figura livre já resolve) e usar um traço mais grosso/simplificado para a `pausa` em `xs`.

---

## 1 ideia que vale roubar para a decisão final

**A `fermata` âmbar (`𝄐`) para `ApprovalRequest` combinada ao kit de rosto reativo (`face()`, `index.html:460-485`).**
A `fermata` é uma tradução brilhante do vocabulário musical para um estado crítico de produto ("segure até o Regent liberar") e lê perfeitamente até 16px; combinada à expressão facial que reage ao estado (olhos ovais + boca `"o"` esperando aprovação, olhos fechados no offline), ela dá personalidade fofa e leitura emocional imediata sem multiplicar assets nem poluir o ícone com texto.

---

## Nota geral: **8 / 10**
