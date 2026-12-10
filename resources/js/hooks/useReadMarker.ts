import { useHttp } from '@inertiajs/react';
import { useCallback, useEffect, useRef } from 'react';

import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import type { RunPayload } from '@/types/runs';
import type { ConversationKind } from '@/types/shell';

export type ReadMarkerState = {
    channel_id: number;
    kind: ConversationKind;
    sequence: number | null;
    message_id: number | null;
    unread_count: number;
};

type Marker = { sequence: number | null; message_id: number | null };

/** The conversations open in this tab (a page and its `Thread`), so the sidebar knows whether a new `Message` gets read at once. */
const open = new Map<number, () => boolean>();

/** Whether this tab moves the `ReadMarker` of `channelId` past a `Message` as soon as it arrives. */
export function advancesNow(channelId: number): boolean {
    return open.get(channelId)?.() ?? false;
}

// `flex-col-reverse` puts the end at `scrollTop` 0 and earlier `Message`s at negative values.
const atEnd = (list: HTMLElement | null) => list !== null && Math.abs(list.scrollTop) < 2;

/**
 * Moves the `ReadMarker` of the open `Channel` to its last `Message` while the tab has focus and the
 * list is at the end. It pauses after "Marcar como não lida" here, or when another tab moves the
 * marker back, until the conversation opens again or the `Member` publishes in it.
 */
export function useReadMarker(
    channelUrl: string,
    channelId: number,
    lastMessageId: number | undefined,
    initial: Marker | null,
) {
    const list = useRef<HTMLElement | null>(null);
    const paused = useRef(false);
    const known = useRef(initial?.sequence ?? 0);
    const sentFor = useRef(initial?.message_id ?? null);
    const lastId = useRef(lastMessageId);
    lastId.current = lastMessageId;
    // `useHttp` returns a new object on every render; the ref keeps the callbacks below stable.
    const requests = {
        advance: useHttp<object, ReadMarkerState>(),
        unread: useHttp<object, ReadMarkerState>(),
    };
    const http = useRef(requests);
    http.current = requests;

    const advance = useCallback(() => {
        const id = lastId.current;
        if (
            paused.current ||
            id === undefined ||
            id === sentFor.current ||
            !document.hasFocus() ||
            !atEnd(list.current)
        ) {
            return;
        }
        sentFor.current = id;
        http.current.advance.transform(() => ({ message_id: id }));
        http.current.advance.put(`${channelUrl}/read-marker`).catch(() => {
            sentFor.current = null;
        });
    }, [channelUrl]);

    useEffect(() => {
        open.set(channelId, () => !paused.current && document.hasFocus() && atEnd(list.current));
        window.addEventListener('focus', advance);

        return () => {
            open.delete(channelId);
            window.removeEventListener('focus', advance);
        };
    }, [channelId, advance]);

    useEffect(advance, [advance, lastMessageId]);

    useStreamEvent<ReadMarkerState>('read_marker.updated', (marker) => {
        if (marker.channel_id !== channelId) {
            return;
        }
        if ((marker.sequence ?? 0) < known.current) {
            paused.current = true;
        }
        known.current = marker.sequence ?? 0;
        sentFor.current = marker.message_id;
    });

    // The reply of a `Run` exists, empty, before its text: the marker goes again when the `Run` ends, so the server
    // knows the text was seen and sends no push of it.
    useStreamEvent<RunPayload>('run.updated', (run) => {
        if (
            run.channel_id === channelId &&
            run.message_id === lastId.current &&
            !['queued', 'running'].includes(run.status)
        ) {
            sentFor.current = null;
            advance();
        }
    });

    /** Attach to the scrolling list of `Message`s. */
    const track = useCallback(
        (element: HTMLElement | null) => {
            list.current?.removeEventListener('scroll', advance);
            list.current = element;
            element?.addEventListener('scroll', advance, { passive: true });
        },
        [advance],
    );

    const markUnread = useCallback(
        (messageId: number) => {
            paused.current = true;
            http.current.unread.transform(() => ({ message_id: messageId }));
            http.current.unread.post(`${channelUrl}/unread`).catch(() => {});
        },
        [channelUrl],
    );

    /** The `Member` published here: the server already moved the marker, and this tab reads again. */
    const resume = useCallback(() => {
        paused.current = false;
    }, []);

    return { track, markUnread, resume };
}
