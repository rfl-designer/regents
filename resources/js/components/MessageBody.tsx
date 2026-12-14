import { Link, usePage } from '@inertiajs/react';
import { type ComponentProps, useEffect, useRef, useState } from 'react';
import Markdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { galleryData, useGallery } from '@/components/Attachments';
import { CheckIcon, CopyIcon } from '@/components/Icons';
import { PageTitle, wikiLinks } from '@/components/WikiBody';
import { useI18n } from '@/lib/i18n';
import { codeLanguage, labelTableCells } from '@/lib/markdown';
import type { Shell } from '@/types/shell';

/** The address that opens the page a `[[Title]]` of a `Message` names, from the `Channel` of the conversation. */
export function useWikiHref(): { wiki: string; href: (title: string) => string } {
    const { shell, conversation } = usePage<{ shell: Shell; conversation?: { channel: { id: number } } }>().props;
    const wiki = `/workspaces/${shell.workspace.id}/wiki/links?`;
    const channel = conversation ? `&channel=${conversation.channel.id}` : '';

    return { wiki, href: (title: string) => `${wiki}title=${encodeURIComponent(title)}${channel}` };
}

/**
 * GFM Markdown, where each `[[Title]]` opens that `WikiPage`. A code block can be copied, a table becomes one card
 * per row in a narrow message, and an image opens in the gallery of the conversation. Raw HTML in the body stays
 * text: there's no `rehype-raw`.
 */
export default function MessageBody({ body }: { body: string }) {
    const { wiki, href } = useWikiHref();
    const gallery = useGallery();

    return (
        <div className="markdown">
            <Markdown
                remarkPlugins={[remarkGfm, wikiLinks(href)]}
                rehypePlugins={[labelTableCells]}
                components={{
                    // A link whose unsafe target (a `file://` of agy) was removed is a name, not a link.
                    a: ({ node: _node, href, children, ...rest }) => {
                        if (!href) {
                            return <code>{children}</code>;
                        }
                        if (href.startsWith(wiki)) {
                            return (
                                <Link href={href}>
                                    <PageTitle>{children}</PageTitle>
                                </Link>
                            );
                        }

                        return (
                            <a href={href} {...rest}>
                                {children}
                            </a>
                        );
                    },
                    pre: ({ node, children }) => {
                        const code = node?.children[0];
                        const language = code?.type === 'element' ? codeLanguage(code.properties.className) : null;

                        return <CodeBlock language={language}>{children}</CodeBlock>;
                    },
                    table: ({ node: _node, ...rest }) => (
                        <div className="markdown-table">
                            <table {...rest} />
                        </div>
                    ),
                    img: ({ node: _node, src, alt }) =>
                        typeof src === 'string' && src !== '' ? (
                            <MarkdownImage src={src} alt={alt ?? ''} onOpen={gallery.open} />
                        ) : null,
                }}
            >
                {body}
            </Markdown>
            {gallery.viewer}
        </div>
    );
}

type CopyState = 'idle' | 'copied' | 'failed';

function CodeBlock({ language, children }: { language: string | null; children: ComponentProps<'pre'>['children'] }) {
    const { t } = useI18n();
    const pre = useRef<HTMLPreElement>(null);
    const timer = useRef<number>(undefined);
    const [state, setState] = useState<CopyState>('idle');

    const show = (next: CopyState) => {
        setState(next);
        window.clearTimeout(timer.current);
        timer.current = window.setTimeout(() => setState('idle'), 2000);
    };

    const copy = async () => {
        const text = pre.current?.textContent?.replace(/\n$/, '') ?? '';
        try {
            await navigator.clipboard.writeText(text);
            show('copied');
        } catch {
            // Outside HTTPS the browser has no clipboard: the code selects itself, so it copies by hand.
            if (pre.current) {
                window.getSelection()?.selectAllChildren(pre.current);
            }
            show('failed');
        }
    };

    const label = { idle: t('markdown.copy'), copied: t('markdown.copied'), failed: t('markdown.copy_failed') }[state];
    const copied = state === 'copied';
    const idle = state === 'idle';

    return (
        <div className="markdown-code">
            <div className="flex min-h-8 items-center justify-between gap-2 border-b border-line bg-panel pr-1 pl-3">
                <span className="truncate font-mono text-xs text-muted">{language}</span>
                <button
                    type="button"
                    onClick={copy}
                    data-copied={copied ? '' : undefined}
                    aria-label={idle ? t('markdown.copy_code') : undefined}
                    className="copy-button flex min-h-7 shrink-0 items-center gap-1.5 rounded-md px-2 text-xs text-muted transition-colors duration-150 ease-ui hover:bg-ink/5 hover:text-ink focus-visible:outline-2 focus-visible:outline-accent pointer-coarse:min-h-11"
                >
                    <span aria-hidden className="relative size-4">
                        <CopyIcon />
                        <CheckIcon />
                    </span>
                    <span aria-live="polite">{label}</span>
                </button>
            </div>
            <pre ref={pre}>{children}</pre>
        </div>
    );
}

function MarkdownImage({ src, alt, onOpen }: { src: string; alt: string; onOpen: (trigger: HTMLElement) => void }) {
    const { t } = useI18n();
    const name = alt || (src.split('/').pop()?.split('?')[0] ?? src);
    const [broken, setBroken] = useState(false);
    const img = useRef<HTMLImageElement>(null);
    // An image that failed before hydration fired its `error` before React listened to it.
    useEffect(() => {
        if (img.current?.complete && img.current.naturalWidth === 0) {
            setBroken(true);
        }
    }, []);
    if (broken) {
        return <a href={src}>{name}</a>;
    }

    return (
        <button
            type="button"
            onClick={(event) => onOpen(event.currentTarget)}
            aria-label={t('attachments.open', { name })}
            {...galleryData({ url: src, name })}
            className="my-1 block max-w-full cursor-zoom-in overflow-hidden rounded-lg border border-line bg-canvas align-top"
        >
            <img
                ref={img}
                src={src}
                alt={alt}
                loading="lazy"
                onError={() => setBroken(true)}
                className="block max-h-70 min-h-20 w-auto max-w-full object-contain"
            />
        </button>
    );
}
