import type { InvitationItem } from '@/components/Invitations';
import type { DeviceState } from '@/types/devices';

export type StepId = 'vps' | 'device' | 'grant' | 'agent' | 'invitation' | 'run';

export type Step = { id: StepId; done: boolean; deferred: boolean };

/** The first-use guide of the `Owner`, as the server sees it. */
export type Onboarding = {
    hidden: boolean;
    steps: Step[];
    devices: { id: number; name: string; state: DeviceState; connected_once: boolean; roots: string[] }[];
    vps: { host: string; request: { user_code: string; platform: 'macos' | 'linux' } | null } | null;
    pair_command: string;
    invitations: InvitationItem[];
    general_channel_id: number | null;
    agent: { id: number; name: string; in_general: boolean } | null;
};

/** What each step needs first: any one of the list is enough. */
const REQUIRES: Partial<Record<StepId, StepId[]>> = { grant: ['vps', 'device'], agent: ['grant'], run: ['agent'] };

export function isDone(steps: Step[], id: StepId): boolean {
    return steps.some((step) => step.id === id && step.done);
}

/** The steps that would unblock `id`; empty when nothing blocks it. */
export function blockers(steps: Step[], id: StepId): StepId[] {
    const required = (REQUIRES[id] ?? []).filter((need) => steps.some((step) => step.id === need));

    return required.some((need) => isDone(steps, need)) ? [] : required;
}

/** The first step that is missing on the way to `goal`, or `goal` itself. A step left for later is the last choice. */
export function resolve(steps: Step[], goal: StepId): StepId {
    const needs = blockers(steps, goal);
    if (needs.length === 0) {
        return goal;
    }
    const wanted = needs.find((need) => !steps.some((step) => step.id === need && step.deferred));

    return resolve(steps, wanted ?? needs[0]);
}

/** What the guide offers next: the way to the first `Run`, then what the `Owner` did not leave for later. */
export function nextStep(steps: Step[]): StepId | null {
    if (steps.some((step) => step.id === 'run' && !step.done)) {
        return resolve(steps, 'run');
    }

    return steps.find((step) => !step.done && !step.deferred)?.id ?? null;
}

/** The first `User` and the `Workspace` count as the first step, which is always done here. */
export function progress(steps: Step[]): { done: number; total: number } {
    return { done: steps.filter((step) => step.done).length + 1, total: steps.length + 1 };
}
