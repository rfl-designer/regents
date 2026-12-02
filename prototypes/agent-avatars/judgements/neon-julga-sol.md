# Veredito — Neon julga Sol (`agent-avatars`)

**Arquivos avaliados:**
- [prototypes/agent-avatars/sol/index.html](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html)
- [prototypes/agent-avatars/sol/NOTES.md](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/NOTES.md)

**Verificação realizada:** protótipo servido localmente e inspecionado em navegador nas 3 variantes (`Cordas`, `Partitura`, `Estante`), em Dark e Light, com testes de clique (`Outra semente`, `Próximo músico`, `Dark / Light`), simulação de upload de imagem (`Estante`), atalhos de teclado (`1`, `ArrowRight`, `R`) e checagem de console (`0` erros/avisos).

---

## Notas por critério (1–5)

1. **Cobertura do brief (os 4 pontos): 3/5** — Cobre formalmente origem, diferenciação, os 4 estados e a régua de tamanhos em Dark/Light, mas a geração por semente em `Cordas` só varia entre 3 cores ([index.html:113-114](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:113)), não explora combinação híbrida nem alternativa de CLI no ícone, e reduz os 4 estados a micro-badges monocromáticos.
2. **Metáfora maestro/orquestra: 4/5** — A disciplina conceitual de reservar a batuta a 32° exclusivamente ao `Member` humano enquanto os `Agent`s são músicos/instrumentos é forte ([NOTES.md:3](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/NOTES.md:3), [index.html:119](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:119)), mas `Estante` com foto vira visualmente um monitor de desktop com pedestal ([index.html:116](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:116)).
3. **Fofura: 3/5** — `Cordas` tem apelo carismático e acolhedor, mas o mesmo rosto estático é colado em todas as variantes e estados ([index.html:117](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:117)), o traço de `Ritmo` em `Partitura` atravessa o olho esquerdo do personagem ([index.html:115](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:115)), e o percussionista de `Estante` perde nitidez.
4. **Diferenciação das referências: 4/5** — `Cordas` (caixa acinturada, braço, cravelhas e ponte) e `Partitura` (folha dobrada com pauta e perninhas) fogem com mérito do clichê do blob com olhos, embora `Estante` recaia numa cabeça-arco genérica dentro de uma moldura estilo monitor.
5. **Agent x Member num relance: 4/5** — O contraste entre círculo com iniciais + batuta (`Member`) e silhueta recortada ilustrada (`Agent`) separa ambos num relance em 32–40px, mas `Member` não é testado em 16–24px lado a lado e seu fundo lavanda `#BCA5CF` ([index.html:2](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:2)) compete com o Agent lilás `#B8ACF1` ([index.html:113](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:113)).
6. **Legibilidade em 16–24px: 2/5** — O badge `.state` de dimensão fixa (`font: 700 10px monospace`, chegando a `20×16px` em `··`) atropela e tampa até 80% do avatar em `20px` e `24px` ([index.html:2](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:2), [index.html:118](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:118)), e a ausência de simplificação (LOD) transforma `Partitura` e `Estante` em borrões em `16px`.
7. **Dark/Light e tokens Maestro: 3/5** — Acerta os fundos e accents de Dark/Light do Maestro, mas diverge nas cores de superfície/borda/raios de [prototypes/brand-direction/index.html](/Users/rafaeloliveira/Projects/regents/prototypes/brand-direction/index.html:135), ignora os tokens semânticos (`--warn-fg`, `--danger`, `--success`) nos estados e não carrega as fontes Maestro (`document.fonts` vazio em runtime).
8. **Craft (motion, reduced-motion, picker verbatim, console, interações reais): 3/5** — O picker segue `PICKER.md` verbatim com atalhos funcionando, `prefers-reduced-motion` presente e console limpo, mas mantém o botão Replay sem nenhuma animação de entrada real ([PICKER.md:132](/Users/rafaeloliveira/Projects/regents/.agents/skills/prototype/PICKER.md:132)), usa estado global (`seed`/`uploaded`) que altera todos os Agents juntos e faz o `<input type="file">` voltar a exibir `"No file chosen"` após o upload ([index.html:177-178](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:177)).
9. **Divergência real entre as variantes: 3/5** — As três variantes divergem no eixo de origem do ícone e na silhueta base, mas compartilham o mesmo template rígido, a mesma paleta de 3 cores, o mesmo rosto, a mesma política de CLI e os mesmos badges de estado ([index.html:112-120](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:112)).

---

## Melhor variante deste membro e por quê

**`Cordas` (`?v=1`)**.

