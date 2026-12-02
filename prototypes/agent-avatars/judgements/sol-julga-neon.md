# Veredito — neon

Avaliação estática de `neon/index.html` e `neon/NOTES.md`. O navegador de preview retornou `available:false`; não validei renderização, console ou interações em execução. Não li outros membros. Notas visuais são provisórias, inferidas da construção SVG. A fidelidade aos tokens Maestro não foi comparada com o arquivo de marca, fora do recorte solicitado.

| Critério | Nota | Justificativa |
|---|---:|---|
| 1. Cobertura do brief | 5/5 | Explora semente, catálogo e upload, decide onde mostrar CLI, implementa quatro estados e apresenta escalas de mention a perfil, além de temas (linhas 2088–2730, 3574–3627). |
| 2. Metáfora maestro/orquestra | 4/5 | Instrumentos e notas sustentam o universo musical, e a batuta de aprovação liga a espera ao humano; a Estante depende de uma pequena linha decorativa para parecer uma estante (2593–2597). |
| 3. Fofura | 4/5 | Bichinhos instrumentistas e expressões de Colcheias oferecem afeto e personalidade; Afinação e as molduras técnicas tendem mais a equipamento simpático que a músico (2446–2508, 2700–2730). |
| 4. Diferenciação das referências | 4/5 | Nota com haste e instrumentos constituem formas próprias; algumas soluções ainda usam o conhecido rosto de dois olhos, especialmente o fallback da Estante (2557–2561). |
| 5. Agent x Member num relance | 4/5 | Humanos circulares e Agents com instrumentos, folhas ou notas criam distinção estrutural; a promessa das notas de que é “impossível confundir” um upload é mais forte que a evidência disponível (2010, 2535–2630). |
| 6. Legibilidade em 16–24px | 3/5 | Há tratamento micro explícito, mas o corte em 20px devolve detalhes já em 22px, e o selo micro da Estante vira somente cor (2094, 2539, 2601–2606). |
| 7. Dark/Light e tokens Maestro | 3/5 | Dois conjuntos de variáveis e cores SVG por tema demonstram cuidado; a correspondência exata com Maestro e o contraste renderizado continuam sem confirmação (137–204, 2645–2674). |
| 8. Craft | 3/5 | Entradas curtas, reduced-motion abrangente e handlers reais são bons; há muitos loops de 720ms a 2,4s, e o wiring do picker tem alterações, portanto não é literalmente verbatim (443–538, 3530–3556, 3632–3737). Console limpo não comprovado. |
| 9. Divergência real | 5/5 | Afinação gerada, catálogo de instrumentos, credencial com upload e nota sem caixa mudam origem, silhueta e relação com a CLI; são alternativas de produto, além de variações cromáticas. |

## Melhor variante: Naipe

É a resposta mais equilibrada para uma ferramenta diária: a orquestra aparece no próprio objeto, o catálogo permite escolha intencional e a CLI fora do desenho preserva a identidade do músico. A folha diferencia o Agent do humano sem exigir que o usuário aprenda símbolos de provedores. Colcheias tem a silhueta mais memorável, mas atrelar sua anatomia à CLI faz uma mudança técnica alterar a identidade visual do Agent.

## Três problemas mais graves

1. **Detalhe demais na faixa crítica.** A Estante combina imagem de 47 unidades, anel e selo num viewBox de 64; em 16px a imagem ocupa menos de 12px e o selo perde o glifo (2535–2630). O breakpoint de 20px também deixa 22px com a versão detalhada. **Correção:** desenhar uma versão óptica para 16–24px, com símbolo principal único e um indicador de estado de forma inequívoca; validar a 100% de escala nos dois temas.
2. **CLI disputa com identidade e estado.** Colcheias muda a haste conforme a CLI (2680–2699); Estante troca o selo CLI pela batuta na aprovação e no micro conserva apenas um quadrado colorido (2601–2622). O mesmo local comunica coisas diferentes. **Correção:** manter identidade estável por Agent, apresentar CLI como metadado adjacente e reservar uma posição/forma constante para o estado.
3. **Movimento contínuo excessivo para superfícies densas.** Agulha, instrumentos, equalizador, anel, alerta e notas têm loops simultâneos acima de 300ms (460–514). São indicadores contínuos, não entradas lentas, mas ainda ultrapassam a leitura literal do limite do brief e podem competir pela atenção na sidebar. **Correção:** usar um único sinal discreto de execução por avatar, estático nos tamanhos pequenos, e concentrar expressão animada no perfil ou foco; preservar a implementação de reduced-motion (517–542).

## Ideia que vale roubar

A batuta aparecer no Agent somente quando ele aguarda a deixa do Regent: transforma ApprovalRequest numa relação visual entre músico e maestro, com significado próprio do produto. Deve conservar uma forma reconhecível também em 16px, em vez de virar apenas uma mancha âmbar.

**Nota geral: 7/10.** Exploração ampla e com decisões de produto reais; precisa de prova visual em escala pequena e de disciplina sobre a concorrência entre identidade, CLI, estado e movimento antes de orientar a implementação final.
