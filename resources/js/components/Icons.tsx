import type { ReactNode } from 'react';

/** One family: 16px grid, 1.5 stroke, round caps and joins, `currentColor`. */
function Icon({ children }: { children: ReactNode }) {
    return (
        <svg
            width="16"
            height="16"
            viewBox="0 0 16 16"
            fill="none"
            aria-hidden="true"
            className="shrink-0 stroke-current"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            {children}
        </svg>
    );
}

export function BellIcon({ off }: { off: boolean }) {
    return (
        <Icon>
            <path d="M4 11V7a4 4 0 0 1 8 0v4l1 1.5H3L4 11Z" />
            <path d="M6.5 14a1.5 1.5 0 0 0 3 0" />
            {off && <path d="M2 2l12 12" />}
        </Icon>
    );
}

export function MoonIcon() {
    return (
        <Icon>
            <path d="M13.5 9.6A5.7 5.7 0 0 1 6.4 2.5a5.7 5.7 0 1 0 7.1 7.1Z" />
        </Icon>
    );
}

export function MoreIcon() {
    return (
        <Icon>
            <path d="M3.5 8h.01M8 8h.01M12.5 8h.01" strokeWidth="2.25" />
        </Icon>
    );
}

export function SearchIcon() {
    return (
        <Icon>
            <circle cx="7" cy="7" r="4.5" />
            <path d="M10.5 10.5 14 14" />
        </Icon>
    );
}

export function PaperclipIcon() {
    return (
        <Icon>
            <path d="M13 7.5 8 12.5a3 3 0 0 1-4.2-4.2l5.3-5.3a2 2 0 0 1 2.8 2.8L6.6 11.1a1 1 0 0 1-1.4-1.4L10 5" />
        </Icon>
    );
}
