# Veredito — opus

Avaliação restrita a `opus/index.html` e `opus/NOTES.md`, com referência à skill prototype e ao PICKER.md. Leitura estática: o preview rejeitou o protocolo `file:`; não confirmei renderização, interações nem console. As verificações relatadas em NOTES.md são evidência do autor, não validação independente. A correspondência exata com o arquivo Maestro não foi auditada.

| Critério | Nota | Justificativa |
| --- | --- | --- |
| Cobertura do brief | 5/5 | As três origens, decisões sobre CLI, quatro estados, contextos reais e escadas 16–96px estão implementados, incluindo matriz nos dois temas (linhas 795–872). |
| Metáfora maestro/orquestra | 4/5 | Naipe transforma Agents em instrumentos e Partitura usa notação; Estante depende de uma pequena base horizontal para comunicar o objeto musical (331–349). |
| Fofura | 4/5 | Expressões reativas, bochechas e gravata dão personalidade aos instrumentos; Estante delega a fofura ao upload/emoji e seu monograma não a garante (face, linhas 460 em diante; 585–599). |
| Diferenciação das referências | 4/5 | Instrumentos e figuras musicais oferecem silhuetas próprias, sem blob genérico; emojis comuns na Estante enfraquecem uma linguagem exclusiva da marca. |
| Agent x Member num relance | 4/5 | Instrumento/figura versus círculo estabelece uma diferença estrutural; upload humano na Estante depende de moldura e base mínimas, e os Members demonstrados são iniciais, não retratos reais (312–314, 585–599). |
| Legibilidade em 16–24px | 3/5 | Há simplificação por tamanho, mas símbolos externos de 8px e letras de selo de cerca de 5,6px concentram informação demais; a identidade individual do Naipe depende sobretudo de cor nessa escala (310, 358, 541–559). |
| Dark/Light e tokens Maestro | 4/5 | Paletas semânticas próprias para ambos os temas, cortes por superfície e reforço de contorno no Light mostram cuidado (124–154, 318, 366); fidelidade exata e contraste renderizado permanecem sem confirmação. |
| Craft | 4/5 | Picker acompanha a referência, entrada tem 260ms, reduced-motion cobre os personagens e os controles alteram dados reais; console não confirmado e há uma corrida no upload (160, 374–379, 881–988). Loops ambientais longos são distintos da entrada de UI e não recebem penalidade apenas por exceder 300ms. |
| Divergência real | 5/5 | Semente + instrumento/CLI, conteúdo pessoal + moldura e símbolos curados + marca no humano testam modelos diferentes de identidade, além da aparência (DEFS, 700–754). |

## Melhor variante

**Naipe.** É a resposta mais direta à exigência de músicos fofinhos: a própria silhueta comunica orquestra, diferencia Agent de humano e oferece uma origem determinística sem configuração. O custo relevante é vincular identidade à CLI e repetir instrumentos entre Agents do mesmo runtime. Eu avançaria com essa direção, após resolver o tamanho mínimo e a estabilidade da identidade.

## Três problemas mais graves

1. **Informação crítica extrapola a caixa e encolhe demais.** `.mk` ocupa pelo menos 8px fora de um avatar de 16px (310); Estante acrescenta selo de 10px com texto de 5,6px e badge mínimo de 8px (585–599). Isso ameaça tanto leitura quanto espaçamento de mentions. **Correção:** desenhar versões ópticas específicas de 16 e 20px, reservar uma única pista de estado dentro da caixa e retirar a CLI textual nessas escalas; validar com retratos humanos e Agents misturados, sem rótulos auxiliares.
2. **Naipe troca o principal identificador quando troca a CLI.** `FAMILY[a.cli]` escolhe a silhueta, enquanto Agents da mesma CLI compartilham instrumento (541–559); rosto e gravata pouco ajudam em 16px. **Correção:** manter instrumento escolhido pela identidade do Agent e deixar runtime no texto do contexto ou em detalhe opcional grande. Assim o personagem permanece reconhecível quando o runtime muda.
3. **Upload pode alterar o Agent errado.** O `FileReader.onload` consulta `app.sel` ao terminar, em vez de capturar o Agent que iniciou o upload (920–927). Trocar de Agent durante a leitura direciona a imagem ao selecionado depois. **Correção:** capturar o id antes de `readAsDataURL` e escrever nesse registro; testar upload real com troca rápida de seleção. NOTES.md declara que upload real não foi testado.

## Ideia para aproveitar

A **fermata como ApprovalRequest**: uma pausa sustentada até a intervenção do Regent expressa a relação maestro/orquestra com precisão (666 e definição Partitura). Vale preservar a ideia, acompanhada de texto acessível e uma versão óptica simples para tamanho mínimo.

**Nota geral: 8/10.** Exploração conceitualmente forte e realmente divergente, com contexto de produto convincente; leitura mínima, estabilidade de identidade e validação renderizada ainda precisam fechar antes de uma decisão de produção.
