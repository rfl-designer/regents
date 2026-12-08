import { Link, usePage } from '@inertiajs/react';
import Markdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { PageTitle } from '@/components/WikiBody';
import type { Shell } from '@/types/shell';

/** GFM Markdown, where each `[[Title]]` opens that `WikiPage`. Raw HTML in the body stays text: there's no `rehype-raw`. */
export default function MessageBody({ body }: { body: string }) {
    const { shell, conversation } = usePage<{ shell: Shell; conversation?: { channel: { id: number } } }>().props;
    const wiki = `/workspaces/${shell.workspace.id}/wiki/links?`;
    const channel = conversation ? `&channel=${conversation.channel.id}` : '';
    // shortcut: a `[[Title]]` inside a code block also becomes a link, as in WikiBody.
    const markdown = body.replace(/\[\[([^[\]\n]+?)\]\]/g, (whole, raw: string) => {
        const title = raw.trim();

        return title ? `[${title}](<${wiki}title=${encodeURIComponent(title)}${channel}>)` : whole;
    });

    return (
        <div className="break-words [&_a]:text-accent [&_a]:underline [&_code]:font-mono [&_code]:text-[0.9em] [&_ol]:list-decimal [&_ol]:pl-5 [&_p]:my-0.5 [&_pre]:overflow-x-auto [&_pre]:rounded-md [&_pre]:border [&_pre]:border-line [&_pre]:p-2 [&_table]:border-collapse [&_td]:border [&_td]:border-line [&_td]:px-2 [&_th]:border [&_th]:border-line [&_th]:px-2 [&_ul]:list-disc [&_ul]:pl-5">
            <Markdown
                remarkPlugins={[remarkGfm]}
                components={{
                    // A link whose unsafe target (a `file://` of agy) was removed is a name, not a link.
                    a: ({ node: _node, href, children, ...rest }) => {
                        if (!href) {
                            return <code>{children}</code>;
                        }
                        if (href.startsWith(wiki)) {
                            return (
                                <Link href={href} className="transition-colors hover:text-ink">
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
                }}
            >
                {markdown}
            </Markdown>
        </div>
    );
}
