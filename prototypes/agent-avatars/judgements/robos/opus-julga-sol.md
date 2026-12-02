# Opus julga Sol — rodada 2 (robôs)

Arquivos avaliados: `prototypes/agent-avatars/robos/sol/index.html` (251 linhas, 2,3 MB por causa das fontes embutidas) e `NOTES.md`.
Método: servi o protótipo com `python3 -m http.server` (127.0.0.1:8791) e abri no navegador de preview. Passei pelas 3 variantes em Dark e Light. Montei uma bancada com zoom 3–4× para ver 16/24/48/64/144 px dos 5 Agents lado a lado com o Member. Testei a seleção de Agent, o kit, o foco e o console. Fechei o servidor e o preview no fim.

## Notas

| # | Critério | Nota | Justificativa |
|---|---|---|---|
| 1 | Cobertura do brief | 4 | Tem tudo: chat, menção, Task, sidebar com 5 Agents, perfil 144 px, os 4 estados, escala 16→96 px, CLI editável, semente, kit e upload por Agent. Mas o chat e a Task 128 contradizem o estado da sidebar (ver problema 1). |
| 2 | Robô-músico | 3 | O Carrilhão (robô que segura um sino) e a Pianola (autômato leitor de cartão com teclas e manivela) sustentam a metáfora. O "Fole" é um sintetizador com analisador: o nome promete acordeão, e a arte mostra uma caixa com tela. |
| 3 | Fofura | 2 | Os robôs não têm rosto por decisão (NOTES §Distância). Sem olhar nem postura, Fole e Pianola parecem objetos: uma caixa com tela e uma registradora/caneca de cartão. Só o Carrilhão, com pernas e um sino grande, tem charme. |
| 4 | Diferenciação das referências | 2 | O Fole a 144 px é um bloco retangular com módulo superior e visor: é o "robô de cabeça quadrada com tela". A viseira do Carrilhão (`M16 25h8` com `stroke-dasharray="2 2"`, linha 230) aparece como **dois LEDs brancos numa faixa escura**, com duas linhas de "boca" (`M13 36h12m-12 5h9`). É a referência OpenBot/Grok que devia ser evitada. |
| 5 | Agent x Member num relance | 4 | O círculo cinza neutro com a batuta a 32° (linha 224) contra uma silhueta angular colorida funciona em todos os tamanhos. A 16 px, o Member é um disco vazio sem iniciais e só a batuta o identifica, mas isso basta. |
| 6 | Legibilidade 16–24 px (LOD) | 3 | Há arte dedicada (`small=size<=24`) e um único selo dentro da caixa. O selo usa `scale(1.6)` e ocupa cerca de 45% do quadro: no Fole, cobre o pé direito e deixa só um retângulo. Os 3 moldes do Fole ficam quase iguais nesse tamanho. O Carrilhão é o único que continua legível a 16 px. |
| 7 | Dark/Light e tokens Maestro | 4 | Usa `--accent`, `--fg-subtle`, `--warn-fg` (#fbbf24 / #b45309) e `--surface` com os valores corretos da direção Maestro, e não usa danger no offline. Perde ponto porque cria `--offline` em vez de usar o token muted, porque define `--radius-lg/md/sm` sem nunca usá-los, e porque ignora `prefers-color-scheme` (sempre abre em Dark). |
| 8 | Craft | 3 | Picker verbatim: comparei com o PICKER.md, só os nomes mudam. Console limpo; entrada de 240 ms com ease-out e `prefers-reduced-motion` funcionam. Problemas: `refresh()` (linha 249) substitui o `#stage` inteiro, então cada clique replaya a entrada `.animate-in` e o carimbo do perfil, e o foco cai no `BODY` (testado). O `<select id="kit">` não tem nome acessível (o `<label>` não tem `for`). Há CSS morto: `.running`/`@keyframes breathe` e `.state`. |
| 9 | Divergência real | 3 | Os três eixos de personalização (gerado, kit, upload) são distintos. As três artes, porém, seguem a mesma gramática: bloco chapado, pés curtos e selo no canto. A variação por semente é mínima: x ±4 no Fole, o y do topo na Pianola, a curva do braço no Carrilhão. |
| 10 | Lições da rodada 1 | 3 | Aplicou: batuta só no humano, Agent nunca circular, CLI em texto, LOD, um selo interno que cresce, âmbar no ApprovalRequest, estado e semente por Agent, 5 Agents na sidebar. Falhou: "cara vinda da anatomia" virou "sem cara" (ou dois LEDs disfarçados no Carrilhão). Com `seeds:[i,i,i]` e `%3`, os Agents 0 e 3 e os Agents 1 e 4 são **idênticos** em todas as variantes, e a sidebar mostra dois pares de gêmeos. |

## Melhor variante: Carrilhão

É a única com silhueta assimétrica que sobrevive a 16 px: um corpo hexagonal e um sino lateral (linha 229). Ela diz "músico" sem texto, e o instrumento fica nas mãos, longe de parecer batuta. O kit por Agent é a personalização mais clara das três. Para virar candidata, precisa trocar a viseira de "dois LEDs" por algo que venha do sino, por exemplo um badalo ou uma fenda de ressonância, e ter mais de 3 kits.

## Os 3 problemas mais graves

1. **O estado se contradiz entre as telas.** O estado da sidebar vem de `states[i%4]`, mas o chat e a Task 128 sempre usam `'Run'` para o Agent selecionado (linha 241). Testado: selecionei `testes-api` (offline na sidebar), e o chat mostrou "Agent · codex · Run em execução", com a Task 128 "Run em execução". Também `codex-review` aparece "Na fila" na sidebar e "ApprovalRequest pendente" na Task 129. **Correção:** guardar `state` no objeto `agent` e ler esse valor em todas as instâncias. Se o Agent estiver offline, não pôr esse Agent na coluna "Em execução".
2. **Gêmeos na sidebar.** `seeds:[i,i,i]` com `%3` (linhas 220 e 226) dá geometria e cor iguais para os Agents 0 e 3 e para os Agents 1 e 4, nas três variantes. A identidade por Agent, que é o ponto central da rodada, falha já com 5 Agents. **Correção:** usar pelo menos 2 eixos independentes por semente (por exemplo molde × cor × acessório, com `hash(id)`), para ter 9 ou mais combinações, e escolher os seeds iniciais sem colisão.
3. **Proximidade das referências e pouca fofura.** O Fole é a caixa de cabeça quadrada com tela, e o Carrilhão tem dois LEDs na viseira. Sem nenhum ponto de olhar, Fole e Pianola não parecem criaturas. **Correção:** dar a cada robô um "olhar" que venha do instrumento: a boca do sino como olho único, os furos do cartão da Pianola formando um olhar que muda com o estado, os foles do Fole (de verdade, sanfonados) que "respiram". Abandonar o retângulo com tela.

Também merecem correção: `refresh()` replaya a entrada e perde o foco a cada interação (renderizar só o que mudou, ou pular `.animate-in` em refresh); o selo de 45% no LOD cobre a silhueta (reduzir para cerca de 35% e ancorar fora dos pés); falta `for="kit"`; há CSS morto.

## Ideia para roubar

**Fermata como glifo do ApprovalRequest**: um arco com ponto em `--warn-fg`, "sustentar até a deixa do Regent". É musical, se lê a 16 px e liga a aprovação humana à metáfora do maestro sem pôr a batuta na mão do Agent. Combina com play (Run), pausa (fila) e cruz (offline) num vocabulário de partitura que serve para qualquer arte de robô que vencer.

## Nota geral: 5/10

O protótipo está bem executado e aplica as regras com disciplina: picker verbatim, tokens corretos, LOD real, upload por Agent que funciona. Mas falha no essencial da rodada. Os robôs têm pouca fofura, dois deles se aproximam das referências proibidas, a sidebar tem gêmeos e o estado se contradiz entre o chat, a Task e a sidebar.
