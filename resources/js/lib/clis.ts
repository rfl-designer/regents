import { usePage } from '@inertiajs/react';

import type { Key } from '@/lib/i18n';
import type { Inventory } from '@/types/devices';
import type { Shell } from '@/types/shell';

export const CLIS = ['claude', 'codex', 'agy'] as const;

export type Cli = (typeof CLIS)[number];

/** How each CLI asks for approval when the autonomy is not `autonomous`: the adapters differ, and the card shows it. */
export const APPROVAL_NOTE: Record<Cli, Key> = {
    claude: 'cli.note_claude',
    codex: 'cli.note_codex',
    agy: 'cli.note_agy',
};

/** One model name that the CLI accepts, as the example of the model field. */
export const MODEL_EXAMPLE: Record<Cli, string> = {
    claude: 'sonnet',
    codex: 'gpt-6.2-sol',
    agy: 'gemini-4-neon-high',
};

/** The installer that each CLI documents. */
export const INSTALL_HINT: Record<Cli, string> = {
    claude: 'curl -fsSL https://claude.ai/install.sh | bash',
    codex: 'npm install -g @openai/codex',
    agy: 'curl -fsSL https://antigravity.google/cli/install.sh | bash',
};

/** What the owner of the `Device` runs to log in, as in the refusal of the server. */
export const LOGIN_HINT: Record<Cli, { command: string; tail: Key }> = {
    claude: { command: 'claude', tail: 'cli.login_and' },
    codex: { command: 'codex login', tail: 'cli.login_on' },
    agy: { command: 'agy', tail: 'cli.login_and' },
};

export function cliProblem(inventory: Inventory | null, cli: Cli): 'missing' | 'logged_out' | null {
    const state = inventory?.[cli];
    if (!state?.installed) {
        return 'missing';
    }

    return state.logged_in ? null : 'logged_out';
}

/** The CLI of an `Agent` of the shell, `null` once it left the list. */
export function useAgentCli(agentId: number): Cli | null {
    const { shell } = usePage<{ shell: Shell }>().props;

    return shell.agents.find((agent) => agent.id === agentId)?.cli ?? null;
}
