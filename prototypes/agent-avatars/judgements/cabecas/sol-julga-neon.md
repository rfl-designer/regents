# Neon — veredito da rodada 3

Avaliação restrita a `cabecas/neon/index.html` e `NOTES.md`. Navegador: percorri as três variantes em Dark e Light; renderização sem falhas, foco preservado ao acionar estado, console sem entradas no snapshot. Conferi também a implementação. Não executei upload real nem emulação de reduced-motion; esses pontos foram inspecionados no código. As referências de linha abaixo são de `cabecas/neon/index.html`.

| Critério | Nota | Justificativa |
|---|---:|---|
| 1. Cobertura do brief | 4/5 | Contextos, cinco Agents, Member e escala estão presentes; a regra de um único sinal de estado no LOD não foi resolvida (1934–2022). |
| 2. Gramática | 5/5 | Silhuetas geométricas contêm anel circular e visor escuro só com olhos, sem corpo nem acessórios faciais (1690–2022). |
| 3. Fofura pelos olhos | 4/5 | Arcos, inclinações e assimetria de aprovação dão afeto sem boca; fila e offline uniformizam demais a personalidade (1859–1901). |
| 4. Diferenciação das referências | 4/5 | A combinação de porcelana geométrica e círculos concêntricos tem direção própria, embora olhos luminosos no visor continuem familiares ao repertório citado (1690–1901). |
| 5. Agent × Member | 5/5 | Cabeça não circular contra círculo humano com batuta a 32° oferece uma distinção estrutural forte (1670–1788). |
| 6. Legibilidade em 16–24 px | 3/5 | Há engrossamento específico e olhos simplificados, mas o anel bipartido e o filete adicional de aprovação disputam poucos pixels (1796–1825, 1970–2003). |
| 7. Dark/Light e tokens | 4/5 | Ambos os temas renderizam e usam accent, warn e cinzas próprios; a avaliação não inclui comparação exaustiva com a página Maestro (159–246, 1961–2002). |
| 8. Craft | 3/5 | Estado centralizado e atualização parcial preservam foco; reduced-motion existe, porém animações oculares reiniciam ao substituir SVGs e Estúdio sobrepõe animações de transform (385–419, 1896, 2571–2666). |
| 9. Divergência real | 4/5 | Hash, kit e upload mudam a origem da identidade; telemetria, identidade e mistura mudam efetivamente a função do anel (1620–1644, 1955–2003). |
| 10. Significado da borda | 3/5 | Sinal é claro; Paleta promete identidade fixa mas a apaga offline, enquanto Estúdio exige interpretar duas cores no mesmo aro (1955–2003). |

**Melhor variante: Sinal.** Tem a leitura mais direta de estado na sidebar e em mention. Os cinco Agents iniciais possuem silhuetas distintas, confirmadas pelo hash em execução; o anel inteiro comunica um significado consistente, sem exigir separar identidade e telemetria num círculo minúsculo.

**Os três problemas mais graves:**

1. **LOD com sinais concorrentes.** Sinal mantém estado no anel e nos olhos; Paleta acrescenta um aro âmbar; Estúdio mantém duas cores mais olhos semânticos mesmo a 16 px (1859–1901, 1960–2003). Correção: em ≤24 px escolher um único portador de estado, preferencialmente o anel inteiro, e manter olhos neutros e estáticos.
2. **Movimento reiniciado e composição de transform frágil.** `syncUI` recria SVGs de todos os Agents, inclusive sem alteração (2571–2666); `eye-blink eye-look` anima o mesmo elemento em Estúdio (385–391, 1896–1898), fazendo uma animação competir com a outra. Correção: preservar os nós de avatar inalterados e separar piscar e olhar em grupos aninhados; usar ciclos discretos sem reinício a cada clique.
3. **Identidade cromática com contrato instável.** Paleta anuncia cor permanente, mas offline troca o anel por cinza; Estúdio cobre 68% da identidade em aprovação e elimina-a offline (1971, 1982–1988). Correção: reservar cor semântica ao anel e identidade à silhueta/olhos, ou demonstrar explicitamente uma política de identidade preservada em todos os estados e tamanhos.

**Ideia que vale roubar:** a bancada Agent × Member em cada tamanho, junto da matriz de quatro estados, torna perdas de identidade e legibilidade discutíveis com exemplos concretos (2526–2550).

**Nota geral: 7/10.** Exploração forte e funcional, com gramática bem atendida; precisa simplificar a semântica em miniatura e estabilizar a animação antes de servir como direção final.
