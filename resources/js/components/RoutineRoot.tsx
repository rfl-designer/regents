import { Link, usePage } from '@inertiajs/react';
import { memo, useState } from 'react';

import MessageBody from '@/components/MessageBody';
import { ThreadLink, ThreadReply } from '@/components/ThreadLink';
import { useI18n } from '@/lib/i18n';
import type { MessagePayload, RoutineAuthor, ThreadSummary } from '@/types/messages';
import type { Shell } from '@/types/shell';

export function ClockIcon({ size = 20 }: { size?: number }) {
    return (
        <svg
            aria-hidden="true"
            width={size}
            height={size}
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <circle cx="12" cy="12" r="9" />
            <path d="M12 7v5l3 2" />
        </svg>
    );
}

/** The root `Message` of a `Firing`: "Routine · name", who created it, and the instruction folded to 3 lines. */
export default memo(function RoutineRoot({
    message,
    author,
    thread = null,
    onOpenThread,
}: {
    message: MessagePayload;
    author: RoutineAuthor;
    thread?: ThreadSummary | null;
    onOpenThread?: (messageId: number) => void;
}) {
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const [open, setOpen] = useState(false);
    const long = message.body.length > 160 || message.body.split('\n').length > 3;

    return (
        <li
            id={`message-${message.id}`}
            className="group grid scroll-mt-4 grid-cols-[auto_minmax(0,1fr)] gap-x-3 rounded-lg px-2 py-1.5 sm:grid-cols-[auto_minmax(0,1fr)_auto]"
        >
            <span className="flex size-9 items-center justify-center rounded-full border border-line text-muted">
                <ClockIcon />
            </span>
            <div className="min-w-0 flex-1">
                <p className="text-sm font-semibold">
                    {author.routine_id === null ? (
                        <span>{t('routine_root.deleted', { name: author.name })}</span>
                    ) : (
                        <Link
                            href={`/workspaces/${shell.workspace.id}/routines/${author.routine_id}`}
                            className="hover:underline"
                        >
                            {t('routine_root.title', { name: author.name })}
                        </Link>
                    )}
                </p>
                {author.creator_name && (
                    <p className="text-xs text-muted">{t('routine_root.created_by', { name: author.creator_name })}</p>
                )}
                <div className={open ? undefined : 'line-clamp-3'}>
                    <MessageBody body={message.body} />
                </div>
                {long && (
                    <button
                        type="button"
                        aria-expanded={open}
                        onClick={() => setOpen(!open)}
                        className="-ml-2 min-h-11 rounded-lg px-2 text-sm text-accent hover:underline"
                    >
                        {open ? t('routine_root.show_less') : t('routine_root.show_all')}
                    </button>
                )}
                {thread && onOpenThread && <ThreadLink messageId={message.id} thread={thread} onOpen={onOpenThread} />}
            </div>
            <div className="col-start-2 -ml-2 flex flex-wrap sm:col-start-3 sm:row-start-1 sm:ml-0 sm:flex-col sm:items-end sm:self-start">
                {!thread && onOpenThread && <ThreadReply messageId={message.id} onOpen={onOpenThread} />}
            </div>
        </li>
    );
});
