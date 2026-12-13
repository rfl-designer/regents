import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { auditChanges, auditChangeTexts, auditSentence, auditSentenceParts, auditVia, cutText } from '@/lib/audit';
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
        <ul className="flex max-w-4xl flex-col divide-y divide-line">
            {rows.map((row) => (
                <li key={row.id} className="flex flex-col gap-1 py-3 text-sm">
                    <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between sm:gap-x-3">
                        <AuditSentence row={row} />
                        <time dateTime={row.created_at} className="shrink-0 text-xs text-muted tabular-nums">
                            {formatDate(locale, row.created_at, {
                                dateStyle: 'short',
                                timeStyle: 'short',
                                timeZone: zone,
                            })}
                        </time>
                    </div>
                    {auditChanges(row).flatMap((change) =>
                        auditChangeTexts(t, locale, change, zone).map((text, side) => (
                            <CutLine key={`${change.field}-${side}`} text={text} />
                        )),
                    )}
                </li>
            ))}
        </ul>
    );
}

/** The sentence of a row. With a `href`, the whole sentence links to the page of the subject, its name in the link color. */
function AuditSentence({ row }: { row: AuditRow }) {
    const { t } = useI18n();
    const via = auditVia(t, row);
    // The `Maestro` that acted for the author reads apart from the sentence, in muted words, so an `Owner` finds it.
    const through = via && <span className="block font-normal text-muted">{via}</span>;
    if (!row.href) {
        return (
            <div className="min-w-0 break-words">
                <p className="font-medium">{auditSentence(t, row, undefined, false)}</p>
                {through}
            </div>
        );
    }
    const { before, after } = auditSentenceParts(t, row);

    return (
        <div className="min-w-0">
            <Link href={row.href} className="group flex min-h-11 min-w-0 items-center break-words font-medium">
                <span>
                    {before}
                    <span className="text-accent group-hover:underline">{row.subject_name}</span>
                    {after}
                </span>
            </Link>
            {through}
        </div>
    );
}

/** One change. A long one reads cut in the middle, and "ver tudo" shows it whole. */
function CutLine({ text }: { text: string }) {
    const { t } = useI18n();
    const [open, setOpen] = useState(false);
    const { short, cut } = cutText(text);
    const whole = open || !cut;
    const lines = whole && text.includes('\n');
    // The bar keeps a text of several lines apart from the next value.
    const block = lines ? 'border-l-2 border-line pl-3' : '';
    // "Instruções, antes: " gets its own line and stays out of a selection, so the copy is the value alone.
    const label = lines ? text.slice(0, text.indexOf(': ') + 2) : '';

    return (
        <div className="flex flex-col items-start">
            <p className={`[overflow-wrap:anywhere] text-muted ${whole ? 'whitespace-pre-wrap' : ''} ${block}`}>
                {label && <span className="block select-none">{label}</span>}
                {(open ? text : short).slice(label.length)}
            </p>
            {cut && (
                <button
                    type="button"
                    aria-expanded={open}
                    onClick={() => setOpen(!open)}
                    className="min-h-11 font-medium text-accent hover:underline"
                >
                    {open ? t('audit.see_less') : t('audit.see_all')}
                </button>
            )}
        </div>
    );
}
