export type Theme = 'system' | 'dark' | 'light';

const KEY = 'regents:theme';

export function getTheme(): Theme {
    const theme = localStorage.getItem(KEY);

    return theme === 'dark' || theme === 'light' ? theme : 'system';
}

export function setTheme(theme: Theme): void {
    if (theme === 'system') {
        localStorage.removeItem(KEY);
        delete document.documentElement.dataset.theme;
    } else {
        localStorage.setItem(KEY, theme);
        document.documentElement.dataset.theme = theme;
    }
}
