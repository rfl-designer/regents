import { useI18n } from '@/lib/i18n';

/** A read that failed: what is missing, and "Tentar de novo". */
export default function ReadFailure({ text, onRetry }: { text: string; onRetry: () => void }) {
    const { t } = useI18n();

    return (
        <div className="flex flex-wrap items-center gap-x-3 text-sm">
            <p role="alert" className="text-danger">
                {text}
            </p>
            <button
                type="button"
                onClick={onRetry}
                className="min-h-11 font-medium text-accent underline decoration-accent/40 transition-colors duration-200 ease-ui hover:decoration-accent"
            >
                {t('common.try_again')}
            </button>
        </div>
    );
}
