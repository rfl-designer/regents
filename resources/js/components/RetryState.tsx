import { CheckIcon } from '@/components/Icons';
import { formatDate, useI18n } from '@/lib/i18n';
import { clockOf, retryEnding } from '@/lib/runs';
import type { LastRetry } from '@/types/runs';

type Props = {
    retry: Pick<LastRetry, 'status' | 'finished_at'>;
    /** The zone of the clock; without it, the one of the browser. */
    zone?: string;
};

/** How the last retry of a `Run` goes: "Reexecutando…", then "Nova tentativa concluída · 20:28". */
export default function RetryState({ retry, zone }: Props) {
    const { t, locale } = useI18n();
    const when = retry.finished_at
        ? clockOf(
              (moment, options) => formatDate(locale, moment, { ...options, timeZone: zone }),
              retry.finished_at,
              new Date().toISOString(),
          )
        : '';
    const ending = retryEnding(t, retry.status, when);

    return (
        <p
            role="status"
            className={`flex items-center gap-1.5 text-sm tabular-nums ${ending === null ? 'animate-pulse text-muted' : ''}`}
        >
            {retry.status === 'completed' && <CheckIcon />}
            {ending ?? t('run.retry_running')}
        </p>
    );
}
