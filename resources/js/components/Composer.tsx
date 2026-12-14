import { type ClipboardEvent, type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';

import { PaperclipIcon } from '@/components/Icons';

import MentionAutocomplete, {
    applyMention,
    findMention,
    MENTION_LIST_ID,
    type MemberMention,
    type MentionOption,
    mentionMatches,
    optionId,
} from '@/components/MentionAutocomplete';
import type { Suggestion } from '@/components/Onboarding';
import { type Upload, useAttachments } from '@/hooks/useAttachments';
import { formatSize, namePasted } from '@/lib/attachments';
import { useI18n } from '@/lib/i18n';
import type { ChannelAgent } from '@/types/agents';
import type { OutgoingMessage } from '@/types/messages';

type Props = {
    draftKey: string;
    placeholder: string;
    agents: ChannelAgent[];
    /** The other `Member`s of the conversation, offered next to the `Agent`s. */
    members?: MemberMention[];
    /** Turns on the `@` autocomplete: off in a `DirectMessage`, where no mention is read. */
    mentions?: boolean;
    hint?: string | null;
    /** The upload route of the conversation; without it the `Composer` takes no files. */
    uploadUrl?: string;
    /** A `Message` ready to write, as a chip above the field. */
    suggestion?: Suggestion | null;
    onSend: (message: OutgoingMessage) => void;
};

export default function Composer({
    draftKey,
    placeholder,
    agents,
    members = [],
    mentions = true,
    hint = null,
    uploadUrl,
    suggestion = null,
    onSend,
}: Props) {
    const { t } = useI18n();
    const [text, setText] = useState('');
    const field = useRef<HTMLTextAreaElement>(null);
    const [cursor, setCursor] = useState(0);
    const [active, setActive] = useState(0);
    const [closedAt, setClosedAt] = useState<number | null>(null);
    const nextCursor = useRef<number | null>(null);
    const form = useRef<HTMLFormElement>(null);
    const picker = useRef<HTMLInputElement>(null);
    const files = useAttachments(uploadUrl ?? null, draftKey);
    const [dragging, setDragging] = useState(false);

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

    const [sent, setSent] = useState(false);
    const suggest = (value: string) => {
        nextCursor.current = value.length;
        change(value);
        field.current?.focus();
    };
    const wanted = suggestion?.wanted ?? null;
    useEffect(() => {
        if (!suggestion || wanted === null) {
            return;
        }
        field.current?.focus();
        // A draft is never replaced.
        if (wanted === 'fill' && readDraft(draftKey).trim() === '') {
            suggest(suggestion.text);
        }
        suggestion.onConsumed();
    }, [wanted, draftKey]);

    // The whole conversation takes a drop: the area around the form, not only the form.
    useEffect(() => {
        const area = form.current?.parentElement;
        if (!area || !files.enabled) {
            return;
        }
        const hasFiles = (event: DragEvent) => event.dataTransfer?.types.includes('Files') ?? false;
        const over = (event: DragEvent) => {
            if (hasFiles(event)) {
                event.preventDefault();
                setDragging(true);
            }
        };
        const leave = (event: DragEvent) => {
            if (!area.contains(event.relatedTarget as Node | null)) {
                setDragging(false);
            }
        };
        const drop = (event: DragEvent) => {
            if (hasFiles(event)) {
                event.preventDefault();
                setDragging(false);
                files.add([...(event.dataTransfer?.files ?? [])]);
            }
        };
        area.addEventListener('dragenter', over);
        area.addEventListener('dragover', over);
        area.addEventListener('dragleave', leave);
        area.addEventListener('drop', drop);

        return () => {
            area.removeEventListener('dragenter', over);
            area.removeEventListener('dragover', over);
            area.removeEventListener('dragleave', leave);
            area.removeEventListener('drop', drop);
        };
    }, [files.add, files.enabled]);

    const paste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
        const at = new Date();
        const pasted = [...event.clipboardData.files].map((file, index) => namePasted(file, at, index));
        if (files.enabled && pasted.length > 0) {
            event.preventDefault();
            files.add(pasted);
        }
    };

    // Reads the textarea itself: a fast second Enter sees it already empty and sends nothing.
    const send = (value: string) => {
        if (files.busy || (value.trim() === '' && files.ids.length === 0)) {
            return;
        }
        const attachment_ids = files.ids;
        change('');
        files.reset();
        setSent(true);
        onSend({ client_id: crypto.randomUUID(), body: value, attachment_ids });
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
            ref={form}
            className={`relative flex flex-col gap-1.5 border-t border-line p-2 min-[821px]:p-4 ${dragging ? 'bg-accent/10 outline-2 -outline-offset-2 outline-accent outline-dashed' : ''}`}
        >
            {dragging && <p className="px-1 text-sm font-semibold text-accent">{t('composer.drop')}</p>}
            {files.uploads.length > 0 && (
                <ul aria-label={t('composer.files')} className="flex max-h-[30dvh] flex-col gap-1 overflow-y-auto">
                    {files.uploads.map((upload) => (
                        <UploadRow key={upload.key} upload={upload} onRemove={() => files.remove(upload.key)} />
                    ))}
                </ul>
            )}
            {files.notice && (
                <p role="status" className="px-1 text-xs text-danger">
                    {files.notice}
                </p>
            )}
            {suggestion && !sent && text === '' && (
                <button
                    type="button"
                    onClick={() => suggest(suggestion.text)}
                    className="flex min-h-11 items-center self-start rounded-full border border-accent px-4 text-sm font-medium text-accent hover:bg-accent/10"
                >
                    <span aria-hidden="true" className="mr-1">
                        {'⚡'}
                    </span>
                    {suggestion.label}
                </button>
            )}
            <div className="flex items-end gap-2">
                {files.enabled && (
                    <>
                        <input
                            ref={picker}
                            type="file"
                            multiple
                            hidden
                            onChange={(event) => {
                                files.add([...(event.target.files ?? [])]);
                                event.target.value = '';
                            }}
                        />
                        <button
                            type="button"
                            aria-label={t('composer.attach')}
                            onClick={() => picker.current?.click()}
                            className="flex size-11 shrink-0 items-center justify-center rounded-lg border border-line bg-panel text-muted transition-colors duration-200 ease-ui hover:text-ink"
                        >
                            <PaperclipIcon />
                        </button>
                    </>
                )}
                {selected && <MentionAutocomplete matches={matches} active={matches.indexOf(selected)} onPick={pick} />}
                <div className="relative flex min-w-0 flex-1">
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
                        onPaste={paste}
                        role="combobox"
                        aria-expanded={selected !== undefined}
                        aria-controls={selected ? MENTION_LIST_ID : undefined}
                        aria-autocomplete="list"
                        aria-activedescendant={selected ? optionId(selected) : undefined}
                        rows={1}
                        maxLength={40_000}
                        aria-label={placeholder}
                        className="field-sizing-content max-h-48 min-h-11 w-full resize-none rounded-lg border border-line bg-panel px-3 py-2.5 text-sm outline-none focus:border-accent"
                    />
                    {/* Chrome cuts a long `placeholder` of a `textarea` without "…"; this line shows it. */}
                    {text === '' && (
                        <span
                            aria-hidden
                            className="pointer-events-none absolute inset-x-px top-px truncate px-3 py-2.5 text-sm text-ink/50 pointer-coarse:text-[max(16px,1em)]"
                        >
                            {placeholder}
                        </span>
                    )}
                </div>
                <button
                    type="submit"
                    className="min-h-11 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent press disabled:bg-line disabled:text-muted"
                    disabled={files.busy || (text.trim() === '' && files.ids.length === 0)}
                >
                    {files.busy ? t('composer.uploading_files') : t('composer.send')}
                </button>
            </div>
            {hint && <p className="px-1 text-xs text-muted [@media(max-height:500px)]:hidden">{hint}</p>}
        </form>
    );
}

