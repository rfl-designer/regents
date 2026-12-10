import { MoreIcon } from '@/components/Icons';

const item =
    'flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm transition-colors duration-200 ease-ui hover:bg-canvas';

/**
 * The "⋯" of a `Message` below `lg`, where there is no hover: it holds the actions that the wide layout shows on
 * hover. The 44px target overlaps the line of the author, so it adds no height to the `Message`.
 */
/** The action of a `Message` that the wide layout shows on hover. */
export const hoverAction =
    'min-h-11 rounded-lg px-2 text-xs text-muted transition-colors duration-200 ease-ui hover:text-ink max-lg:hidden pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100';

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
                aria-label="Ações da Message"
                style={{ anchorName: `--${id}` }}
                className="-my-3 -mr-2 ml-auto flex self-center size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink lg:hidden"
            >
                <MoreIcon />
            </button>
            <div
                id={id}
                popover="auto"
                aria-label="Ações da Message"
                style={{ positionAnchor: `--${id}`, positionArea: 'bottom span-left' }}
                className="inset-auto m-0 w-56 rounded-xl border border-line bg-panel p-1 text-ink shadow-lg lg:hidden"
            >
                {onReply && (
                    <button type="button" onClick={() => run(onReply)} className={item}>
                        Responder em Thread
                    </button>
                )}
                {onMarkUnread && (
                    <button type="button" onClick={() => run(onMarkUnread)} className={item}>
                        Marcar como não lida
                    </button>
                )}
                {onEdit && (
                    <button type="button" onClick={() => run(onEdit)} className={item}>
                        Editar
                    </button>
                )}
                {onDelete && (
                    <button type="button" onClick={() => run(onDelete)} className={`${item} text-danger`}>
                        Apagar
                    </button>
                )}
            </div>
        </>
    );
}
