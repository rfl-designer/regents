# The Interview Flow Comes From a Skill of the Channel Repository

The flow of the interview of an **InteractivePlan** comes from the file `.agents/skills/<style>/SKILL.md` of the repository where the **Run** works. The two **InterviewStyles**, `alinhar` and `desbravar`, are fixed, and each one is a mode of the whiteboard. The protocol that Regents sends prevails over the skill, and the tools of the whiteboard refuse what its rules do not allow. When the file does not exist, the **Agent** follows the flow built into Regents and says so once. The server never reads the skill, because it does not see the files of the **Device**: the **Agent** chooses between the skill and the built-in flow, and the protocol always carries both.

## Considered Options

- **A fixed text in Regents**: Every **Board** would work with no setup, but a company could not change the way it interviews.
- **Free styles per Board, with a name and a path**: A company could add its own styles, but each style would need a choice of whiteboard mode and a screen to configure it.
- **Stop the interview when the skill is missing**: The flow would always be the one of the company, but the **InteractivePlan** would not work in a **Channel** with no repository.
