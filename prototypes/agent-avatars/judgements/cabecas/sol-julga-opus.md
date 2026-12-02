# Veredito — sol julga opus · rodada 3

Avaliação restrita ao HTML e NOTES do opus. Navegador: montei as três variantes em Dark e Light, exercitei mudança de estado e confirmei foco preservado; o snapshot reportou console sem entradas. Reduced-motion foi inspecionado no CSS, não emulado. Upload e todas as combinações do kit não foram exercitados. Servidor e aba encerrados. As referências visuais externas não foram comparadas diretamente; a nota de diferenciação é provisória. Linhas abaixo referem-se a `prototypes/agent-avatars/cabecas/opus/index.html`.

| Critério | Nota | Justificativa |
|---|---:|---|
| Cobertura do brief | 4/5 | Entrega três propostas, cinco Agents, mention, Task, perfil e escala completa (705–762), com ressalvas no LOD. |
| Gramática pedida | 5/5 | Silhuetas não circulares, anel circular e visor escuro contendo exclusivamente olhos estão explicitamente separados (376–399, 466–485). |
| Fofura pelos olhos | 4/5 | Grão, feijão, lua e pílula oferecem delicadeza sem boca; pixel e ciclope são mais instrumentais (388–399). |
| Diferenciação | 3/5 | As formas e a semântica do anel criam linguagem própria, mas visor escuro e olhos luminosos continuam próximos do repertório citado; falta comparação visual direta. |
| Agent × Member | 5/5 | Cabeça geométrica versus círculo humano com batuta a 32° produz separação estrutural forte (376–384, 496–514). |
| Legibilidade 16–24 px | 3/5 | Há engrossamento real do anel e aumento dos olhos, mas Farol deposita estado em poucos pixels coloridos e offline usa vários sinais simultâneos (467–479, 563–570, 590–598). |
| Dark/Light e tokens | 4/5 | Ambos os temas têm tokens próprios e estados seguem accent/subtle/warn; o âmbar Light sobre visor escuro merece reforço (126–153; NOTES reconhece contraste limítrofe). |
| Craft | 4/5 | Slots preservam foco, console observado limpo, entrada de 240 ms e reduced-motion existem; animações contínuas usam linear/ease-in-out e offline quebra a disciplina de sinal único (175–196, 319–320, 659–678). |
| Divergência real | 5/5 | Semente/kit/upload, identidade/estado/misto e luz/personalidade/humor são decisões funcionais distintas, não apenas paletas (555–636). |
| Significado da borda | 3/5 | Aro é imediato; Farol é consistente; Casca disputa identidade e estado no mesmo canal e apaga a cor identitária em ApprovalRequest (590–598, 626–633). |

**Melhor variante: Aro.** O estado ocupa a maior área gráfica disponível sem invadir o visor, mantendo olhos claros para a fofura. Sua semântica é igual entre Agents e funciona melhor na sidebar. Forma e cor da cabeça sustentam identidade; o kit recusa colisões de forma + cor (784–786). Precisa simplificar offline e comprovar contraste a 16 px.

**Três problemas mais graves e correções**

1. **LOD não cumpre literalmente um único sinal no offline.** Aro altera cabeça, anel, visor e olhos; Casca altera casca, anel e olhos; Farol muda visor e fecha olhos (563–570, 590–598, 621–633). Em ≤24 px, congelar olhos e visor e reservar somente o anel ao estado na direção Aro.
2. **Casca sobrecarrega a borda.** Um arco representa estado sobre uma cor identitária e ApprovalRequest substitui toda a identidade; a extensão 22/40/100% exige legenda e sugere progresso (613–616, 626–628). Adotar borda exclusivamente de estado e manter a personalização na casca.
3. **Farol torna o estado pequeno demais e dependente de cor.** No LOD desaparecem os gestos e restam olhos coloridos; fila e Approval Light têm pouca margem perceptiva no visor (563–570). Promover estado ao anel, ou desenhar um único glifo ocular distinto por estado com contraste validado em tamanho real.

**Ideia que vale roubar:** a bancada que compara os cinco Agents todos em repouso, além das escalas, isola identidade de estado e denuncia gêmeos sem confundir a avaliação (760–763).

**Nota geral: 8/10.** Proposta consistente e exploratória, com Aro como direção mais promissora; o sinal único no LOD e a semântica mista de Casca impedem aprovação sem ajustes.
