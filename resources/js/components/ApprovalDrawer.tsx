import { useEffect, useRef } from 'react';

import { drawerClass } from '@/components/AgentFormParts';
import ApprovalCard from '@/components/ApprovalCard';
import { closeOnBackdrop, ownClose } from '@/lib/dialogs';
import { useI18n } from '@/lib/i18n';
import type { ApprovalPayload } from '@/types/approvals';

type Props = {
    approval: ApprovalPayload | null;
    onClose: () => void;
    onDecided?: (approval: ApprovalPayload) => void;
};

/** The request outside any `Channel` the `Member` sees: the card alone, with the `Agent` and the `Channel` when it has one. */
export default function ApprovalDrawer({ approval, onClose, onDecided }: Props) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const open = approval !== null;

    useEffect(() => {
        const element = dialog.current;
        if (open && element && !element.open) {
            element.showModal();
        }
        if (!open && element?.open) {
            element.close();
        }
    }, [open]);

    return (
        <dialog
            ref={dialog}
            aria-labelledby="approval-drawer-title"
            onClose={ownClose(onClose)}
            {...closeOnBackdrop}
            className={drawerClass}
        >
            {approval && (
                <div className="flex flex-col gap-3">
                    <div className="flex items-start justify-between gap-2">
                        <h2 id="approval-drawer-title" className="min-w-0 font-display text-lg font-semibold">
                            <span className="break-words">@{approval.agent.name}</span>
                            <span className="block text-sm font-normal text-muted">{approval.conversation_label}</span>
                        </h2>
                        <button
                            type="button"
                            onClick={() => dialog.current?.close()}
                            className="min-h-11 shrink-0 rounded-lg px-3 text-sm text-muted hover:text-ink"
                        >
                            {t('common.close')}
                        </button>
                    </div>
                    <ApprovalCard approval={approval} onDecided={onDecided} />
                </div>
            )}
        </dialog>
    );
}
