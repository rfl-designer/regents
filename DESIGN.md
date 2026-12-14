# Design

## Typography

- **The base text is 14px, set on `body` (`font-size: 14px` in `resources/css/app.css`), never on `html`. Text without a size class (the body of a message, the names in the sidebar) inherits 14px; rem-based spacing and the 44px touch targets keep their size. On a touch screen (`pointer: coarse`), `input`, `textarea` and `select` use 16px at the minimum.**
  Why: the owner wants to see more of the messages. Under 16px, iOS zooms the page into a field on focus.
  <!-- 2026-12-13, Task 18: "O usuário consegue ver mais informações das mensagens com a fonte base de 14px" -->

## Spacing & layout

- **On a phone (the drawer at 430px or less), the progress of a long process (a `Run`, a `Routine`) gets its own full-height tab, apart from the conversation: status, plan and steps scroll, and the actions sit in a fixed bar at the bottom. Never show it as a strip or a draggable sheet over the conversation.**
  Why: on a phone there is no room to read the process and the conversation at the same time; a tab gives each one the whole screen and needs no drag gesture.
  Reference: `resources/js/components/TaskRunPanel.tsx` and the "Run | Conversa" tabs in `TaskDrawer.tsx`.
  <!-- 2026-12-11: picked "B" (Painel) over Faixa and Folha in the /prototype of the Run of a Task on a phone; confirmed the why and the scope with "a" -->
- **In a drawer with a conversation (`TaskDrawer.tsx`, `ThreadDrawer.tsx`), the conversation gets the height. Above it, at most two lines: the title with its icons, then the status and the step path. Below it, at most one line of actions above the `Composer`. Secondary actions (move to a column, description, pause) go in the "⋯" menu, never in a row of their own. On a phone (390×844), the message list is at least 500px high in the review state.**
  Why: the owner wants more area to read the messages and did not have it.
  Reference: the header, `ReviewActions` and the "⋯" menu in `resources/js/components/TaskDrawer.tsx`.
  <!-- 2026-12-12, Task 4: "o que eu quero é mais área para ler as mensagens que não estou tendo"; "Trilho sem descrição e aprovar em um card acima do input"; then picked "compacto" -->
- **The path of steps of a Board is one line that scrolls horizontally, centered on the current step. Only the current step shows its name and "n/total"; the other steps show only their avatar, with the name in `title` and `aria-label`. Never wrap the steps onto more lines.**
  Why: with many steps (12 to 20), wrapped pills took four lines on a phone and the Task drawer became unusable.
  <!-- 2026-12-12, Task 4: "ainda está muito ruim em um board com muitas etapas"; picked "Trilho", then "compacto" -->

- **In a reply of an `Agent`, the parts between two texts (reasoning, tools, plan) show as one summary line that opens on a click: "Pensou, leu 2 arquivos e fez 1 busca · 1 falhou · plano 3/5". The texts of the `Agent` stay in their order, between the groups. While the `Run` works, the line shows the current step. Never show one row per part, and never move the texts between the groups into a block.**
  Why: the owner wants the most area to read, and wants to read what the `Agent` says without opening anything (inferred, confirmed by the owner).
  Reference: `WorkGroup` in `resources/js/components/AgentMessage.tsx` and `groupParts` in `resources/js/lib/runs.ts`.
  <!-- 2026-12-13, Task 20: picked "A-resumo" over Bloco único and Linha do tempo in the /prototype; rule approved with "A" -->
- **On a desktop (wider than 430px), a `Thread` opens in a panel at the bottom right: `max(50dvh, 26rem)` high and 32rem wide. The ⤢ button opens it as a page in place of the conversation (`?thread=<id>&view=thread`), with its own `h1`; ⤡ goes back to the panel and "Fechar" goes back to the conversation. On a phone the panel takes the full screen and the button is not there.**
  Why: the owner wants to see the root conversation while the `Thread` is open, and the whole page to read a long `Thread`. Under 26rem the replies get no room to read.
  Reference: `threadDialogClass` and the `page` prop in `resources/js/components/ThreadDrawer.tsx`; `useThreadPage` in `resources/js/pages/channels/Show.tsx`.
  <!-- 2026-12-14, Task 47: "O usuário ver a thread com tamanho de 50% da vh no desktop e tem um botão para expandir ela, ele ver em uma página"; rules approved with "D" -->
