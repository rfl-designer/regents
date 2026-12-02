# Veredito — opus, rodada 2

Nota geral: **7/10**. Melhor variante: **Caixinha**, pela ligação direta entre mecanismo, instrumento e identidade sonora; é a proposta com maior potencial de virar um personagem próprio de Regents.

Avaliei somente index.html e NOTES.md de opus. Abri o protótipo por HTTP, percorri as três variantes em Dark e Light, alterei estados e executei aprovação; o snapshot terminou sem entradas de console. Upload, áudio real e reduced-motion não foram testados interativamente: nesses pontos a avaliação é do código. Referências abaixo são linhas de `prototypes/agent-avatars/robos/opus/index.html`.

| Critério | Nota | Justificativa |
|---|---:|---|
| Cobertura do brief | 4/5 | Há cinco Agents, humanos misturados, perfil, quatro estados e escada de 16–96px; falta convencer que todos são robôs (839–909). |
| Robô-músico | 3/5 | Caixinha sustenta instrumento mecânico, mas Passarinho depende da chave para ser autômato e Pianola parece uma peça animada (518–538, 587–620, 648–677). |
| Fofura | 4/5 | Proporções arredondadas, laca pastel e mecanismos pequenos funcionam; a Caixinha tem mais afeto que o rolo de papel (407–414, 518–538). |
| Diferenciação das referências | 4/5 | Não há cabeça quadrada com antena nem visor LED; porém Pianola recupera dois olhos verticais e boca sorridente aplicada (661–667). |
| Agent × Member num relance | 5/5 | Círculo e batuta a 32° ficam exclusivos do humano, contra silhuetas de objetos, inclusive nas pilhas mistas (467–484, 891–895). |
| Legibilidade 16–24px | 3/5 | LOD existe de verdade, mas elimina peças individuais do Passarinho e reduz Caixinha a uma caixa; reconhecer o tipo é mais fácil que reconhecer qual Agent (519–524, 588–596). |
| Dark/Light e tokens Maestro | 4/5 | Temas e âmbar semântico estão implementados e renderizam; paletas decorativas continuam fixas e pedem validação perceptual em todos os estados (130–143, 407–414, 316). |
| Craft | 4/5 | Picker, entrada de 260ms, foco restaurado, estado por Agent e reduced-motion mostram cuidado; teste realizado não revelou erros, mas não certifica upload e áudio (162, 363–365, 419–438, 917–976, 982–1037). |
| Divergência das variantes | 5/5 | Instrumento, autômato cantor e suporte perfurado mudam silhueta e origem da identidade, além da cor (518, 587, 648; NOTES.md, tabela de variantes). |
| Lições da rodada 1 | 4/5 | CLI textual, LOD dedicado, badge proporcional e identidade por Agent estão presentes; a anatomia facial ainda é mais argumento que solução na Pianola (451–461, 661–667, 875–879, 945–958). |

## Três problemas mais graves e correções

1. **A identidade desaparece justamente na lista.** No Passarinho, o ramo LOD ignora crista, asa e cauda do kit; na Caixinha, a semente não altera a geometria pequena (519–524, 588–596). Preservar uma diferença estrutural grande por Agent no LOD, como tampa, bico ou cauda, com poucas opções legíveis também em cinza.
2. **A Pianola ainda usa rosto colado.** Olhos e sorriso são gerados separadamente do padrão perfurado; chamar ambos de furos não os torna uma consequência do mecanismo (660–672). Fazer a expressão surgir de janelas, trilhos ou perfurações funcionais contínuas, retirando o sorriso convencional.
3. **O robô pode ser lido apenas como objeto ou mascote.** A Caixinha pequena perde o cilindro; o Passarinho pequeno perde o olho mecânico; a Pianola parece documento com engrenagens (519–524, 588–596, 651–657). Escolher um mecanismo indispensável, grande e reconhecível em cada silhueta, e fazê-lo comunicar trabalho e pausa sem depender da explicação do perfil.

## Ideia para roubar

**A semente gerar uma melodia própria de oito notas por Agent** (502–507, 548–560). A identidade passa a ter uma consequência musical real, especialmente adequada à marca; o som deve continuar sendo acionado explicitamente.

Eu levaria a Caixinha à próxima rodada, exigindo uma segunda versão do LOD que preserve identidade individual e revele melhor seu mecanismo musical.
