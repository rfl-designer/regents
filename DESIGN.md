# Design

## Spacing & layout

- **On a phone (the drawer at 430px or less), the progress of a long process (a `Run`, a `Routine`) gets its own full-height tab, apart from the conversation: status, plan and steps scroll, and the actions sit in a fixed bar at the bottom. Never show it as a strip or a draggable sheet over the conversation.**
  Why: on a phone there is no room to read the process and the conversation at the same time; a tab gives each one the whole screen and needs no drag gesture.
  Reference: `resources/js/components/TaskRunPanel.tsx` and the "Run | Conversa" tabs in `TaskDrawer.tsx`.
  <!-- 2026-12-11: picked "B" (Painel) over Faixa and Folha in the /prototype of the Run of a Task on a phone; confirmed the why and the scope with "a" -->
- **In a drawer with a conversation (`TaskDrawer.tsx`, `ThreadDrawer.tsx`), the conversation gets the height. Above it, at most two lines: the title with its icons, then the status and the step path. Below it, at most one line of actions above the `Composer`. Secondary actions (move to a column, description, pause) go in the "⋯" menu, never in a row of their own. On a phone (390×844), the message list is at least 500px high in the review state.**
  Why: the owner wants more area to read the messages and did not have it.
  Reference: variant "Compacto" in `prototypes/task-modal-trilho/index.html`.
  <!-- 2026-12-12, Task 4: "o que eu quero é mais área para ler as mensagens que não estou tendo"; "Trilho sem descrição e aprovar em um card acima do input"; then picked "compacto" -->
- **The path of steps of a Board is one line that scrolls horizontally, centered on the current step. Only the current step shows its name and "n/total"; the other steps show only their avatar, with the name in `title` and `aria-label`. Never wrap the steps onto more lines.**
  Why: with many steps (12 to 20), wrapped pills took four lines on a phone and the Task drawer became unusable.
  <!-- 2026-12-12, Task 4: "ainda está muito ruim em um board com muitas etapas"; picked "Trilho", then "compacto" -->