Entre as três direções, `Cordas` é a única que sustenta silhueta reconhecível, carisma e metáfora musical ao mesmo tempo. Mesmo sem LOD, o recorte de instrumento acinturado com braço e cravelhas ainda se lê melhor em `24px` e `32px` do que a folha poluída de `Partitura` ou a moldura-monitor de `Estante`. Conceitualmente, gerar variações determinísticas de instrumentos por ID é também a resposta mais sustentável para workspaces com múltiplos Agents, pois garante identidade imediata sem exigir curadoria manual nem upload.

---

## Os 3 problemas mais graves (e correção sugerida)

1. **Badges de estado em tamanho fixo engolem os avatares de `20px` e `24px` e não têm diferenciação semântica ([index.html:2](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:2), [index.html:118](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:118))**
   - *Evidência*: `.state` tem `font: 700 10px monospace; padding: 1px 3px` e cor única `--accent`. Nos cards de estado (`20px`) e nas tasks (`24px`), o selo `··` mede `20×16px` e praticamente esconde o personagem; além disso, `ApprovalRequest` (`!`), `Run` (`↗`), `Fila` (`··`) e `Device offline` (`×`) usam exatamente o mesmo estilo visual.
   - *Correção sugerida*: Criar tratamento compacto por faixa de tamanho (indicador geométrico/anel mínimo em `<= 24px` e badge legível a partir de `32px`), aplicar os tokens semânticos do Maestro (`--accent` para `Run`, `--fg-subtle` para `Fila`, `--warn-fg` para `ApprovalRequest`, `--danger` + redução de opacidade/saturação do corpo para `Device offline`) e ajustar a expressão facial do músico conforme o estado em tamanhos maiores.

2. **Interações de identidade são superficiais ou mutam todos os Agents globalmente, além de bug visual em `Partitura` ([index.html:110](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:110), [index.html:113-116](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:113), [index.html:177-178](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:177))**
   - *Evidência*: Em `Cordas`, *"Outra semente"* promete *"Outro ID, outro instrumento"*, mas só rotaciona 3 cores no mesmo SVG fixo. Em `Partitura`, não há seletor explícito para `Melodia`, `Ritmo` e `Harmonia`, o clique em *"Próximo músico"* muda todos os Agents da tela ao mesmo tempo, e no glifo de `Ritmo` (`(id+seed)%3===1`, linha 115) o traço diagonal invade e cruza o olho esquerdo (`x=27, y=32`). Em `Estante`, o upload único (`uploaded`) troca a foto de todos os Agents, re-renderiza o `<input>` exibindo `"No file chosen"` e não oferece botão para remover a imagem e voltar ao fallback.
   - *Correção sugerida*: Manter estado individual por Agent; em `Cordas`, variar geometria de fato por semente (silhueta de corpo, cabeça/cravelhas, detalhes e paleta); em `Partitura`, substituir o botão cego por um seletor com os 3 músicos rotulados e reposicionar o glifo de `Ritmo` para a margem livre longe dos olhos; em `Estante`, aplicar o upload apenas ao Agent em foco, exibir o nome do arquivo enviado e incluir ação de remover/restaurar fallback.

3. **Falta de LOD para `16–24px`, ausência de `Member` em tamanhos pequenos e desalinhamento de tokens/fontes Maestro ([index.html:1-2](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:1), [index.html:114-120](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:114))**
   - *Evidência*: O mesmo SVG `64×64` é renderizado em `16px`, onde linhas de pauta/notação (`Partitura`) e o rosto dentro da estante (`Estante`) viram ruído; `Member` só aparece em `28px` e `36px`, nunca provando a separação em `16–24px` (e usa `#BCA5CF`, quase idêntico ao `#B8ACF1` de um Agent); as fontes `Bricolage Grotesque`, `Inter` e `IBM Plex Mono` não são carregadas (`document.fonts` vazio) e superfícies/bordas/raios (`#111822`, `#293746`, `20px`) divergem de `.canvas.v-maestro` (`#0f131a`, `#1e2736`, `12px`/`9px`/`7px`).
   - *Correção sugerida*: Criar uma versão simplificada dos SVGs para `<= 24px` (removendo detalhes finos e reforçando a silhueta), colocar `Member` lado a lado com `Agent` em `16px` e `24px` usando cor neutra fora da paleta dos músicos, alinhar todas as variáveis CSS aos tokens exatos do Maestro e carregar as fontes do sistema de marca.

---

## 1 ideia que vale roubar para a decisão final

**Batuta a 32° como privilégio exclusivo do `Member` humano (Regent), combinada com silhueta recortada não-circular para `Agent`s.**

Amarrar a batuta inclinada da própria marca Regents ao avatar circular do humano ([index.html:119](/Users/rafaeloliveira/Projects/regents/prototypes/agent-avatars/sol/index.html:119)) — e proibir batuta ou círculo fechado nos `Agent`s — resolve `Agent × Member` com clareza imediata e amarra a metáfora maestro/orquestra diretamente à hierarquia real de controle do produto.

---

## Nota geral: **6/10**
