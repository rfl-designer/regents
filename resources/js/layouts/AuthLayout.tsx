import type { ReactNode } from 'react';

export default function AuthLayout({ children }: { children: ReactNode }) {
    return (
        <div className="flex min-h-screen flex-col items-center justify-center gap-8 px-4 py-12">
            <div className="flex items-center gap-3">
                <MaestroMark />
                <span className="font-display text-2xl font-semibold tracking-tight">Regents</span>
            </div>
            <main className="w-full max-w-sm rounded-2xl border border-line bg-panel p-8 shadow-sm">{children}</main>
        </div>
    );
}

function MaestroMark() {
    return (
        <svg width="40" height="40" viewBox="0 0 32 32" fill="none" aria-hidden="true">
            <circle cx="9.7" cy="9.4" r="3.9" className="fill-ink" />
            <g transform="translate(10.7 21.1) rotate(32)">
                <rect x="-2.45" y="1.4" width="4.9" height="4.5" rx="2.25" className="fill-ink" />
                <path d="M-1.05 -3.1L-1.5 1.8H1.5L1.05 -3.1H-1.05Z" className="fill-ink" />
                <path
                    d="M-0.75 -6.4C-0.75 -6.88 -0.42 -7.2 0 -7.2C0.42 -7.2 0.75 -6.88 0.75 -6.4L1.05 -3.1H-1.05L-0.75 -6.4Z"
                    className="fill-accent"
                />
            </g>
            <path
                d="M19.0 6.8C23.2 7.3 26.2 10.7 26.2 14.9C26.2 17.6 24.9 19.9 22.7 21.3L25.6 25.5C25.9 25.9 25.6 26.5 25.1 26.5H20.4C20.1 26.5 19.8 26.3 19.6 26.1L16.3 21.2C16.0 20.7 16.3 20.0 16.9 19.9C19.7 19.4 21.5 17.5 21.5 14.9C21.5 12.9 20.2 11.3 18.4 10.8C17.8 10.6 17.5 10.0 17.7 9.4L18.2 7.5C18.3 7.1 18.6 6.8 19.0 6.8Z"
                className="fill-accent"
            />
        </svg>
    );
}
