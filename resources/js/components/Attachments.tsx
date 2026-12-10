import { useEffect, useRef, useState } from 'react';

import { extensionLabel, formatSize, isPreviewable, previewSize } from '@/lib/attachments';
import { useI18n } from '@/lib/i18n';
import type { AttachmentPayload } from '@/types/messages';

/** The files of a `Message`: images with a preview that opens large, anything else (SVG too) as a download card. */
export default function Attachments({ attachments }: { attachments: AttachmentPayload[] }) {
    const { t } = useI18n();
    const [viewing, setViewing] = useState<AttachmentPayload | null>(null);
    if (attachments.length === 0) {
        return null;
    }

    return (
        <ul aria-label={t('attachments.of_message')} className="mt-1 flex flex-wrap items-start gap-2">
            {attachments.map((attachment) => (
                <li key={attachment.id} className="max-w-full min-w-0">
                    {isPreviewable(attachment.content_type) ? (
                        <ImagePreview attachment={attachment} onOpen={() => setViewing(attachment)} />
                    ) : (
                        <FileCard attachment={attachment} />
                    )}
                </li>
            ))}
            {viewing && <Viewer attachment={viewing} onClose={() => setViewing(null)} />}
        </ul>
    );
}

function ImagePreview({ attachment, onOpen }: { attachment: AttachmentPayload; onOpen: () => void }) {
    const { t } = useI18n();
    const box = previewSize(attachment.width, attachment.height);

    return (
        <button
            type="button"
            onClick={onOpen}
            aria-label={t('attachments.open', { name: attachment.name })}
            className="block max-w-full overflow-hidden rounded-lg border border-line bg-canvas"
        >
            <img
                src={attachment.url}
                alt={attachment.name}
                loading="lazy"
                width={box?.width}
                height={box?.height}
                style={box ? { width: box.width, aspectRatio: `${box.width} / ${box.height}` } : undefined}
                className={`block h-auto max-w-full object-contain ${box ? '' : 'max-h-70 min-h-20'}`}
            />
        </button>
    );
}

export function FileCard({ attachment }: { attachment: AttachmentPayload }) {
    const { locale, t } = useI18n();

    return (
        <a
            href={attachment.url}
            download={attachment.name}
            className="flex min-h-11 w-72 max-w-full items-center gap-3 rounded-lg border border-line bg-panel px-3 py-2 transition-colors duration-200 ease-ui hover:border-accent"
        >
            <FileIcon label={extensionLabel(attachment.name)} />
            <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-medium" title={attachment.name}>
                    {attachment.name}
                </span>
                <span className="block text-xs text-muted">
                    {formatSize(attachment.size, locale)} · {t('attachments.download')}
                </span>
            </span>
        </a>
    );
}

function FileIcon({ label }: { label: string }) {
    return (
        <span aria-hidden className="relative flex h-10 w-8 shrink-0 items-end justify-center">
            <svg viewBox="0 0 32 40" className="absolute inset-0 size-full fill-canvas stroke-muted" strokeWidth="1.5">
                <path d="M3 1.5h18l8 8V38.5H3z" />
                <path d="M21 1.5v8h8" fill="none" />
            </svg>
            <span className="relative pb-1 font-mono text-[10px] leading-none font-semibold text-accent">{label}</span>
        </span>
    );
}

export function Viewer({ attachment, onClose }: { attachment: AttachmentPayload; onClose: () => void }) {
    const { locale, t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    useEffect(() => dialog.current?.showModal(), []);

    return (
        <dialog
            ref={dialog}
            aria-label={attachment.name}
            onClose={onClose}
            // The dialog fills the screen, so a click on its own surface (not on the image) is a click outside.
            onClick={(event) => event.target === event.currentTarget && event.currentTarget.close()}
            className="m-auto size-full max-h-none max-w-none bg-transparent p-0 text-white backdrop:bg-black/80"
        >
            <div className="flex size-full flex-col items-center justify-center gap-2 p-4">
                <img
                    src={attachment.url}
                    alt={attachment.name}
                    className="min-h-0 max-w-full flex-1 rounded-lg object-contain"
                />
                <p className="max-w-full truncate rounded-full bg-black/60 px-3 py-1 text-sm">
                    {attachment.name} · {formatSize(attachment.size, locale)}
                </p>
            </div>
            <button
                type="button"
                autoFocus
                onClick={() => dialog.current?.close()}
                aria-label={t('common.close')}
                className="absolute top-3 right-3 flex size-11 items-center justify-center rounded-full bg-black/60 text-2xl text-white"
            >
                ×
            </button>
        </dialog>
    );
}
