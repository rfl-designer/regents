# Veredito — Opus julga **sol** (#33, avatares de Agent)

Método: li `sol/index.html` (178 linhas) e `sol/NOTES.md` por completo. Comparei o picker com `PICKER.md` (idêntico, só os nomes mudam) e os tokens com `prototypes/brand-direction/index.html`. Renderizei Cordas em Dark, Partitura em Light e Estante em Dark a 1360 px em `html_preview`. O console ficou vazio nas três. Não testei cliques, upload ou teclado num navegador real. Avaliei o comportamento pelo código.

## Notas por critério

| # | Critério | Nota | Justificativa |
|---|---|---|---|
| 1 | Cobertura do brief | 4 | Cobre os quatro pontos: origem (semente / coleção / upload com fallback), Agent x Member, os quatro estados e a régua 16–128 px. A CLI tem só uma resposta ("texto ao lado", l. 120), sem alternativa explorada. |
| 2 | Metáfora maestro/orquestra | 4 | A batuta a 32° é exclusiva do Member e herdada da marca (l. 2 `.human-baton`, l. 119). Cordas (o instrumento é o músico) é forte. A Estante parece um monitor num tripé, não uma estante de partitura. |
| 3 | Fofura | 3 | Cordas é simpático. Na Partitura, a nota musical cobre o rosto (l. 115 x l. 117). A Estante lê como um "padeiro atrás de um monitor". |
| 4 | Diferenciação das referências | 3 | As silhuetas (caixa com braço, folha com pés) fogem do blob. O rosto é o mesmo nas três variantes: dois traços e um sorriso (l. 117). É o "dois olhos genérico" que o brief proíbe. O NOTES diz "expressão nasce na caixa acústica, com ponte e cordas", mas o código não faz isso. |
| 5 | Agent x Member num relance | 4 | Círculo com iniciais e batuta contra silhueta não circular: a regra é clara. Há dois riscos. O lilás do Member (`#BCA5CF`, l. 2) é quase o lilás de agy-design (`#B8ACF1`, l. 113). A Estante com foto enviada vira "retrato humano numa moldura". |
| 6 | Legibilidade em 16–24 px | 3 | Cordas sobrevive a 16 px. Partitura vira um quadrado teal com um ponto. O badge de estado usa `10px` fixo (l. 2 `.state`): em 20–24 px ele ocupa metade do ícone, e "··" (fila) fica ilegível. Em 16 px (mention) não há estado. |
| 7 | Dark/Light e tokens Maestro | 3 | O `--accent` está exato. `--panel`, `--line`, `--ink` e `--muted` são aproximações (`#111822` x `--surface #0f131a`; `#293746` x `--border #1e2736`; `#99AABB` x `--fg-muted #94a3b8`). Os pastéis e a cor do Member estão fixos no código, fora dos tokens. Os estados não usam `--warn-fg`, `--danger` nem `--fg-subtle`: tudo usa o accent. |
| 8 | Craft | 3 | Picker verbatim, `prefers-reduced-motion` correto (l. 2) e console limpo. Mas não há entrada animada, então o botão ↻ não tem o que reproduzir. `aria-label` = "Agent Cordas" para todo Agent (l. 118). Semente e upload são globais (ver problema 1). O `<input type=file>` nativo aparece em inglês e sem estilo. |
| 9 | Divergência real entre variantes | 2 | Só o eixo "origem" muda. Rosto, paleta de 3 cores, sistema de estados, badge, Member e layout são idênticos nas três. Na prática são três skins sobre a mesma decisão. |

## Melhor variante: **Cordas**

É a única em que a metáfora faz o trabalho da identidade: o Agent *é* um instrumento, a silhueta (braço, cravelhas e caixa) se lê a 16 px, e o contraste com o círculo de batuta do Regent é imediato. Ela também é a mais fofa sem cair no blob, porque o braço quebra a forma redonda.

## Os 3 problemas mais graves

1. **A "identidade gerada por ID" não existe, e semente e upload valem para todos.**
   - Em Cordas, só a cor muda, entre 3 valores (`colors[(id+seed)%3]`, l. 113). A forma é igual para todos os IDs, mas o texto promete "caixa, verniz e cravelhas" por ID.
   - `seed++` (l. 177) troca a cor de *todos* os Agents de uma vez. Isso contradiz "Outro ID, outro instrumento". A semente também vaza entre variantes.
   - Na Estante, `uploaded` é uma variável global (l. 116), então a foto enviada no perfil de claude-backend aparece também em codex-review e agy-design.
   - **Correção:** usar o hash do ID do Agent para escolher instrumento (violino / violão / ukulele / harpa / contrabaixo) × verniz × detalhe das cravelhas, e guardar semente e upload por Agent (`Map<agentId, …>`).

2. **O mesmo rosto genérico é colado sobre tudo e colide com o desenho.**
   - O rosto da l. 117 é desenhado por cima da arte nas três variantes.
   - Na Partitura, a nota (`ellipse cx=36 cy=40`, haste em x=39–47) cobre o olho direito e a boca. O Ritmo (x 17–27) encosta no olho esquerdo.
   - Na Estante, o "percussionista" com cabelo dentro de um retângulo lê como pessoa diante de um monitor. Isso enfraquece Agent ≠ Member.
   - **Correção:** criar a expressão a partir do instrumento, como o NOTES promete: os efes do violino como olhos e a ponte como boca. Na Partitura, cabeças de nota como olhos. Na Estante, inclinar a prancha (estante de partitura real, com aba de apoio) e trocar o personagem humanoide por um instrumento de percussão com rosto.

3. **Os estados não escalam e não têm semântica.**
   - O badge usa `font:700 10px monospace` fixo, sempre na cor `--accent` (l. 2).
   - ApprovalRequest, que é a ação mais urgente para o Regent, tem o mesmo peso visual de "fila".
   - Offline não esmaece a identidade. Em 16 px não aparece estado nenhum.
   - No card de Task, o nome do Agent some e no lugar dele aparece o texto "ApprovalRequest" (l. 120).
   - **Correção:** dimensionar o badge por `calc(var(--s) * .4)` e usar cor semântica: `--warn-fg` para ApprovalRequest, `--fg-subtle` com `filter: grayscale` e opacidade para Device offline, accent para Run. Em 16 px, mostrar pelo menos um ponto de ApprovalRequest. No card, manter o nome do Agent e pôr o estado num chip separado.

Problemas menores: `aria-label` com o nome da variante em vez do nome do Agent (l. 118), colisão do lilás Member/agy, botão ↻ sem entrada animada para reproduzir, e `mount()` limpa o `#stage` a cada clique em "Outra semente" (provável salto de scroll em telas pequenas).

## Ideia para roubar na decisão final

**A batuta a 32° é exclusiva do Member humano e é o mesmo traço do logotipo Regents.** O avatar do Regent recebe um pequeno traço accent inclinado, e nenhum Agent recebe esse traço. A regra é barata, funciona a 28 px, liga o avatar à marca e responde a "quem rege e quem toca" sem texto. Combina bem com o princípio de Cordas, em que a silhueta do instrumento *é* o Agent.

## Nota geral: **6/10**

A metáfora é bem amarrada (batuta só para o humano, instrumento como músico), e o picker e o reduced-motion estão corretos. Mas as três variantes divergem num único eixo e repetem o mesmo rosto genérico. A identidade gerada por ID não existe de fato, e os estados não têm hierarquia nem escalam para 16–24 px.
