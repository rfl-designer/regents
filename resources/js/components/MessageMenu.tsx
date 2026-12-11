import { MoreIcon } from '@/components/Icons';
import { useI18n } from '@/lib/i18n';

const item =
    'flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm transition-colors duration-200 ease-ui hover:bg-canvas';

/** The action of a `Message` that the wide layout shows on hover. */
export const hoverAction =
    'min-h-11 rounded-lg px-2 text-xs text-muted transition-colors duration-200 ease-ui hover:text-ink max-lg:hidden pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100';

/** With a mouse on a wide screen, the hover actions float above the author line, so they add no height and hide no text. Until
 * they show they take no click: they lie over the end of the `Message` above. */
export const hoverBar =
    'lg:pointer-fine:absolute lg:pointer-fine:pointer-events-none lg:pointer-fine:group-hover:pointer-events-auto lg:pointer-fine:focus-within:pointer-events-auto lg:pointer-fine:-top-8 lg:pointer-fine:right-2 lg:pointer-fine:z-10 lg:pointer-fine:ml-0 lg:pointer-fine:w-max lg:pointer-fine:flex-nowrap lg:pointer-fine:rounded-lg lg:pointer-fine:border lg:pointer-fine:border-line lg:pointer-fine:bg-panel lg:pointer-fine:shadow-sm lg:pointer-fine:opacity-0 lg:pointer-fine:transition-opacity lg:pointer-fine:duration-200 lg:pointer-fine:ease-ui lg:pointer-fine:group-hover:opacity-100 lg:pointer-fine:focus-within:opacity-100';

/**
 * The "⋯" of a `Message` below `lg`, where there is no hover: it holds the actions that the wide layout shows on
 * hover. The 44px target overlaps the line of the author, so it adds no height to the `Message`.
 */
export default function MessageMenu({
    messageId,
    onReply,
    onMarkUnread,
    onEdit,
    onDelete,
}: {
    messageId: number;
    onReply?: () => void;
    onMarkUnread?: () => void;
    onEdit?: () => void;
    onDelete?: () => void;
}) {
    const { t } = useI18n();
    const id = `message-menu-${messageId}`;
    const run = (action: () => void) => {
        document.getElementById(id)?.hidePopover();
        action();
    };

    if (!onReply && !onMarkUnread && !onEdit && !onDelete) {
        return null;
    }

    return (
        <>
            <button
                type="button"
                popoverTarget={id}
                aria-label={t('message.actions')}
                style={{ anchorName: `--${id}` }}
                className="-my-3 -mr-2 ml-auto flex self-center size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink lg:hidden"
            >
                <MoreIcon />
            </button>
            <div
                id={id}
                popover="auto"
                aria-label={t('message.actions')}
                style={{ positionAnchor: `--${id}`, positionArea: 'bottom span-left' }}
                className="inset-auto m-0 w-56 rounded-xl border border-line bg-panel p-1 text-ink shadow-lg lg:hidden"
            >
                {onReply && (
                    <button type="button" onClick={() => run(onReply)} className={item}>
                        {t('message.reply')}
                    </button>
                )}
                {onMarkUnread && (
                    <button type="button" onClick={() => run(onMarkUnread)} className={item}>
                        {t('message.mark_unread')}
                    </button>
                )}
                {onEdit && (
                    <button type="button" onClick={() => run(onEdit)} className={item}>
                        {t('message.edit')}
                    </button>
                )}
                {onDelete && (
                    <button type="button" onClick={() => run(onDelete)} className={`${item} text-danger`}>
                        {t('message.delete')}
                    </button>
                )}
            </div>
        </>
    );
}
