import { type KeyboardEvent, useEffect, useState } from 'react';

type Props = {
    channelId: number;
    channelName: string;
    onSend: (message: { client_id: string; body: string }) => void;
};

export default function Composer({ channelId, channelName, onSend }: Props) {
    const draftKey = `regents:draft:${channelId}`;
    const [text, setText] = useState('');

    useEffect(() => {
        setText(readDraft(draftKey));
    }, [draftKey]);

    const change = (value: string) => {
        setText(value);
        writeDraft(draftKey, value);
    };

    // Reads the textarea itself: a fast second Enter sees it already empty and sends nothing.
    const send = (value: string) => {
        if (value.trim() === '') {
            return;
        }
        change('');
        onSend({ client_id: crypto.randomUUID(), body: value });
    };

    const keyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
        if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
            event.preventDefault();
            send(event.currentTarget.value);
        }
    };

    return (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                send(text);
            }}
            className="flex items-end gap-2 border-t border-line p-2 min-[821px]:p-4"
        >
            <textarea
                value={text}
                onChange={(event) => change(event.target.value)}
                onKeyDown={keyDown}
                rows={1}
                maxLength={40_000}
                aria-label={`Mensagem para #${channelName}`}
                placeholder={`Mensagem para #${channelName}`}
                className="field-sizing-content max-h-48 min-h-11 flex-1 resize-none rounded-lg border border-line bg-panel px-3 py-2.5 text-sm outline-none focus:border-accent"
            />
            <button
                type="submit"
                className="min-h-11 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent disabled:opacity-50"
                disabled={text.trim() === ''}
            >
                Enviar
            </button>
        </form>
    );
}

function readDraft(key: string): string {
    try {
        return localStorage.getItem(key) ?? '';
    } catch {
        return '';
    }
}

function writeDraft(key: string, value: string) {
    try {
        if (value === '') {
            localStorage.removeItem(key);
        } else {
            localStorage.setItem(key, value);
        }
    } catch {
        // Without storage the draft lives only in the page.
    }
}
