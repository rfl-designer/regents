import { formatDate, formatNumber, type Key, type Locale, type Params, translate } from '@/lib/i18n';
import type { RunDetails, RunStatus, RunTriggerKind } from '@/types/runs';

export const STATUS_KEY: Record<RunStatus, Key> = {
    queued: 'run.queued',
    running: 'run.running',
    completed: 'run.status_completed',
    failed: 'run.failed',
    interrupted: 'run.status_interrupted',
    stopped: 'run.status_stopped',
};

export const TRIGGER_KEY: Record<RunTriggerKind, Key> = {
    message: 'run.trigger_message',
    task: 'run.trigger_task',
    firing: 'run.trigger_firing',
};

/** Seconds from the start to the end of a `Run`, between the two clocks that the panel shows; null while either is missing. */
export function durationSeconds(run: Pick<RunDetails, 'started_at' | 'finished_at'>): number | null {
    return run.started_at && run.finished_at
        ? Math.floor(Date.parse(run.finished_at) / 1000) - Math.floor(Date.parse(run.started_at) / 1000)
        : null;
}

/** The text in a block whose fence is longer than any run of backticks inside it, so the block closes at its end. */
function fenced(text: string): string {
    const longest = Math.max(0, ...(text.match(/`+/g) ?? []).map((ticks) => ticks.length));
    const fence = '`'.repeat(Math.max(3, longest + 1));

    return `${fence}\n${text}\n${fence}`;
}

/** The "Detalhes do `Run`" panel as text for an issue: one `Rótulo: valor` per line, the end of the `stderr` in a block. */
export function runDetailsText(locale: Locale, run: RunDetails, zone: string | undefined): string {
    const t = (key: Key, params?: Params) => translate(locale, key, params);
    const row = (key: Key, value: string) => `${t(key)}: ${value}`;
    const at = (moment: string | null) =>
        moment ? formatDate(locale, moment, { dateStyle: 'short', timeStyle: 'medium', timeZone: zone }) : '—';
    const seconds = durationSeconds(run);
    const stderr = run.stderr ? `${t('run.stderr')}:\n${fenced(run.stderr)}` : row('run.stderr', t('run.no_stderr'));

    return [
        row('run.status', t(STATUS_KEY[run.status])),
        row('run.trigger', t(TRIGGER_KEY[run.trigger])),
        row('run.agent', run.agent_name),
        row('run.device', run.device_name),
        `CLI: ${run.cli}`,
        row('run.model', run.model ?? '—'),
        row('run.triggered', at(run.triggered_at)),
        row('run.started', at(run.started_at)),
        row('run.finished', at(run.finished_at)),
        row('run.duration', seconds === null ? '—' : t('run.duration_seconds', { seconds })),
        row('run.exit_code', run.exit_code === null ? '—' : String(run.exit_code)),
        row('run.tokens_input', formatNumber(locale, run.tokens.input)),
        row('run.tokens_cache_write', formatNumber(locale, run.tokens.cache_write)),
        row('run.tokens_cache_read', formatNumber(locale, run.tokens.cache_read)),
        row('run.tokens_output', formatNumber(locale, run.tokens.output)),
        row('run.error', run.error ?? '—'),
        stderr,
    ].join('\n');
}
