export type BudgetWindow = 'daily' | 'weekly' | 'monthly';

/** The consumption of a `Budget` in the current window, as the server counts it (no `cache_read`). */
export type BudgetUsage = {
    used: number;
    limit: number;
    window: BudgetWindow;
    resets_at: string;
    /** "às 00:00", or "em 14/12 às 00:00" past a day, in the timezone of the `Workspace`. */
    resets_when: string;
};
