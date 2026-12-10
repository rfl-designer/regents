import { Head, Link, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { FileCard, Viewer } from '@/components/Attachments';
import { PaperclipIcon } from '@/components/Icons';
import ShellLayout from '@/layouts/ShellLayout';
import { isPreviewable } from '@/lib/attachments';
import { useI18n } from '@/lib/i18n';
import type { AttachmentPayload, MessagePayload } from '@/types/messages';
import { authorName } from '@/types/search';
import type { Shell } from '@/types/shell';

type ListedFile = AttachmentPayload & { author: MessagePayload['author']; created_at: string; href: string };

type Props = {
    channel: { id: number; name: string; kind: 'channel' | 'direct'; visibility: 'public' | 'private' };
    files: ListedFile[];
};

/** Every file of a conversation and of its `Thread`s, newest first: images in a grid, the rest as download cards. */
export default function Files({ channel, files }: Props) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const { t } = useI18n();
    const [viewing, setViewing] = useState<AttachmentPayload | null>(null);
    const images = files.filter((file) => isPreviewable(file.content_type));
    const others = files.filter((file) => !isPreviewable(file.content_type));
    const name = channel.kind === 'channel' ? `#${channel.name}` : null;

    return (
        <>
            <Head title={name ? `${t('files.title')} · ${name}` : t('files.title')} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <Link
                    href={`/workspaces/${shell.workspace.id}/channels/${channel.id}`}
                    className="flex min-h-11 shrink-0 items-center rounded-lg px-2 text-sm text-muted hover:text-ink"
                >
                    {t('files.back')}
                </Link>
                <h1 className="min-w-0 truncate font-display text-lg font-semibold max-[299px]:wrap-anywhere max-[299px]:whitespace-normal">
                    {t('files.title')}
                    {name && <span className="font-normal text-muted"> · {name}</span>}
                </h1>
            </header>
            <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto p-4">
                {files.length === 0 && (
                    <p className="flex max-w-prose flex-col items-center gap-2 rounded-xl border border-dashed border-line p-6 text-center text-sm text-muted">
                        <span className="flex size-10 items-center justify-center rounded-full bg-accent/10 text-accent">
                            <PaperclipIcon />
                        </span>
                        {t('files.none')}
                    </p>
                )}
                {images.length > 0 && (
                    <section aria-labelledby="files-images" className="flex flex-col gap-2">
                        <h2 id="files-images" className="text-sm font-semibold">
                            {t('files.images')} <span className="font-normal text-muted">{images.length}</span>
                        </h2>
                        <ul className="grid grid-cols-[repeat(auto-fill,minmax(12rem,1fr))] gap-3">
                            {images.map((file) => (
                                <li key={file.id} className="flex min-w-0 flex-col gap-1">
                                    <button
                                        type="button"
                                        onClick={() => setViewing(file)}
                                        aria-label={t('attachments.open', { name: file.name })}
                                        className="block aspect-[4/3] overflow-hidden rounded-lg border border-line bg-ink/5 transition-colors duration-200 ease-ui hover:border-accent"
                                    >
                                        <img
                                            src={file.url}
                                            alt={file.name}
                                            loading="lazy"
                                            className="size-full object-contain"
                                        />
                                    </button>
                                    <p className="truncate text-sm font-medium" title={file.name}>
                                        {file.name}
                                    </p>
                                    <Meta file={file} />
                                </li>
                            ))}
                        </ul>
                    </section>
                )}
                {others.length > 0 && (
                    <section aria-labelledby="files-others" className="flex flex-col gap-2">
                        <h2 id="files-others" className="text-sm font-semibold">
                            {t('files.others')} <span className="font-normal text-muted">{others.length}</span>
                        </h2>
                        <ul className="grid grid-cols-[repeat(auto-fill,minmax(16rem,1fr))] gap-3">
                            {others.map((file) => (
                                <li key={file.id} className="flex max-w-full min-w-0 flex-col gap-1">
                                    <FileCard attachment={file} />
                                    <Meta file={file} />
                                </li>
                            ))}
                        </ul>
                    </section>
                )}
            </div>
            {viewing && <Viewer attachment={viewing} onClose={() => setViewing(null)} />}
        </>
    );
}

function Meta({ file }: { file: ListedFile }) {
    const { date, t } = useI18n();

    return (
        <p className="flex min-w-0 flex-wrap items-baseline gap-x-2 text-xs text-muted">
            <span className="truncate">{authorName(file.author)}</span>
            <time dateTime={file.created_at}>{date(file.created_at)}</time>
            <Link
                href={file.href}
                className="-my-3 inline-flex min-h-11 items-center text-accent underline-offset-2 hover:underline"
            >
                {t('files.in_message')}
            </Link>
        </p>
    );
}

Files.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
