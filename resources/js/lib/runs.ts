import type { Locale, Translate } from '@/lib/i18n';
import { toolKind, toolTarget } from '@/lib/tools';
import type { MessagePayload } from '@/types/messages';
import type { Part, PlanItem, RunPayload, RunStatus } from '@/types/runs';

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
/** The notice of a Mention of the `Maestro` while it has no `Device`, in pt or in en (`Notice::MaestroUnbound`). */
export function isMaestroUnboundNotice(body: string): boolean {
    return /^(?:Um Owner ou Admin precisa ligar o maestro a um|An Owner or Admin needs to bind the maestro to a) Device\.$/.test(
        body,
    );
}

export function budgetNoticeAgent(body: string): string | null {
    return /^@(\S+) (?:não rodou|did not run): .*Budget/.exec(body)?.[1] ?? null;
}

/** The `Message` of the newest `Run` in a conversation, which the "Run" tab of a `Task` follows. */
export function latestRun(messages: MessagePayload[]): MessagePayload | undefined {
    return messages.findLast((message) => message.run !== null && message.deleted_at === null);
}

/** "2:14", or "1:02:14" past an hour: how long a `Run` has run, from its start to `now`, in milliseconds. */
export function elapsed(startedAt: string, now: number): string {
    const seconds = Math.max(0, Math.floor((now - Date.parse(startedAt)) / 1000));
    const pad = (value: number) => String(value).padStart(2, '0');
    const [hours, minutes] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60];

    return hours > 0 ? `${hours}:${pad(minutes)}:${pad(seconds % 60)}` : `${minutes}:${pad(seconds % 60)}`;
}

/** A reply of an `Agent` as it reads: its texts, and between them the work (reasoning, tools, plan) that led to each one. */
export type Segment = { type: 'text'; index: number } | { type: 'work'; indexes: number[] };

/** The parts in order, each run of parts that are not text in one `work` segment. An empty text does not cut a run. */
export function groupParts(parts: Part[]): Segment[] {
    const segments: Segment[] = [];
    parts.forEach((part, index) => {
        if (part.type === 'unknown' || (part.type === 'text' && part.text.trim() === '')) {
            return;
        }
        if (part.type === 'text') {
            segments.push({ type: 'text', index });

            return;
        }
        const last = segments.at(-1);
        if (last?.type === 'work') {
            last.indexes.push(index);
        } else {
            segments.push({ type: 'work', indexes: [index] });
        }
    });

    return segments;
}

type Tool = Extract<Part, { type: 'tool' }>;

/** "Pensou, leu 2 arquivos e rodou 1 comando": the work of a segment in one sentence. A file read twice counts once. */
export function workSummary(parts: Part[], locale: Locale, t: Translate): string {
    const tools = parts.filter((part): part is Tool => part.type === 'tool');
    const ofKind = (kind: string | undefined) => tools.filter((tool) => toolKind(tool.name) === kind);
    const files = (kind: string) =>
        new Set(ofKind(kind).map((tool, index) => toolTarget(tool.input) ?? `#${index}`)).size;
    const counts = [
        { key: 'run.work_read', count: files('tool.read') },
        { key: 'run.work_search', count: ofKind('tool.search').length },
        { key: 'run.work_edit', count: files('tool.edit') },
        { key: 'run.work_command', count: ofKind('tool.command').length },
        {
            key: 'run.work_tool',
            count: tools.filter(
                (tool) =>
                    !['tool.read', 'tool.search', 'tool.edit', 'tool.command'].includes(toolKind(tool.name) ?? ''),
            ).length,
        },
    ] as const;
    const bits = [
        ...(parts.some((part) => part.type === 'reasoning') ? [t('run.work_thought')] : []),
        ...counts.filter(({ count }) => count > 0).map(({ key, count }) => t(key, { count })),
    ];
    const sentence =
        bits.length > 0 ? new Intl.ListFormat(locale, { type: 'conjunction' }).format(bits) : t('run.work_plan_only');

    return sentence.charAt(0).toUpperCase() + sentence.slice(1);
}

/** The last plan of a segment, the one that counts: each update of the plan is a new part. */
export function lastPlan(parts: Part[]): PlanItem[] | null {
    const plan = parts.findLast((part) => part.type === 'plan');

    return plan?.type === 'plan' ? plan.items : null;
}
