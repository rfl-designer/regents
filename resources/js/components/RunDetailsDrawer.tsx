import { useHttp } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import { drawerClass } from '@/components/AgentFormParts';
import CliChip from '@/components/CliChip';
import RunRetryButton from '@/components/RunRetryButton';
import { formatDate, formatNumber, type Key, useI18n } from '@/lib/i18n';
import { knownZone } from '@/lib/routines';
import type { RunDetails, RunStatus, RunTriggerKind } from '@/types/runs';

type Props = {
    /** The `Run` in its conversation: `<channel>/runs/<run>`. Only a reader of the conversation gets an answer. */
    url: string;
    /** The zone of the `Workspace`, in which the times read. */
    timeZone: string;
    onClose: () => void;
};

const STATUS: Record<RunStatus, Key> = {
    queued: 'run.queued',
    running: 'run.running',
    completed: 'run.status_completed',
    failed: 'run.failed',
    interrupted: 'run.status_interrupted',
    stopped: 'run.status_stopped',
};

/** The `Run`s that "Reexecutar" retries: the ones that did not complete. */
const RETRYABLE: RunStatus[] = ['failed', 'interrupted', 'stopped'];

const TRIGGER: Record<RunTriggerKind, Key> = {
    message: 'run.trigger_message',
    task: 'run.trigger_task',
    firing: 'run.trigger_firing',
};

function Row({ label, children }: { label: string; children: ReactNode }) {
    return (
        <>
            <dt className="text-muted">{label}</dt>
            <dd className="min-w-0 break-words tabular-nums">{children}</dd>
        </>
    );
}

/** The "Detalhes do `Run`" panel of a `Message` of an `Agent`: the trigger, the `Device`, the CLI, the times, the tokens and
 * the end of the `stderr`, which only the readers of the conversation get. */
export default function RunDetailsDrawer({ url, timeZone, onClose }: Props) {
    const { t, locale } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const http = useHttp<object, { run: RunDetails }>();
    const [run, setRun] = useState<RunDetails | null>(null);
    const [unavailable, setUnavailable] = useState(false);

    useEffect(() => {
        dialog.current?.showModal();
        void http.get(url).then((response) => {
            if (response) {
                setRun(response.run);
            } else {
                setUnavailable(true);
            }
        });
    }, [url]);

    const zone = knownZone(timeZone);
    const when = (moment: string) =>
        formatDate(locale, moment, { dateStyle: 'short', timeStyle: 'medium', timeZone: zone });
    const seconds =
        run?.started_at && run.finished_at
            ? Math.round((Date.parse(run.finished_at) - Date.parse(run.started_at)) / 1000)
            : null;

    return (
        <dialog ref={dialog} aria-labelledby="run-details-title" onClose={onClose} className={drawerClass}>
            <div className="flex flex-col gap-4">
                <div className="flex items-start justify-between gap-2">
                    <h2 id="run-details-title" className="min-w-0 font-display text-lg font-semibold">
                        {t('run.details_title')}
                    </h2>
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="min-h-11 shrink-0 rounded-lg px-3 text-sm text-muted hover:text-ink"
                    >
                        {t('common.close')}
                    </button>
                </div>
                {run === null ? (
                    <p className="text-sm text-muted">{unavailable ? t('run.details_unavailable') : '…'}</p>
                ) : (
                    <>
                        <p className="text-sm font-medium">{t(STATUS[run.status])}</p>
                        <dl className="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-2 text-sm">
                            <Row label={t('run.trigger')}>{t(TRIGGER[run.trigger])}</Row>
                            <Row label={t('run.device')}>{run.device_name}</Row>
                            <Row label="CLI">
                                <CliChip cli={run.cli} />
                            </Row>
                            <Row label={t('run.model')}>{run.model ?? '—'}</Row>
                            <Row label={t('run.triggered')}>{when(run.triggered_at)}</Row>
                            <Row label={t('run.started')}>{run.started_at ? when(run.started_at) : '—'}</Row>
                            <Row label={t('run.finished')}>{run.finished_at ? when(run.finished_at) : '—'}</Row>
                            <Row label={t('run.duration')}>
                                {seconds === null ? '—' : t('run.duration_seconds', { seconds })}
                            </Row>
                            <Row label={t('run.exit_code')}>{run.exit_code ?? '—'}</Row>
                            <Row label={t('run.tokens_input')}>{formatNumber(locale, run.tokens.input)}</Row>
                            <Row label={t('run.tokens_cache_write')}>
                                {formatNumber(locale, run.tokens.cache_write)}
                            </Row>
                            <Row label={t('run.tokens_cache_read')}>{formatNumber(locale, run.tokens.cache_read)}</Row>
                            <Row label={t('run.tokens_output')}>{formatNumber(locale, run.tokens.output)}</Row>
                        </dl>
                        {run.error && (
                            <p className="text-sm break-words text-danger">
                                <span className="text-muted">{t('run.error')}: </span>
                                {run.error}
                            </p>
                        )}
                        <div className="flex flex-col gap-1">
                            <h3 className="text-sm font-medium">{t('run.stderr')}</h3>
                            {run.stderr ? (
                                <pre className="max-h-80 overflow-auto rounded-lg bg-canvas p-3 font-mono text-xs break-words whitespace-pre-wrap">
                                    {run.stderr}
                                </pre>
                            ) : (
                                <p className="text-sm text-muted">{t('run.no_stderr')}</p>
                            )}
                        </div>
                        {RETRYABLE.includes(run.status) && <RunRetryButton url={`${url}/retries`} />}
                    </>
                )}
            </div>
        </dialog>
    );
}
