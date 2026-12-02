# Robôs da orquestra — Sol / rodada 2

O Regent humano rege; Agents tocam. Batuta a 32° somente no círculo do Member. Agent nunca circular, sem antenas ou orelhas. CLI em texto, editável sem trocar o desenho. HTML autocontido: CSS, SVG, JavaScript e fontes Bricolage Grotesque, Inter e IBM Plex Mono embutidos. Superfícies, bordas, tipografia, raios e estados usam Maestro; cores das carcaças são paletas de ilustração próprias, diferentes entre as variantes. Member usa cinza neutro exclusivo.

| Variante | Eixo | Quando vence | Custo |
| --- | --- | --- | --- |
| Fole | Robô é um sintetizador; geração de módulos e largura por semente; paleta fria | Provisionamento automático, com expressão saindo do analisador de som | Três geometrias demonstrativas: não garante unicidade em Workspaces grandes |
| Carrilhão | Robô segura sino; kit escolhido por Agent; paleta de madeira e latão | Usuário quer compor um músico e reconhecer seu instrumento | Sino ocupa parte da caixa; coleção curada exige expansão |
| Pianola | Robô é mecanismo de leitura e teclas; cartão enviado por Agent; paleta violeta | Personalização sem perder silhueta mecânica | Imagem é pequena por intenção e some no LOD; não serve para retratos detalhados |

## Distância das referências

### Fole
- Corpo inteiro é módulo sonoro com encaixes e pés; não uma cabeça com antena.
- Expressão é uma onda no analisador; não dois LEDs e sorriso.
- A forma muda em largura, módulo superior e pés; o instrumento compõe a anatomia.

### Carrilhão
- Corpo hexagonal e sino lateral criam assimetria musical reconhecível.
- A fenda perfurada de controle faz a expressão, sem olhos sobrepostos.
- Braço e sino variam por kit; nenhum acessório reproduz a batuta do Regent.

### Pianola
- Caixa trapezoidal, cartão vertical e manivela definem o recorte.
- Perfurações e teclado fazem o caráter do autômato; não há rosto adicional.
- Upload ocupa só o cartão: o robô continua mecanismo de orquestra, sem virar foto em monitor.

## Correções dos vereditos anteriores

Lidos somente os arquivos *-julga-sol.md. Corrigidos: estado individual por Agent e por variante; semente muda geometria; kit explícito; upload individual com nome de arquivo visível e restauração; CLI independente; nome acessível específico; cinco Agents juntos; comparação Member/Agent em 16/24/32/48/96 px e perfil 144 px. O seletor de Agent na sidebar atualiza o perfil, chat e Task em execução. A segunda Task mantém codex-review e seu nome separado do estado.

LOD até 24 px é arte própria sem onda, fenda, teclas, perfurações ou foto. Silhuetas e pés ficam reforçados. Um único sinal de estado fica DENTRO da caixa SVG, com escala proporcional. Acima disso, cada família tem suporte distinto para o sinal: módulo arredondado, losango ou rótulo retangular. A semântica é compartilhada para facilitar aprendizado: Run/play no accent; fila/pausa em --fg-subtle; ApprovalRequest/fermata em --warn-fg; offline/cruz em cinza próprio (#94a3b8 Dark, #475569 Light), com carcaça dessaturada. Não se usa danger para uma simples desconexão.

Fermata é a pausa sustentada até a deixa humana: pede aprovação sem colocar a batuta na mão do Agent. Cor e texto acompanham a forma. O selo cresce com o avatar, sem fonte de tamanho fixo. Identidade não implica estado nem AutonomyLevel.

Entrada real: conteúdo sobe 7 px e perfil assenta em 220–240 ms, ease-out. R remonta e reproduz. Movimento reduzido desativa entradas. Picker: markup, CSS e wiring copiados verbatim, somente nomes alterados. 1–3, ←/→, R; seleção via ?v=; campos ignoram atalhos.

## Verificação

Servido por python3 -m http.server em 127.0.0.1:8769 e aberto no navegador de preview. Inspecionadas as três variantes em Dark e Light, com snapshots e console sem erros. Fontes confirmadas carregadas em document.fonts. Testadas no navegador: semente isolada, CLI sem mudança de arte, kit isolado, upload PNG por DataTransfer com nome persistente, restauração, teclas 1/→/R e animações reais de replay. Três variantes sem overflow em 1280 px e 390 px. Upload é memória da sessão: não é enviado nem persiste ao recarregar. Geração e seleção também são demonstrativas em memória; não há integração com backend. Sem Fase 6, commit ou push.