- **In a `Thread`, the parent `Message` takes at most 20% of the panel and 25% of the page; it scrolls inside its own area. The replies get the rest of the height.**
  Why: in a panel of half the screen, 40% for the parent left room for one reply. The conversation gets the height (see the drawer rule above).
  <!-- 2026-12-14, Task 47: rule approved with "D" -->

## Navigation

- **The sidebar can collapse next to the Rail into a column of 56px with one icon per section (Search, Immediate attention, Channels, Direct messages, Agents; Wiki and Routines at the bottom). Hover, a click, Enter or → on an icon opens the section in a panel beside the column. The actions of a section go first in its panel ("Explorar canais" and "Criar canal" above the list of channels). The icons keep the order of the open sidebar.**
  Why: the owner wants more area for the conversation and still wants to reach each section in one move.
  Reference: `resources/js/components/SectionFlyout.tsx` and `CollapsedSidebar` in `resources/js/layouts/ShellLayout.tsx`.
  <!-- 2026-12-12, Task 14: asked in the Task; rule approved with "D" -->
- **The button that collapses the sidebar sits on the right of the row of the Workspace name. With the sidebar collapsed, the button that shows it again takes the place of the Workspace name. On a phone the sidebar never collapses and the button is not there.**
  Why: the owner asked for these places in the Task.
  <!-- 2026-12-12, Task 14: asked in the Task; rule approved with "D" -->
- **A place of the Workspace shows in one position only. When the collapsed sidebar shows Wiki, Routines and "Explorar canais", the Rail hides them.**
  Why: the same link in two places next to each other is noise (inferred, confirmed by the owner).
  <!-- 2026-12-12, Task 14: rule approved with "D" -->

## Interaction

- **In a row with one primary action and one secondary action (for example "Aprovar → <etapa>" and "Devolver…"), the primary action shrinks and cuts its label with "…" (`min-width: 0`, `text-overflow: ellipsis`, full label in `title`). The secondary action never shrinks and never cuts its label (`flex: none`, `white-space: nowrap`).**
  Why: a secondary action with a cut label looks broken, and the user cannot see the option (inferred, confirmed by the owner).
  <!-- 2026-12-12, Task 4: "ajuste o tamanho do botão aprovar para aparecer devolver completo"; rule approved with "grave as 3" -->
- **Every modal and every drawer closes on a click outside it (on the backdrop). A layer inside it (image viewer, sheet, menu) closes only itself: a click outside that layer, its close button or `Esc` never close the modal under it. On a `<dialog>`, `onClose` ignores a `close` event that comes from a nested dialog (`event.target === event.currentTarget`).**
  Why: the owner did not give a reason. The owner asked for this on the Task drawer and approved it for all modals.
  <!-- 2026-12-12, Task 4: "clicar fora do modal tbm fecha o modal. fechar uma imagem em visualização não fecha o modal."; scope "todos os modais" approved with "grave as 3" -->
- **A move between the panel of a `Thread` and its page is a navigation, with no animation. The panel uses the enter and exit of every drawer (`.drawer`: in from the right in 200ms, out in 150ms; only the fade with reduced motion).**
  Why: a click on ⤢ or ⤡ is a choice of place, not an event to watch; one drawer motion for the whole app (inferred, confirmed by the owner).
  <!-- 2026-12-14, Task 47: rule approved with "D" -->

## Form controls

- **A `<select>` with a custom chevron puts the chevron 14px from the right edge and keeps 40px of right padding for the text (`appearance: none`, `padding-right: 40px`, background chevron at `right 14px center`). The chevron never touches the border.**
  Why: the owner saw the chevron of the "Devolver para" select too close to the border.
  <!-- 2026-12-12, Task 4: "ajuste apenas no select de devolver, o chevron está muito colado na borda"; made a rule for all selects with "grave as 3" -->
