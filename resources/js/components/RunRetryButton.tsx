import { useHttp } from '@inertiajs/react';
import { useState } from 'react';

import { useI18n } from '@/lib/i18n';
import { refusalOf } from '@/lib/runs';

type Props = {
    /** The `retries` URL of the `Run`: a `POST` queues a new `Run` in the same conversation. */
    url: string;
    /** The look of the button where it sits; a link in the text by default. */
    className?: string;
};

const LINK = 'min-h-11 text-sm text-accent underline disabled:cursor-progress disabled:opacity-60';

/** "Reexecutar" for a `Run` that failed, was interrupted or was stopped. A refusal shows the reason the server gave. */
export default function RunRetryButton({ url, className = LINK }: Props) {
    const { t } = useI18n();
    const http = useHttp<object, unknown>();
    const [refusal, setRefusal] = useState<string | null>(null);

    const retry = () => {
        setRefusal(null);
        void http.post(url).catch((failure: unknown) => setRefusal(refusalOf(failure, t('run.retry_failed'))));
    };

    return (
        <>
            <button type="button" onClick={retry} disabled={http.processing} className={className}>
                {t('run.retry')}
            </button>
            {refusal && (
                <p role="alert" className="basis-full text-sm break-words text-danger">
                    {refusal}
                </p>
            )}
        </>
    );
}
