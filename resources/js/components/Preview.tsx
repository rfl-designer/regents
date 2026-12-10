import { useState } from 'react';

const PREVIEW = 2000;

/** Shows the first 2 000 characters of a long text; "Mostrar tudo" shows the rest. */
export default function Preview({
    label,
    text,
    className = 'text-xs',
}: {
    label?: string;
    text: string;
    className?: string;
}) {
    const [all, setAll] = useState(false);
    const cut = !all && text.length > PREVIEW;

    return (
        <div>
            {label && <p className="text-xs text-muted">{label}</p>}
            <pre className={`overflow-x-auto whitespace-pre-wrap break-words ${className}`}>
                {cut ? text.slice(0, PREVIEW) : text}
            </pre>
            {cut && (
                <button
                    type="button"
                    onClick={() => setAll(true)}
                    className="min-h-11 rounded-lg px-2 text-xs text-accent hover:underline"
                >
                    Mostrar tudo
                </button>
            )}
        </div>
    );
}
