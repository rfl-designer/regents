import { useHttp } from '@inertiajs/react';
import { useState } from 'react';

import BudgetAdvice from '@/components/BudgetAdvice';
import { RetryIcon } from '@/components/Icons';
import { useI18n } from '@/lib/i18n';
import { refusalOf } from '@/lib/runs';

type Props = {
    /** The `retries` URL of the `Run`: a `POST` queues a new `Run` in the same conversation. */
    url: string;
    /** The page of the `Agent`, where its `Budget` changes after a refusal. */
    agentHref?: string;
    /** The look of the button where it sits. */
    className: string;
    /** Called once the server queued the new `Run`. */
    onQueued?: () => void;
};

/** "Reexecutar" for a `Run` that failed, was interrupted or was stopped. A refusal shows the reason the server gave. Once the
 * new `Run` is in the queue the button waits: the conversation shows the new attempt in its place. */
export default function RunRetryButton({ url, agentHref, className, onQueued }: Props) {
    const { t } = useI18n();
    const http = useHttp<object, unknown>();
    const [queued, setQueued] = useState(false);
    const [refusal, setRefusal] = useState<ReturnType<typeof refusalOf> | null>(null);
    const busy = http.processing || queued;

    const retry = () => {
        setRefusal(null);
        void http
            .post(url)
            .then(() => {
                setQueued(true);
                onQueued?.();
            })
            .catch((failure: unknown) => setRefusal(refusalOf(failure, t('run.retry_failed'))));
    };

    return (
        <>
            <button
                type="button"
                onClick={retry}
                disabled={busy}
                aria-busy={busy}
                className={`gap-1.5 aria-busy:animate-pulse ${className}`}
            >
                <RetryIcon />
                {busy ? t('run.retrying') : t('run.retry')}
            </button>
            {refusal && (
                <div className="flex basis-full flex-wrap items-center gap-x-3">
                    <p role="alert" className="text-sm break-words text-danger">
                        {refusal.text}
                    </p>
                    {refusal.budget && agentHref && (
                        <BudgetAdvice
                            agentHref={agentHref}
                            className="flex min-h-11 items-center text-sm font-medium text-accent underline decoration-accent/40 transition-colors duration-200 ease-ui hover:decoration-accent"
                        />
                    )}
                </div>
            )}
        </>
    );
}
