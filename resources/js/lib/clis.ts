import { usePage } from '@inertiajs/react';

import type { Inventory } from '@/types/devices';
import type { Shell } from '@/types/shell';

export const CLIS = ['claude', 'codex', 'agy'] as const;

export type Cli = (typeof CLIS)[number];

/** How each CLI asks for approval when the autonomy is not `autonomous`: the adapters differ, and the card shows it. */
export const APPROVAL_NOTE: Record<Cli, string> = {
    claude: 'claude pede aprovação para edições, comandos e ferramentas sensíveis, com “Aprovar até o fim do Run”.',
    codex: 'codex pede aprovação para cada comando, também cat e ls. Sem “Aprovar até o fim do Run”.',
    agy: 'agy pede uma aprovação para cada arquivo que edita. Sem “Aprovar até o fim do Run”.',
};

/** One model name that the CLI accepts, as the example of the model field. */
export const MODEL_EXAMPLE: Record<Cli, string> = {
    claude: 'sonnet',
    codex: 'gpt-6.2-sol',
    agy: 'gemini-4-neon-high',
};

/** What the owner of the `Device` runs to log in, as in the refusal of the server. */
export const LOGIN_HINT: Record<Cli, { command: string; tail: string }> = {
    claude: { command: 'claude', tail: 'e faça login na máquina.' },
    codex: { command: 'codex login', tail: 'na máquina.' },
    agy: { command: 'agy', tail: 'e faça login na máquina.' },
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
