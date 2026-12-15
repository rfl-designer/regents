import type { ReactNode } from 'react';

import MaestroMark from '@/components/MaestroMark';

export default function AuthLayout({ children }: { children: ReactNode }) {
    return (
        <div className="flex min-h-screen flex-col items-center justify-center gap-8 px-4 py-12 [@media(max-height:480px)]:gap-3 [@media(max-height:480px)]:py-3">
            <div className="flex items-center gap-3 [@media(max-height:480px)]:hidden">
                <MaestroMark />
                <span className="font-display text-2xl font-semibold tracking-tight">Regents</span>
            </div>
            <main className="w-full max-w-sm rounded-2xl border border-line bg-panel p-8 shadow-sm [@media(max-height:480px)]:p-5">
                {children}
            </main>
        </div>
    );
}
