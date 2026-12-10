type Tab<T extends string> = { id: T; label: string };

type Props<T extends string> = {
    label: string;
    tabs: Tab<T>[];
    value: T;
    onChange: (id: T) => void;
};

/** The sections of a page: one is visible at a time, and the tab that is open is `aria-selected`. */
export default function TabBar<T extends string>({ label, tabs, value, onChange }: Props<T>) {
    return (
        <div role="tablist" aria-label={label} className="flex gap-1 border-b border-line">
            {tabs.map((tab) => (
                <button
                    key={tab.id}
                    type="button"
                    role="tab"
                    aria-selected={tab.id === value}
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
