import { type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';

import MentionAutocomplete, {
    applyMention,
    findMention,
    MENTION_LIST_ID,
    type MemberMention,
    type MentionOption,
    mentionMatches,
    optionId,
} from '@/components/MentionAutocomplete';
import type { ChannelAgent } from '@/types/agents';

type Props = {
    draftKey: string;
    placeholder: string;
    agents: ChannelAgent[];
    /** The other `Member`s of the conversation, offered next to the `Agent`s. */
    members?: MemberMention[];
    /** Turns on the `@` autocomplete: off in a `DirectMessage`, where no mention is read. */
    mentions?: boolean;
    hint?: string | null;
    onSend: (message: { client_id: string; body: string }) => void;
};

export default function Composer({
    draftKey,
    placeholder,
    agents,
    members = [],
    mentions = true,
    hint = null,
    onSend,
}: Props) {
    const [text, setText] = useState('');
    const field = useRef<HTMLTextAreaElement>(null);
    const [cursor, setCursor] = useState(0);
    const [active, setActive] = useState(0);
    const [closedAt, setClosedAt] = useState<number | null>(null);
    const nextCursor = useRef<number | null>(null);

    const mention = mentions ? findMention(text, cursor) : null;
    const matches = mention && mention.start !== closedAt ? mentionMatches(agents, members, mention) : [];
    const selected = matches[Math.min(active, matches.length - 1)];

    useLayoutEffect(() => {
        if (nextCursor.current !== null) {
            field.current?.setSelectionRange(nextCursor.current, nextCursor.current);
            nextCursor.current = null;
        }
    }, [text]);

    const pick = (option: MentionOption) => {
        if (!mention) {
            return;
        }
        const next = applyMention(text, cursor, mention, option.insert);
        nextCursor.current = next.cursor;
        setCursor(next.cursor);
        change(next.text);
        field.current?.focus();
    };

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
        if (selected && !event.nativeEvent.isComposing) {
            const move = { ArrowDown: 1, ArrowUp: -1 }[event.key];
            if (move) {
                event.preventDefault();
                setActive((matches.indexOf(selected) + move + matches.length) % matches.length);
                return;
            }
            if (event.key === 'Enter' || event.key === 'Tab') {
                event.preventDefault();
                pick(selected);
                return;
            }
            if (event.key === 'Escape') {
                event.preventDefault();
                setClosedAt(mention?.start ?? null);
                return;
            }
        }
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
            className="relative flex flex-col gap-1.5 border-t border-line p-2 min-[821px]:p-4"
        >
            <div className="flex items-end gap-2">
                {selected && <MentionAutocomplete matches={matches} active={matches.indexOf(selected)} onPick={pick} />}
                <textarea
                    ref={field}
                    value={text}
                    onChange={(event) => {
                        setCursor(event.target.selectionStart);
                        setActive(0);
                        change(event.target.value);
                    }}
                    onSelect={(event) => setCursor(event.currentTarget.selectionStart)}
                    onKeyDown={keyDown}
                    role="combobox"
                    aria-expanded={selected !== undefined}
                    aria-controls={selected ? MENTION_LIST_ID : undefined}
                    aria-autocomplete="list"
                    aria-activedescendant={selected ? optionId(selected) : undefined}
                    rows={1}
                    maxLength={40_000}
                    aria-label={placeholder}
                    placeholder={placeholder}
                    className="field-sizing-content max-h-48 min-h-11 flex-1 resize-none rounded-lg border border-line bg-panel px-3 py-2.5 text-sm outline-none focus:border-accent"
                />
                <button
                    type="submit"
                    className="min-h-11 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent disabled:opacity-50"
                    disabled={text.trim() === ''}
                >
                    Enviar
                </button>
            </div>
            {hint && <p className="px-1 text-xs text-muted">{hint}</p>}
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
