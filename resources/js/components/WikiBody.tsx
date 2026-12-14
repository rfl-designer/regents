import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';
import Markdown from 'react-markdown';
import remarkGfm from 'remark-gfm';

import { useI18n } from '@/lib/i18n';

export type WikiLink = {
    title: string;
    id: number | null;
    elsewhere: { id: number; channel_name: string } | null;
};

const MISSING = '/wiki/create?';

/** The text of a link to a `WikiPage`, after a page icon that never wraps away from the first word. */
export function PageTitle({ children }: { children: ReactNode }) {
    const [, first, rest] = typeof children === 'string' ? /^(\S*)([\s\S]*)$/.exec(children)! : [null, null, null];

    // A first word longer than this would push the line past a phone screen if it could not wrap.
    return first === null || first.length > 20 ? (
        <>
            <PageIcon />
            {children}
        </>
    ) : (
        <>
            <span className="whitespace-nowrap">
                <PageIcon />
                {first}
            </span>
            {rest}
        </>
    );
}

export function PageIcon() {
    return (
        <svg
            aria-hidden="true"
            width="14"
            height="14"
            viewBox="0 0 16 16"
            fill="none"
            className="mr-0.5 inline-block shrink-0 stroke-current align-[-1px]"
            strokeWidth="1.6"
        >
            <path d="M4 1.75h5.5L12.25 4.5v9.75H4z" />
            <path d="M9.25 1.75V4.75h3" />
        </svg>
    );
}

type MarkdownNode = {
    type: string;
    value?: string;
    url?: string;
    depth?: number;
    children?: MarkdownNode[];
    data?: { hProperties?: Record<string, string> };
};

const textOf = (node: MarkdownNode): string => node.value ?? node.children?.map(textOf).join('') ?? '';

/** A remark plugin that drops a first `# Title` equal to the title the page already shows above the content. */
function withoutTitle(title: string) {
    return () => (tree: MarkdownNode) => {
        const first = tree.children?.[0];
        if (
            first?.type === 'heading' &&
            first.depth === 1 &&
            textOf(first).trim().toLowerCase() === title.trim().toLowerCase()
        ) {
            tree.children = tree.children?.slice(1);
        }
    };
}

/** `Decisões do PM` → `decisoes-do-pm`, for the anchor of a heading. */
export function slug(text: string) {
    return (
        text
            .normalize('NFD')
            .replace(/\p{Diacritic}/gu, '')
            .toLowerCase()
            .replace(/[^\p{Letter}\p{Number}]+/gu, '-')
            .replace(/^-|-$/g, '') || 'secao'
    );
}

/** A remark plugin that gives each `##` and `###` an id, so the outline of the page can link to it. */
function headingIds() {
    return (tree: MarkdownNode) => {
        const seen = new Map<string, number>();
        for (const node of tree.children ?? []) {
            if (node.type === 'heading' && (node.depth === 2 || node.depth === 3)) {
                const id = slug(textOf(node));
                const count = seen.get(id) ?? 0;
                seen.set(id, count + 1);
                node.data = { ...node.data, hProperties: { id: count ? `${id}-${count + 1}` : id } };
            }
        }
    };
}

/**
 * A remark plugin that turns each `[[Title]]` of the text into a link to `href(title)`. It walks the Markdown tree, so
 * `[[ ]]` inside code (bash tests, TOML tables) stays as written.
 */
export function wikiLinks(href: (title: string) => string) {
    const split = (value: string): MarkdownNode[] => {
        const nodes: MarkdownNode[] = [];
        let last = 0;
        for (const match of value.matchAll(/\[\[([^[\]\n]+?)\]\]/g)) {
            const title = match[1].trim();
            if (!title) {
                continue;
            }
            nodes.push({ type: 'text', value: value.slice(last, match.index) });
            nodes.push({ type: 'link', url: href(title), children: [{ type: 'text', value: title }] });
            last = match.index + match[0].length;
        }
        nodes.push({ type: 'text', value: value.slice(last) });

        return nodes.filter((node) => node.type !== 'text' || node.value);
    };
    const walk = (node: MarkdownNode) => {
        node.children = node.children?.flatMap((child) => {
            if (child.type === 'text') {
                return split(child.value ?? '');
            }
            if (child.type !== 'link' && child.type !== 'linkReference') {
                walk(child);
            }

            return [child];
        });
    };

    return () => (tree: MarkdownNode) => walk(tree);
}

/**
 * The Markdown of a page, where each `[[Title]]` opens the page it names, or the form that creates it when no page has
 * that title.
 */
export default function WikiBody({
    content,
    title,
    links,
    workspaceId,
    channelId,
}: {
    content: string;
    title: string;
    links: WikiLink[];
    workspaceId: number;
    channelId: number | null;
}) {
    const { t } = useI18n();
    const base = `/workspaces/${workspaceId}/wiki`;
    const found = new Map(links.map((link) => [link.title.toLowerCase(), link]));
    const href = (title: string) => {
        const link = found.get(title.toLowerCase());
        const id = link?.id ?? link?.elsewhere?.id;
        if (id) {
            return `${base}/${id}`;
        }
        const scope = channelId ? `&channel=${channelId}` : '';

        return `${base}/create?title=${encodeURIComponent(title)}${scope}`;
    };
    const missing = t(channelId ? 'wiki_body.missing_channel' : 'wiki_body.missing_workspace');

    return (
        <div className="wiki-doc">
            <Markdown
                remarkPlugins={[remarkGfm, withoutTitle(title), wikiLinks(href), headingIds]}
                components={{
                    // An image from another server would load whenever someone opens the page: it stays a link.
                    img: ({ src, alt }) =>
                        typeof src === 'string' ? (
                            <a href={src} className="text-accent" target="_blank" rel="noreferrer">
                                {alt || t('wiki_body.image')}
                            </a>
                        ) : null,
                    a: ({ href: target, children }) => {
                        if (!target) {
                            return <code>{children}</code>;
                        }
                        if (target.startsWith(base) && target.includes(MISSING)) {
                            return (
                                <Link
                                    href={target}
                                    title={missing}
                                    className="text-muted underline decoration-dashed underline-offset-4 hover:text-ink"
                                >
                                    {children}
                                    <span className="sr-only"> ({missing})</span>
                                </Link>
                            );
                        }
                        if (target.startsWith(base)) {
                            const elsewhere = links.find(
                                (link) => !link.id && `${base}/${link.elsewhere?.id}` === target,
                            )?.elsewhere;

                            return (
                                <>
                                    <Link href={target} className="text-accent">
                                        <PageTitle>{children}</PageTitle>
                                    </Link>
                                    {elsewhere && (
                                        <span className="text-sm text-muted">
                                            {' '}
                                            {t('wiki_body.in_channel', { name: elsewhere.channel_name })}
                                        </span>
                                    )}
                                </>
                            );
                        }

                        return (
                            <a href={target} className="text-accent" target="_blank" rel="noreferrer">
                                {children}
                            </a>
                        );
                    },
                }}
            >
                {content}
            </Markdown>
        </div>
    );
}
