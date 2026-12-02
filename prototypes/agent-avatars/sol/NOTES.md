# Orquestra dos Agents — Sol / riff 2

O Regent é o humano que rege; Agents são os músicos que executam sua parte. A batuta a 32° acompanha exclusivamente o Member humano e a marca Regents. Nenhum Agent recebe batuta ou coroa. Escopo: planejamento de #33, sem integração ou Fase 6.

| Variante | Eixo | Quando vence | Custo |
| --- | --- | --- | --- |
| Cordas | Instrumento-personagem gerado por ID | Identidade automática para uma orquestra de Agents | Paleta demonstrativa de três combinações; instrumentos semelhantes podem colidir |
| Partitura | Coleção escolhida: Melodia, Ritmo, Harmonia | Escolha expressiva sem upload e com linguagem musical explícita | Pauta e notação perdem detalhes em 16 px; coleção pode repetir |
| Estante | Retrato enviado + estante permanente; percussionista de reserva | Personalização com assinatura visual estável de Agent | Foto perde detalhe pequena; estante reduz área útil do retrato |

## Distância das referências — três linhas por direção

### Cordas
- Corpo tem cintura, caixa e cravelhas de instrumento; não é um blob.
- Expressão nasce na caixa acústica, com ponte e cordas, sem imitar mascotes existentes.
- É quem toca: nunca carrega o sinal de comando do humano.

### Partitura
- Papel dobrado com pés e pauta define o personagem antes do rosto.
- Melodia, Ritmo e Harmonia usam notação e anatomia editorial próprias.
- O músico recebe sua parte do Regent; não assume a função de maestro.

### Estante
- Um percussionista ocupa um suporte musical reconhecível, em vez de um retrato circular.
- A estante permite autoria do usuário sem apagar a natureza de Agent.
- Os traços junto ao personagem são baquetas; a batuta inclinada acompanha apenas o humano.

## Interações e contratos

Picker copiado verbatim de PICKER.md: apenas nomes mudam. Teclas 1–3, ←/→ e R. Tema pelo botão Dark / Light, preservado ao mudar direção. O botão de semente demonstra outro ID, sem alterar identidade por renomeação. Partitura percorre três músicos. Upload local à sessão, sem envio ao servidor; fallback é o percussionista. CLI aparece em texto adjacente (claude/codex/agy), nunca como marca dentro do rosto.

Member: círculo com batuta, identificado como Regent humano. Agent: instrumento, folha ou estante. Run usa seta e flutuação discreta; fila usa reticências; ApprovalRequest usa exclamação; Device offline usa cruz. Texto acompanha os estados, sem depender de cor ou movimento. Movimento reduzido desativa flutuação. Estado não altera AutonomyLevel. Escala: mention 16, Task 24, sidebar 32, mensagem 40, estados 20/48 e perfil 128 px; régua adicional até 96 px.

## Verificação desta rodada

As três variantes foram renderizadas e inspecionadas visualmente no motor de navegador de html_preview, em Dark e Light; Estante também em largura 390 px. Console sem mensagens nas seis renderizações. O preview interativo recusou file: e o navegador local estava indisponível; portanto não se afirma validação de cliques ou upload manual nesta rodada. Fontes Maestro declaradas com fallback local, sem dependência de rede. HTML único com CSS/JS/SVG inline.
