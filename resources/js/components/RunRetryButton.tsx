import { useHttp } from '@inertiajs/react';
import { useState } from 'react';

import { RetryIcon } from '@/components/Icons';
import { useI18n } from '@/lib/i18n';
import { refusalOf } from '@/lib/runs';

type Props = {
    /** The `retries` URL of the `Run`: a `POST` queues a new `Run` in the same conversation. */
    url: string;
    /** The look of the button where it sits. */
    className: string;
    /** Called once the server queued the new `Run`. */
    onQueued?: () => void;
};

/** "Reexecutar" for a `Run` that failed, was interrupted or was stopped. A refusal shows the reason the server gave. */
export default function RunRetryButton({ url, className, onQueued }: Props) {
    const { t } = useI18n();
    const http = useHttp<object, unknown>();
    const [refusal, setRefusal] = useState<string | null>(null);

    const retry = () => {
        setRefusal(null);
        void http
            .post(url)
            .then(() => onQueued?.())
            .catch((failure: unknown) => setRefusal(refusalOf(failure, t('run.retry_failed'))));
    };

    return (
        <>
            <button
                type="button"
                onClick={retry}
                disabled={http.processing}
                aria-busy={http.processing}
                className={`gap-1.5 aria-busy:animate-pulse ${className}`}
            >
                <RetryIcon />
                {http.processing ? t('run.retrying') : t('run.retry')}
            </button>
            {refusal && (
                <p role="alert" className="basis-full text-sm break-words text-danger">
                    {refusal}
                </p>
            )}
        </>
    );
}
