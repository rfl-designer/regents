import { useI18n } from '@/lib/i18n';
import { STATUS_KEY } from '@/lib/runDetails';
import type { RunStatus } from '@/types/runs';

const TONE: Record<RunStatus, string> = {
    queued: 'border-accent/40 bg-accent/10 text-accent',
    running: 'border-accent/40 bg-accent/10 text-accent',
    completed: 'border-line bg-canvas text-muted',
    failed: 'border-danger/40 bg-danger/10 text-danger',
    interrupted: 'border-(--warn-border) bg-(--warn-badge-bg) text-(--warn-fg)',
    stopped: 'border-(--warn-border) bg-(--warn-badge-bg) text-(--warn-fg)',
};

/** The status of a `Run` in the panel, the "Runs" tab and its totals: the same word and tone in each place. */
export default function RunStatusChip({ status, count }: { status: RunStatus; count?: string }) {
    const { t } = useI18n();

    return (
        <span
            className={`inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2 text-xs leading-5 font-medium ${TONE[status]}`}
        >
            {t(STATUS_KEY[status])}
            {count !== undefined && <span className="tabular-nums">{count}</span>}
        </span>
    );
}
