# Veredito — Neon julga Opus (Rodada 3 · Cabeças)

**Alvo avaliado:** [index.html](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html) e [NOTES.md](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/NOTES.md)
**Verificação em navegador:** testado via HTTP local em 1440×1100 nas 3 variantes (`Farol`, `Aro`, `Casca`), em Dark e Light, com inspeção visual, cálculo de contraste, testes de interação (troca de Agent, estado, CLI, aprovação/rejeição, kit anti-gêmeos, prévia por semente, upload/remoção de casca, replay `R`, teclado no input) e conferência do console (`0` erros).

---

## Notas por critério (1–5)

1. **Cobertura do brief — 5/5**
   Entrega todos os requisitos do ticket #33 e da rodada 3 sem lacunas: 3 variantes sobre os eixos pedidos, `Member` com batuta a 32°, CLI apenas em texto com seletor que prova imutabilidade do desenho, 5 `Agent`s sem gêmeos, estado único sincronizado em sidebar/chat/mention/Board/perfil/bancada, LOD ≤ 24 px, escala 16–96 px e Dark/Light Maestro.

2. **Fidelidade à gramática pedida (cabeça 2D de formas variadas + anel colorido + visor escuro só com olhos) — 4/5**
   O renderizador único `head()` ([index.html:455-472](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L455-L472)) respeita estritamente a anatomia 2D flat sem círculo puro ([index.html:379-387](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L379-L387)) nem adornos extras, mas a leitura do anel quebra no `Aro` em estado ocioso (`--porcelain` funde na cabeça pastel com contraste de 1,03:1 a 1,52:1, [index.html:162](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L162), [index.html:585-586](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L585-L586)) e na `Casca` em 96 px (o anel índigo se mistura ao gradiente índigo do próprio upload, [index.html:527-529](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L527-L529), [index.html:812](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L812)).

3. **Fofura (vinda dos olhos) — 4/5**
   Os 6 estilos de olhos (`grão`, `feijão`, `pílula`, `lua`, `pixel`, `ciclope`, [index.html:391-399](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L391-L399)) aliados aos humores (`scan`, `sleepy`, `up`, `focus`, `side`, `off`, [index.html:401](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L401)) e à piscada dessincronizada dão carisma real sem boca nem adornos, mas a `Casca` desperdiça o repertório travando todos os Agents em `'grão'` ([index.html:619](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L619)) e o `ciclope` lê mais como visor técnico do que "fofinho" em tamanhos pequenos.

4. **Diferenciação das referências (agentes chat, OpenBot, Grok bot, Dots) e da personagem da referência — 5/5**
   Abandona completamente o 3D especular, o formato de ovo e o glow borrado de [referencia-eve.png](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/referencia-eve.png), assim como blobs com boca, antenas, orelhas ou badges externos de status, estabelecendo uma gramática geométrica 2D própria e coerente com o Regents.

5. **Agent × Member num relance — 5/5**
   O contraste entre o círculo humano com iniciais/retrato + batuta a 32° ([index.html:480-498](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L480-L498)) e as cabeças geométricas de visor escuro com olhos é imediato de 16 px a 96 px, inclusive ao lado de `Member` com retrato ilustrado (`Bianca Torres`).

6. **Legibilidade em 16–24 px (LOD) — 3/5**
   Embora o LOD esteja bem estruturado em código (`lod = s <= 24` engrossa o anel e amplia os olhos sem animações, [index.html:456-466](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L456-L466)), na prática só o `Aro` lê estados com clareza em 16–24 px; no `Farol` os olhos de ~2 px quase não distinguem `Ocioso`/`Run`/`Fila`/`Approval` (e somem no Light), e na `Casca` o arco de `Run` (40%) e `Fila` (22%) se confunde com o anel de identidade.

