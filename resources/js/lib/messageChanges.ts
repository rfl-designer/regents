import type { MessageChange, MessagePayload } from '@/types/messages';

/**
 * `message` with what an edit or a deletion changed. A deletion is final. An edit applies unless the `Message` the page
 * holds is already newer (a reload that came after the event).
 */
export function applyChange(message: MessagePayload, change: MessageChange | undefined): MessagePayload {
    if (!change || message.deleted_at) {
        return message;
    }
    const newer = change.edited_at !== null && (message.edited_at === null || change.edited_at >= message.edited_at);
    if (!change.deleted_at && !newer) {
        return message;
    }

    return {
        ...message,
        body: change.body,
        edited_at: change.edited_at,
        deleted_at: change.deleted_at,
        attachments: change.attachments,
    };
}
