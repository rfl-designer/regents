import type { ReactNode } from 'react';

import type { Cli } from '@/lib/clis';

/** A fixed shape for each CLI, so the mark reads without the color too. */
const SHAPE: Record<Cli, ReactNode> = {
    claude: <circle cx="5" cy="5" r="4.5" />,
    codex: <rect x="0.5" y="0.5" width="9" height="9" rx="2" />,
    agy: <path d="M5 0.5 9.5 9.5H0.5Z" />,
};

/** The mark of a CLI: the same chip in the `Message`, the lists of `Agent`s and the CLI picker. */
export default function CliChip({ cli }: { cli: Cli }) {
    const color = `var(--cli-${cli})`;

    return (
        <span
            className="inline-flex shrink-0 items-center gap-1 rounded-full border px-1.5 align-middle font-mono text-xs leading-4 font-medium"
            style={{
                color,
                borderColor: `color-mix(in srgb, ${color} 40%, transparent)`,
                backgroundColor: `color-mix(in srgb, ${color} 10%, transparent)`,
            }}
        >
            <svg viewBox="0 0 10 10" className="size-2" fill="currentColor" aria-hidden="true">
                {SHAPE[cli]}
            </svg>
            {cli}
        </span>
    );
}
