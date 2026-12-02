# Veredito · Opus julga Sol · Rodada 3 (cabeças)

Objeto: `prototypes/agent-avatars/cabecas/sol/index.html` (169 linhas) e `NOTES.md`.
Método: render no Chrome headless (Playwright), 3 variantes × Dark/Light, comparação dos 5 `Agent`s em 48/24/16 px, cliques reais em `Agent`, estado e CLI, captura de console. Cálculo do hash dos 5 ids com a mesma função da linha 105.

## Notas por critério

| # | Critério | Nota | Justificativa |
|---|---|---|---|
| 1 | Cobertura do brief | 4 | Há todos os contextos (mention 16 px, sidebar com 5, card de `Task`, perfil 150 px, escala 16/24/32/48/96, `Member` ao lado), 4 estados e CLI só em texto (linha 111); falta só a coerência de identidade, que o critério 8 penaliza. |
| 2 | Fidelidade à gramática | 3 | Forma externa + anel + visor escuro existem (linha 110), mas o visor não tem "só olhos": em ≥ 32 px um sinal de estado fica dentro do visor (`mark`, linha 109), e o anel r=33 ocupa quase toda a caixa, por isso o retângulo largo e o retângulo alto mal aparecem ao redor do círculo. |
| 3 | Fofura | 3 | Os olhos em pílula com piscada e os olhos `^^` da fila são simpáticos, mas os olhos são pequenos no visor, a piscada é um fade de opacidade (não um fechamento) e o `mark` de Run parece uma lágrima ciano na "boca". |
| 4 | Diferenciação das referências | 2 | Concha clara + visor preto + olhos em pílula ciano-pálido (`#d8faff`, linha 108) é exatamente a paleta e o tipo de olho da personagem da referência e de muitos bots de chat; só a silhueta geométrica afasta o resultado. |
| 5 | Agent × Member num relance | 3 | No Dark funciona (caixa clara com cantos × círculo roxo com batuta); no Light a cabeça `#e2e9ee` some no fundo e o `Agent` vira um círculo com anel, e a cor de identidade lilás `#c4a5fa` fica perto do roxo do `Member` `#a98dd6`. |
| 6 | Legibilidade 16–24 px (LOD) | 2 | A troca olhos → um glifo é a decisão correta, mas fila (`M42 46h16v7`) e offline (`M40 47h20v6`) são o mesmo traço em cinzas quase iguais (`#92a1b4` × `#899099`; Light `#64748b` × `#737b84`), e no Dueto o arco de estado continua no LOD, o que dá dois sinais de estado. |
| 7 | Dark/Light e tokens Maestro | 2 | Os tokens estão aproximados, não copiados: `--fg-subtle` Dark `#92a1b4` (Maestro `#64748b`), `--warn-fg` Light `#a76300` (Maestro `#b45309`), `--fg` e `--panel` desviados; a cabeça e o `Member` têm cor fixa nos dois temas, e isso quebra o Light. |
| 8 | Craft | 2 | Console limpo, foco preservado depois de clicar em `Agent` e em estado (verificado), estado coerente em 11 presenças (verificado), picker verbatim e `prefers-reduced-motion` presentes; mas 3 dos 5 `Agent`s são gêmeos, o botão replay aparece sem entrada animada (PICKER.md manda omitir) e o `NOTES.md` afirma coisas que o código não faz. |
| 9 | Divergência entre variantes | 2 | Só o significado do anel muda; as 3 variantes usam o mesmo array `shapes` só rotacionado (`(h+v)%5`, linha 110) e os mesmos olhos, por isso os eixos "origem da forma" e "estado nos olhos" não divergem. |
| 10 | Significado da cor da borda | 3 | Os três contratos (identidade / estado / identidade + quadrante) estão claros e bem nomeados; no Semáforo, fila e offline ficam com anel cinza igual, e o pêssego `#f5ae82` da paleta de identidade fica perto demais do âmbar de ApprovalRequest. |

## Melhor variante

**Dueto.** É a única que guarda a identidade no anel e dá uma leitura de estado periférica que não depende de olhar o visor. Em 48 px o arco inferior lê-se antes do glifo. Ela tem de remover o arco em ≤ 24 px para respeitar o sinal único.

## Os 3 problemas mais graves

1. **Gêmeos (regra herdada quebrada).** `hash('agent-27')`, `hash('agent-31')` e `hash('agent-59')` dão `h%5 = 4`. Por isso Luma, Nori e Íris têm a mesma cor (`#a8bafa`) e a mesma forma nas 3 variantes (linhas 106–107 e 110). A diferença fica em 1–2 unidades na posição dos olhos. A sidebar mostra três retângulos altos periwinkle iguais. O `NOTES.md` diz "Os cinco ids têm silhuetas distintas em cada variante", e isso é falso.
   **Correção:** fazer uma atribuição sem colisão. Ordene os ids por hash e dê a cada um um par (forma, cor) único de uma tabela 5 × 5 com permutação fixa. Não use só `h%5` para as duas dimensões.
2. **LOD: fila e offline são o mesmo sinal.** Linha 110: o traço de 16 e o traço de 20 têm cinzas com ΔE pequeno. Em 16 px os dois são indistinguíveis. No Dueto o arco (linha 110, `stroke-width="7"`) continua em ≤ 24 px, e isso dá dois sinais de estado.
   **Correção:** use uma forma própria para cada estado (por exemplo fila = três pontos ou ampulheta, offline = círculo vazado ou barra diagonal). Use `size<=24 ? '' : arco` no Dueto.
3. **Light quebra a silhueta.** A cabeça tem `fill="#e2e9ee"` fixo (linha 110) sobre `--bg:#F4F7FA` e `--panel:#fff`. A forma externa fica quase invisível, o `Agent` lê-se como círculo puro e confunde-se com o `Member`.
   **Correção:** crie um token `--head` por tema (Light mais escuro, por exemplo `#cfd8e2`, ou contorno de 2 unidades em `--line`). Copie os tokens da `brand-direction` sem aproximação.

Problema extra que vale registrar: o `NOTES.md` descreve "carcaças facetadas" no Semáforo e "olhos encapsulados" no Dueto, mas o código não tem nenhum dos dois.

## Ideia para roubar

**O arco de estado no quadrante inferior do anel (Dueto).** Ele separa os canais sem criar acessório: o anel inteiro fica com a identidade e uma fração dele recebe o token de estado. Assim a cor de identidade e a cor de estado nunca competem pelo mesmo pixel. Em ≤ 24 px, o arco dá lugar ao glifo único.

## Nota geral

**4/10.** O esqueleto técnico é bom: estado compartilhado, foco, picker, console limpo e LOD com troca de olhos por glifo. Mas há gêmeos entre 5 `Agent`s, o LOD confunde fila e offline, o Light apaga a forma e as variantes só divergem num eixo. Assim, o protótipo não cumpre as regras herdadas mais duras.
