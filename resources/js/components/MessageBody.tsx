import Markdown from 'react-markdown';
import remarkGfm from 'remark-gfm';

/** GFM Markdown. Raw HTML in the body stays text: there's no `rehype-raw`. */
export default function MessageBody({ body }: { body: string }) {
    return (
        <div className="break-words [&_a]:text-accent [&_a]:underline [&_code]:font-mono [&_code]:text-[0.9em] [&_ol]:list-decimal [&_ol]:pl-5 [&_p]:my-0.5 [&_pre]:overflow-x-auto [&_pre]:rounded-md [&_pre]:border [&_pre]:border-line [&_pre]:p-2 [&_table]:border-collapse [&_td]:border [&_td]:border-line [&_td]:px-2 [&_th]:border [&_th]:border-line [&_th]:px-2 [&_ul]:list-disc [&_ul]:pl-5">
            <Markdown
                remarkPlugins={[remarkGfm]}
                components={{
                    // A link whose unsafe target (a `file://` of agy) was removed is a name, not a link.
                    a: ({ node: _node, href, children, ...rest }) =>
                        href ? (
                            <a href={href} {...rest}>
                                {children}
                            </a>
                        ) : (
                            <code>{children}</code>
                        ),
                }}
            >
                {body}
            </Markdown>
        </div>
    );
}