7. **Dark/Light e tokens Maestro — 3/5**
   A casca da interface reproduz com exatidão os tokens, fontes e raios Maestro de [brand-direction/index.html](file:///Users/rafaeloliveira/Projects/regents/prototypes/brand-direction/index.html#L135-L264) e usa offline neutro sem `--danger` ([index.html:122-163](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L122-L163)), mas reutilizar literalmente `--warn-fg` (`#b45309`), `--accent` (`#0284c7`) e `--fg-subtle` (`#64748b`) do modo Light **dentro do visor sempre preto** (`#0c121c`, [index.html:151](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L151), [index.html:567](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L567)) derruba o contraste de `ApprovalRequest` para 3,74:1 em pontos minúsculos e de `offline` (`--off-eye` sobre `--off-visor`, [index.html:152](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L152)) para 2,79:1.

8. **Craft (motion, reduced-motion, picker verbatim, console, interações reais, estado coerente, sem gêmeos) — 4/5**
   O picker está 100% verbatim de [PICKER.md](file:///Users/rafaeloliveira/Projects/regents/.claude/skills/prototype/PICKER.md) ([index.html:20-117](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L20-L117), [index.html:327-334](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L327-L334), [index.html:822-875](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L822-L875)), o console fica limpo, o foco é preservado sem replay de entrada e as interações são reais (incluindo upload com extração de matiz), mas `refresh()` ([index.html:659-662](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L659-L662)) reescreve o `innerHTML` de todos os slots da tela a cada tecla/clique (reiniciando animações dos outros Agents) e `detail = s >= 40` na `Casca` ([index.html:608](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L608)) esconde o upload já em 32 px no chat, divergindo do copy "≤ 24 px" ([index.html:604](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L604)).

9. **Divergência real entre as variantes — 4/5**
   Os eixos conceituais e interativos divergem de verdade (semente × kit × upload; anel de identidade × estado × híbrido; olhos de estado × personalidade × humor), porém o uso da mesma geometria exata e do mesmo `GEN` de formas/cores em `Farol` e `Casca` deixa as variantes 1 e 3 visualmente próximas demais quando não há imagem enviada.

10. **Significado da cor da borda: claro, útil e sem conflito com os estados — 3/5**
    No `Aro` o significado do anel é cristalino e sem nenhum conflito (100% estado vivo), mas no `Farol` o anel de identidade continua vibrante mesmo no estado `offline` (ex.: `claude-infra` com anel lima neon sobre visor apagado, [index.html:564-565](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L564-L565)) e na `Casca` misturar identidade e arco de estado na mesma pista gera colisões cromáticas diretas (menta `#34d399` × ciano `--accent` `#22d3ee` no `claude-backend` em Dark; índigo `#4f46e5` × azul `#0284c7` em Light, [index.html:617-618](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L617-L618)).

---

## Melhor variante e por quê

**Aro (Variante 2).**
É a única variante cuja arquitetura visual sobrevive ao uso real do Regents em 16 px (mention/colunas) e 24 px (sidebar/cards) nos dois temas. Ao reservar o anel inteiro para o estado vivo com os tokens Maestro (`--accent`, `--fg-subtle`, `--warn-fg`, `--off-ring`) e mover a identidade do Agent para forma geométrica + cor da cabeça + olhos, ela elimina qualquer conflito entre "quem é o Agent" e "o que ele está fazendo agora". Também é a única que trata `offline` de forma coerente no conjunto inteiro (cabeça, anel e olhos apagam juntos, [index.html:585-590](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L585-L590)) e permite que o usuário "adote" e personalize o Agent sem perder a gramática de robô.

---

## Os 3 problemas mais graves (e como corrigir)

1. **Contraste quebrado nos olhos do `Farol` em modo Light (e no `offline` Light)**
   - **Problema:** Em [index.html:567](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L567), o `Farol` pinta os olhos dentro de um visor quase preto (`--visor: #0c121c`) usando os tokens de texto do tema Light (`--warn-fg: #b45309`, `--accent: #0284c7`, `--fg-subtle: #64748b`). O resultado — que o próprio [NOTES.md:35](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/NOTES.md#L35) admite estar no limite — faz o estado mais urgente (`ApprovalRequest`, 3,74:1) quase desaparecer em 16–24 px no Light; além disso, `--off-eye` (`#a1a1aa`) sobre `--off-visor` (`#57575f`, [index.html:152](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L152)) fica em 2,79:1.
   - **Correção:** Separar tokens de **emissão dentro do visor escuro** (ex.: `--visor-accent: #22d3ee`, `--visor-warn: #fbbf24`, `--visor-queued: #94a3b8`, constantes nos dois temas porque o fundo do visor é sempre escuro) dos tokens de texto sobre superfície clara, e escurecer `--off-visor` Light (ex.: `#3f3f46`) ou clarear `--off-eye` Light (ex.: `#d4d4d8`) para ultrapassar 4,5:1.

2. **Anel sumindo contra a própria cabeça (`Aro` ocioso e `Casca` com upload) e colidindo com estados (`Casca` e `Farol` offline)**
   - **Problema:** No `Aro`, o anel ocioso (`--porcelain`) sobre cabeças pastéis (`--pa0`..`--pa5`, [index.html:162](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L162), [index.html:586](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L586)) cai para 1,03:1–1,52:1, dissolvendo a camada do anel. Na `Casca`, escolher a cor de anel *mais próxima* da imagem enviada ([index.html:527-529](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L527-L529)) camufla o anel em 96 px, e sobrepor um arco `--accent` (`#22d3ee`) num anel de identidade menta (`#34d399`) ou índigo (`#4f46e5`) torna o estado ilegível em ≤ 24 px. No `Farol`, o anel neon continua aceso em `offline` ([index.html:564](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L564)).
   - **Correção:** No `Aro`, usar no estado ocioso um anel de contraste controlado (ex.: `--border-strong` ou tom escuro/neutro sutil com hairline interno/externo) ou saturação média nas cabeças para que o anel sempre leia como anel. Na `Casca`, adicionar um filete separador (`--visor` ou `--surface`) entre a casca e o anel, escolher uma cor contrastante (ou isolar o arco com folga escura nas extremidades) e tirar matizes adjacentes a `--accent` (`menta` e `índigo`) da paleta de anel se houver arco `--accent`. No `Farol`, dessaturar o anel para `--off-ring` quando `st === 'offline'`.

3. **Re-renderização global destrutiva em `refresh()` e corte inconsistente de LOD na `Casca`**
   - **Problema:** `refresh()` ([index.html:659-662](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L659-L662)) substitui o `innerHTML` de **todos** os `[data-slot]` da página em qualquer interação — inclusive a cada caractere digitado no `<input data-input="preview">` ([index.html:801-803](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L801-L803)) — resetando as animações `.blink`, `.scan` e `.spin` de todos os Agents não afetados. Em paralelo, na `Casca`, `detail = s >= 40` ([index.html:608](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L608)) omite o upload já em 32 px (mensagens do chat), contradizendo o texto "Sinal ≤ 24 px: a casca vira a cor média da imagem" ([index.html:604](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L604)), e `app.msg.kit` no `Aro` não estiliza o bloqueio de gêmeo como aviso (`.err`, [index.html:598](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L598)).
   - **Correção:** Escopar slots por chave/escopo (`refresh('preview')`, `refresh(agentId)`) para atualizar somente os nós ligados ao Agent ou controle alterado, preservando o ritmo orgânico dos demais avatares; alinhar o corte da `Casca` para `detail = !lod` (`s > 24`) para que a casca apareça no chat de 32 px; e aplicar a classe `.err` ao aviso de gêmeo do `Aro`.

---

## 1 ideia que vale roubar para a decisão final

**Os olhos expressando humor/gesto por estado sem mudar de cor** (`MOOD` na variante `Casca`, [index.html:401](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L401), [index.html:621](file:///Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/cabecas/opus/index.html#L621): foco semicerrado no `Run`, olhar de lado na `Fila`, olhos grandes para cima no `ApprovalRequest`, fechados no `Offline`). Trazida para cima do modelo de anel de estado do `Aro`, essa ideia entrega personalidade e fofura viva a partir de 32 px sem nunca criar conflito cromático nem quebrar o contraste no tema Light.

---

## Nota geral

**8/10**
