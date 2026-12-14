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

export function RetryIcon() {
    return (
        <Icon>
            <path d="M2.5 8a5.5 5.5 0 1 0 1.6-3.9" />
            <path d="M2.5 2.5v2.5H5" />
        </Icon>
    );
}

export function CopyIcon() {
    return (
        <Icon>
            <rect x="5.5" y="5.5" width="8" height="8" rx="1.5" />
            <path d="M10.5 3.5v-.5A1.5 1.5 0 0 0 9 1.5H4A1.5 1.5 0 0 0 2.5 3v5A1.5 1.5 0 0 0 4 9.5h.5" />
        </Icon>
    );
}

export function CheckIcon() {
    return (
        <Icon>
            <path d="m3 8.5 3 3 7-7" />
        </Icon>
    );
}

export function BookIcon() {
    return (
        <Icon>
            <path d="M3 3.5A1.5 1.5 0 0 1 4.5 2H13v10H4.5A1.5 1.5 0 0 0 3 13.5v-10Z" />
            <path d="M3 13.5A1.5 1.5 0 0 0 4.5 15H13v-3" />
            <path d="M6 5.5h4" />
        </Icon>
    );
}

export function RoutineIcon() {
    return (
        <Icon>
            <circle cx="8" cy="8" r="5.5" />
            <path d="M8 5v3l2 1.5" />
        </Icon>
    );
}

export function ChannelsIcon() {
    return (
        <Icon>
            <path d="M6 2.5 4.5 13.5M11.5 2.5 10 13.5M2.5 5.5h11M2 10.5h11" />
        </Icon>
    );
}

/** The sidebar as a panel: the collapse and expand button of the shell. */
export function SidebarIcon() {
    return (
        <Icon>
            <rect x="2" y="2.5" width="12" height="11" rx="2" />
            <path d="M6 2.5v11" />
        </Icon>
    );
}

export function InboxIcon() {
    return (
        <Icon>
            <path d="M2.5 9.5 4 3.5h8l1.5 6v3a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1v-3Z" />
            <path d="M2.5 9.5h3l1 1.5h3l1-1.5h3" />
        </Icon>
    );
}

export function AgentIcon() {
    return (
        <Icon>
            <rect x="3" y="5" width="10" height="8" rx="2.5" />
            <path d="M8 5V2.5M6 8.5v1M10 8.5v1" />
        </Icon>
    );
}

export function AttentionIcon() {
    return (
        <Icon>
            <path d="M8 2 14.5 13.5h-13L8 2Z" />
            <path d="M8 6.5v3M8 11.5h.01" />
        </Icon>
    );
}

export function ChevronIcon() {
    return (
        <Icon>
            <path d="m6 4 4 4-4 4" />
        </Icon>
    );
}

export function ExpandIcon() {
    return (
        <Icon>
            <path d="M9.5 2.5h4v4M13.5 2.5 9 7M6.5 13.5h-4v-4M2.5 13.5 7 9" />
        </Icon>
    );
}

export function CollapseIcon() {
    return (
        <Icon>
            <path d="M13.5 6.5h-4v-4M9.5 6.5 14 2M2.5 9.5h4v4M6.5 9.5 2 14" />
        </Icon>
    );
}
