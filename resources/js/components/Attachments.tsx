import { type ComponentProps, type ReactNode, useEffect, useRef, useState } from 'react';

import { extensionLabel, formatSize, isPreviewable, previewSize } from '@/lib/attachments';
import { useI18n } from '@/lib/i18n';
import type { AttachmentPayload } from '@/types/messages';

/** The files of a `Message`: images with a preview that opens large, anything else (SVG too) as a download card. */
export default function Attachments({ attachments }: { attachments: AttachmentPayload[] }) {
    const { t } = useI18n();
    const gallery = useGallery();
    if (attachments.length === 0) {
        return null;
    }

    return (
        <ul aria-label={t('attachments.of_message')} className="mt-1 flex flex-wrap items-start gap-2">
            {attachments.map((attachment) => (
                <li key={attachment.id} className="max-w-full min-w-0">
                    {isPreviewable(attachment.content_type) ? (
                        <ImagePreview attachment={attachment} onOpen={gallery.open} />
                    ) : (
                        <FileCard attachment={attachment} />
                    )}
                </li>
            ))}
            {gallery.viewer}
        </ul>
    );
}

function ImagePreview({
    attachment,
    onOpen,
}: {
    attachment: AttachmentPayload;
    onOpen: (trigger: HTMLElement) => void;
}) {
    const { t } = useI18n();
    const box = previewSize(attachment.width, attachment.height);

    return (
        <button
            type="button"
            onClick={(event) => onOpen(event.currentTarget)}
            aria-label={t('attachments.open', { name: attachment.name })}
            {...galleryData(attachment)}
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

export type GalleryImage = { url: string; name: string; size: number | null };

/** Marks an image button as part of the gallery of its conversation. */
export function galleryData(image: { url: string; name: string; size?: number | null }) {
    return {
        'data-gallery-src': image.url,
        'data-gallery-name': image.name,
        'data-gallery-size': image.size ?? undefined,
    };
}

/**
 * Every image of the conversation of `trigger`, in the order of the page, and the place of `trigger` in it. The
 * conversation is the open dialog (drawer) that holds `trigger`, or else the page without its dialogs.
 */
export function conversationImages(trigger: HTMLElement): { images: GalleryImage[]; index: number } {
    const dialog = trigger.closest('dialog');
    const buttons = [...(dialog ?? document).querySelectorAll<HTMLElement>('[data-gallery-src]')].filter(
        (button) => button.closest('dialog') === dialog,
    );

    return {
        images: buttons.map(({ dataset }) => ({
            url: dataset.gallerySrc ?? '',
            name: dataset.galleryName ?? '',
            size: dataset.gallerySize ? Number(dataset.gallerySize) : null,
        })),
        index: Math.max(0, buttons.indexOf(trigger)),
    };
}

/** Opens the `Viewer` on the images of the conversation, from the image a click chose. */
export function useGallery(): { open: (trigger: HTMLElement) => void; viewer: ReactNode } {
    const [gallery, setGallery] = useState<ReturnType<typeof conversationImages> | null>(null);

    return {
        open: (trigger) => setGallery(conversationImages(trigger)),
        viewer: gallery && <Viewer images={gallery.images} start={gallery.index} onClose={() => setGallery(null)} />,
    };
}

const SWIPE = 50;

/** One image at a time, large, with the previous and next image of the conversation: arrows, ← →, or a swipe. */
export function Viewer({ images, start, onClose }: { images: GalleryImage[]; start: number; onClose: () => void }) {
    const { locale, t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const swipe = useRef<{ x: number; moved: boolean } | null>(null);
    const [index, setIndex] = useState(start);
    useEffect(() => dialog.current?.showModal(), []);
    const image = images[index];
    const go = (to: number) => to >= 0 && to < images.length && setIndex(to);
    const several = images.length > 1;

    return (
        <dialog
            ref={dialog}
            aria-label={image.name}
            onClose={onClose}
            onKeyDown={(event) => {
                if (event.key === 'ArrowRight') go(index + 1);
                if (event.key === 'ArrowLeft') go(index - 1);
            }}
            onPointerDown={(event) => {
                swipe.current = { x: event.clientX, moved: false };
            }}
            onPointerUp={(event) => {
                const dx = event.clientX - (swipe.current?.x ?? event.clientX);
                if (several && Math.abs(dx) > SWIPE && swipe.current) {
                    swipe.current.moved = true;
                    go(index + (dx < 0 ? 1 : -1));
                }
            }}
            // The dialog fills the screen, so a click on its own surface (not on the image) is a click outside.
            onClick={(event) => {
                if (swipe.current?.moved) {
                    swipe.current = null;
                    return;
                }
                if (event.target === event.currentTarget || event.target === event.currentTarget.firstChild) {
                    event.currentTarget.close();
                }
            }}
            className="viewer m-auto size-full max-h-none max-w-none bg-transparent p-0 text-white backdrop:bg-black/85"
        >
            <div
                className={`flex size-full flex-col items-center justify-center gap-2 px-4 pt-16 pb-4 min-[640px]:px-16 ${several ? 'max-[639px]:pb-20' : ''}`}
            >
                <img
                    key={image.url}
                    src={image.url}
                    alt={image.name}
                    draggable={false}
                    className="min-h-0 max-w-full flex-1 touch-pan-y rounded-lg object-contain select-none"
                />
                <p className="flex max-w-full items-baseline gap-2 rounded-full bg-black/60 px-3 py-1 text-sm">
                    <span className="truncate">
                        {image.name}
                        {image.size !== null && ` · ${formatSize(image.size, locale)}`}
                    </span>
                    {several && (
                        <span className="shrink-0 text-xs text-white/70 tabular-nums">
                            {t('attachments.position', { n: index + 1, total: images.length })}
                        </span>
                    )}
                </p>
            </div>
            {several && (
                <>
                    <ViewerButton
                        label={t('attachments.previous')}
                        disabled={index === 0}
                        onClick={() => go(index - 1)}
                        className="left-3 max-[639px]:bottom-4 min-[640px]:top-1/2 min-[640px]:-translate-y-1/2"
                    >
                        ‹
                    </ViewerButton>
                    <ViewerButton
                        label={t('attachments.next')}
                        disabled={index === images.length - 1}
                        onClick={() => go(index + 1)}
                        className="right-3 max-[639px]:bottom-4 min-[640px]:top-1/2 min-[640px]:-translate-y-1/2"
                    >
                        ›
                    </ViewerButton>
                </>
            )}
            <ViewerButton
                label={t('common.close')}
                autoFocus
                onClick={() => dialog.current?.close()}
                className="top-3 right-3"
            >
                ×
            </ViewerButton>
        </dialog>
    );
}

function ViewerButton({
    label,
    className,
    children,
    ...rest
}: { label: string; className: string; children: ReactNode } & Omit<ComponentProps<'button'>, 'aria-label'>) {
    return (
        <button
            type="button"
            aria-label={label}
            {...rest}
            className={`absolute flex size-11 items-center justify-center rounded-full bg-black/60 text-2xl text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-white disabled:opacity-30 ${className}`}
        >
            {children}
        </button>
    );
}
