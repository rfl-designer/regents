import type { KeyboardEvent } from 'react';

type Tab<T extends string> = { id: T; label: string };

type Props<T extends string> = {
    label: string;
    tabs: Tab<T>[];
    value: T;
    onChange: (id: T) => void;
};

/** What the element that holds the open section needs, so its tab names it. */
export const tabPanel = (id: string) => ({ role: 'tabpanel', id: `panel-${id}`, 'aria-labelledby': `tab-${id}` });

/** The sections of a page: one is visible at a time, and the tab that is open is `aria-selected`. The arrows move between them. */
export default function TabBar<T extends string>({ label, tabs, value, onChange }: Props<T>) {
    const onKeyDown = (event: KeyboardEvent) => {
        const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
        if (step === undefined) {
            return;
        }
        event.preventDefault();
        const current = tabs.findIndex((tab) => tab.id === value);
        const next = tabs[(current + step + tabs.length) % tabs.length];
        document.getElementById(`tab-${next.id}`)?.focus();
        onChange(next.id);
    };

    return (
        <div role="tablist" aria-label={label} onKeyDown={onKeyDown} className="flex gap-1 border-b border-line">
            {tabs.map((tab) => (
                <button
                    key={tab.id}
                    id={`tab-${tab.id}`}
                    type="button"
                    role="tab"
                    aria-selected={tab.id === value}
                    aria-controls={tab.id === value ? `panel-${tab.id}` : undefined}
                    tabIndex={tab.id === value ? 0 : -1}
                    onClick={() => onChange(tab.id)}
                    className={`min-h-11 px-3 text-sm font-medium ${
                        tab.id === value ? 'border-b-2 border-accent text-ink' : 'text-muted hover:text-ink'
                    }`}
                >
                    {tab.label}
                </button>
            ))}
        </div>
    );
}
