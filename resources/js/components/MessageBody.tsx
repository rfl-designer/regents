import { Link, usePage } from '@inertiajs/react';
import Markdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { PageTitle, wikiLinks } from '@/components/WikiBody';
import type { Shell } from '@/types/shell';

/** The address that opens the page a `[[Title]]` of a `Message` names, from the `Channel` of the conversation. */
export function useWikiHref(): { wiki: string; href: (title: string) => string } {
    const { shell, conversation } = usePage<{ shell: Shell; conversation?: { channel: { id: number } } }>().props;
    const wiki = `/workspaces/${shell.workspace.id}/wiki/links?`;
    const channel = conversation ? `&channel=${conversation.channel.id}` : '';

    return { wiki, href: (title: string) => `${wiki}title=${encodeURIComponent(title)}${channel}` };
}

/** GFM Markdown, where each `[[Title]]` opens that `WikiPage`. Raw HTML in the body stays text: there's no `rehype-raw`. */
export default function MessageBody({ body }: { body: string }) {
    const { wiki, href } = useWikiHref();

    return (
        <div className="break-words [&_a]:text-accent [&_a]:underline [&_code]:font-mono [&_code]:text-[0.92em] [&_h1]:mt-2 [&_h1]:font-semibold [&_h2]:mt-2 [&_h2]:font-semibold [&_h3]:mt-1.5 [&_h3]:font-semibold [&_h4]:font-semibold [&_ol]:list-decimal [&_ol]:pl-5 [&_p]:my-0.5 [&_pre]:overflow-x-auto [&_pre]:rounded-md [&_pre]:border [&_pre]:border-line [&_pre]:p-2 [&_table]:border-collapse [&_td]:border [&_td]:border-line [&_td]:px-2 [&_th]:border [&_th]:border-line [&_th]:px-2 [&_ul]:list-disc [&_ul]:pl-5">
            <Markdown
                remarkPlugins={[remarkGfm, wikiLinks(href)]}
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
                }}
            >
                {body}
            </Markdown>
        </div>
    );
}
