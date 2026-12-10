import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { auditChangeText, auditChanges, auditSentence, auditSentenceParts, cutText } from '@/lib/audit';
import { formatDate, useI18n } from '@/lib/i18n';
import { knownZone } from '@/lib/routines';
import type { AuditRow } from '@/types/audit';

type Props = {
    rows: AuditRow[];
    /** The zone of the `Workspace`, in which the moments read. */
    timeZone: string;
};

/** The rows of the "Auditoria": who changed what, when, and each field before and after. */
export default function AuditEntries({ rows, timeZone }: Props) {
    const { t, locale } = useI18n();
    const zone = knownZone(timeZone);

    return (
        <ul className="flex flex-col divide-y divide-line">
            {rows.map((row) => (
                <li key={row.id} className="flex flex-col gap-1 py-3 text-sm">
                    <div className="flex flex-wrap items-baseline justify-between gap-x-3">
                        <p className="min-w-0 break-words font-medium">
                            <AuditSentence row={row} />
                        </p>
                        <time dateTime={row.created_at} className="text-xs text-muted tabular-nums">
                            {formatDate(locale, row.created_at, {
                                dateStyle: 'short',
                                timeStyle: 'short',
                                timeZone: zone,
                            })}
                        </time>
                    </div>
                    {auditChanges(row).map((change) => (
                        <CutLine key={change.field} text={auditChangeText(t, locale, change)} />
                    ))}
                </li>
            ))}
        </ul>
    );
}

/** The sentence of a row. With a `href`, its name is a link to the page of the subject. */
function AuditSentence({ row }: { row: AuditRow }) {
    const { t } = useI18n();
    if (!row.href) {
        return auditSentence(t, row);
    }
    const { before, after } = auditSentenceParts(t, row);

    return (
        <>
            {before}
            <Link href={row.href} className="text-accent hover:underline">
                {row.subject_name}
            </Link>
            {after}
        </>
    );
}

/** One change. A long one reads cut, and "ver tudo" shows it whole. */
function CutLine({ text }: { text: string }) {
    const { t } = useI18n();
    const [open, setOpen] = useState(false);
    const { head, cut } = cutText(text);

    return (
        <p className="break-words text-muted">
            {cut && !open ? `${head}…` : text}
            {cut && (
                <>
                    {' '}
                    <button
                        type="button"
                        aria-expanded={open}
                        onClick={() => setOpen(!open)}
                        className="font-medium text-accent hover:underline"
                    >
                        {open ? t('audit.see_less') : t('audit.see_all')}
                    </button>
                </>
            )}
        </p>
    );
}