function UploadRow({ upload, onRemove }: { upload: Upload; onRemove: () => void }) {
    const { locale, t } = useI18n();
    const percent = Math.round(upload.progress * 100);

    const cut = upload.name.length > 16 ? upload.name.length - 10 : upload.name.length;

    return (
        <li className="flex items-center gap-2 rounded-lg border border-line bg-panel pl-3 text-sm">
            {upload.preview && <img src={upload.preview} alt="" className="size-9 shrink-0 rounded object-cover" />}
            <div className="min-w-0 flex-1 py-1.5">
                <p className="flex items-baseline gap-2">
                    {/* The end keeps the number and the extension that tell similar names apart. */}
                    <span className="flex min-w-0 font-medium" title={upload.name}>
                        <span className="truncate">{upload.name.slice(0, cut)}</span>
                        <span className="shrink-0">{upload.name.slice(cut)}</span>
                    </span>
                    <span className="shrink-0 text-xs text-muted">{formatSize(upload.size, locale)}</span>
                </p>
                {upload.error ? (
                    <p role="alert" className="text-xs text-danger">
                        {upload.error}
                    </p>
                ) : upload.id !== null ? (
                    <p className="text-xs text-muted">✓ {t('composer.ready')}</p>
                ) : (
                    <div
                        role="progressbar"
                        aria-label={t('composer.uploading', { name: upload.name })}
                        aria-valuemin={0}
                        aria-valuemax={100}
                        aria-valuenow={percent}
                        className="mt-1 h-1.5 overflow-hidden rounded-full bg-line"
                    >
                        <div
                            className="h-full origin-left bg-accent transition-transform duration-200 ease-ui"
                            style={{ transform: `scaleX(${percent / 100})` }}
                        />
                    </div>
                )}
            </div>
            <button
                type="button"
                onClick={onRemove}
                aria-label={t('composer.remove', { name: upload.name })}
                className="flex size-11 shrink-0 items-center justify-center text-lg text-muted hover:text-ink"
            >
                ×
            </button>
        </li>
    );
}

export function readDraft(key: string): string {
    try {
        return localStorage.getItem(key) ?? '';
    } catch {
        return '';
    }
}

export function writeDraft(key: string, value: string) {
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
