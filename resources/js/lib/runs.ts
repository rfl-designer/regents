import type { Translate } from '@/lib/i18n';
import type { MessagePayload } from '@/types/messages';
import type { RunPayload, RunStatus } from '@/types/runs';

const BRIEF = 140;

/** The `Run`s that "Reexecutar" retries: the ones that did not complete. */
export const RETRYABLE: RunStatus[] = ['failed', 'interrupted', 'stopped'];

/** The first sentence of an error, cut at 140 characters. The footer of a `Message` shows it; the panel shows the whole error. */
export function briefError(error: string | null, limit = BRIEF): string | null {
    const line = error
        ?.split('\n')
        .map((text) => text.trim())
        .find((text) => text !== '')
        ?.split(/ · |(?<=[.!?])\s+(?=\p{Lu})/u)
        .find((text) => text !== '');
    if (line === undefined) {
        return null;
    }

    const chars = Array.from(line);

    return chars.length > limit ? `${chars.slice(0, limit - 1).join('')}…` : line;
}

/** The refusal of the server in words, or the fallback when the answer has none, and whether the `Budget` is the reason. */
export function refusalOf(failure: unknown, fallback: string): { text: string; budget: boolean } {
    const data = (failure as { response?: { data?: string } }).response?.data;
    try {
        const refusal = JSON.parse(data ?? '') as { error?: string; budget_exhausted?: boolean };

        return { text: refusal.error ?? fallback, budget: refusal.budget_exhausted === true };
    } catch {
        return { text: fallback, budget: false };
    }
}

/** The last retry of each `Run` of the conversation, by the id of the `Run` it retries. A retry of a retry counts for the
 * first `Run` too. A deleted reply leaves its `Run` as if nobody had retried. */
export function retriesOf(messages: MessagePayload[]): Map<number, RunPayload> {
    const retries = new Map<number, RunPayload>();
    const retried = new Map<number, number>();
    for (const { run, deleted_at } of messages) {
        if (!run?.retry_of_id || deleted_at) {
            continue;
        }
        retried.set(run.id, run.retry_of_id);
        for (let first: number | undefined = run.retry_of_id; first !== undefined; first = retried.get(first)) {
            retries.set(first, run);
        }
    }

    return retries;
}

/** The end of a retry, for the footer of the `Run` it retries; `null` while it waits or runs. */
export function retryEnding(t: Translate, status: RunStatus, when: string): string | null {
    switch (status) {
        case 'completed':
            return t('run.retry_completed', { when });
        case 'failed':
            return t('run.retry_ended_failed', { when });
        case 'interrupted':
            return t('run.retry_ended_interrupted', { when });
        case 'stopped':
            return t('run.retry_ended_stopped', { when });
        default:
            return null;
    }
}

const DAY: Intl.DateTimeFormatOptions = { day: '2-digit', month: '2-digit', year: 'numeric' };
const CLOCK: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' };

/** The clock of a moment, with its date when it is not on the day of `reference`. */
export function clockOf(
    format: (moment: string, options: Intl.DateTimeFormatOptions) => string,
    moment: string,
    reference: string,
): string {
    const sameDay = format(moment, DAY) === format(reference, DAY);

    return format(moment, sameDay ? CLOCK : { day: '2-digit', month: '2-digit', ...CLOCK });
}

/** The name of the `Agent` that a "não rodou: Budget … esgotado" notice is about, in either language; `null` for any
 * other notice. The notice is only text, so its first word names the `Agent`. */
export function budgetNoticeAgent(body: string): string | null {
    return /^@(\S+) (?:não rodou|did not run): .*Budget/.exec(body)?.[1] ?? null;
}
