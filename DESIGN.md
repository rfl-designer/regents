# Design

## Spacing & layout

- **On a phone (the drawer at 430px or less), the progress of a long process (a `Run`, a `Routine`) gets its own full-height tab, apart from the conversation: status, plan and steps scroll, and the actions sit in a fixed bar at the bottom. Never show it as a strip or a draggable sheet over the conversation.**
  Why: on a phone there is no room to read the process and the conversation at the same time; a tab gives each one the whole screen and needs no drag gesture.
  Reference: `resources/js/components/TaskRunPanel.tsx` and the "Run | Conversa" tabs in `TaskDrawer.tsx`.
  <!-- 2026-12-11: picked "B" (Painel) over Faixa and Folha in the /prototype of the Run of a Task on a phone; confirmed the why and the scope with "a" -->
