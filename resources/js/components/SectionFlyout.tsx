import { Link, usePage } from '@inertiajs/react';
import {
    createContext,
    type KeyboardEvent,
    type MouseEvent,
    type PointerEvent,
    type ReactNode,
    useContext,
    useEffect,
    useId,
    useLayoutEffect,
    useRef,
    useState,
} from 'react';

/** The first hover waits a little, so a pointer that only crosses the column opens nothing. */
const OPEN_AFTER = 120;
/** Time to cross the gap between the icon and its panel, or to come back to it. */
const CLOSE_AFTER = 200;
const GAP = 6;
const MARGIN = 8;

type Controller = {
    open: string | null;
    /** The panel replaces an open one: it shows at once, with no entrance. A panel opened from the keyboard does too. */
    instant: boolean;
    focusOnOpen: boolean;
    show: (id: string, options?: { after?: number; focus?: boolean }) => void;
    hide: (options?: { after?: number; force?: boolean }) => void;
    toggle: (id: string, focus: boolean) => void;
};

const FlyoutContext = createContext<Controller | null>(null);

/** A panel with an open dialog or menu stays: closing it would close that layer too. */
function busy(): boolean {
    return document.querySelector('[data-flyout-panel] dialog[open], [data-flyout-panel] :popover-open') !== null;
}

/** The sections of the collapsed sidebar: one panel at a time opens on hover, on click, or from the keyboard. */
export function FlyoutProvider({ children }: { children: ReactNode }) {
    const [open, setOpen] = useState<string | null>(null);
    const [instant, setInstant] = useState(false);
    const [focusOnOpen, setFocusOnOpen] = useState(false);
    const current = useRef<string | null>(null);
    const timer = useRef<number | undefined>(undefined);
    const url = usePage().url;

    const set = (id: string | null, focus = false) => {
        window.clearTimeout(timer.current);
        setInstant(id !== null && current.current !== null);
        setFocusOnOpen(focus);
        current.current = id;
        setOpen(id);
    };

    const controller: Controller = {
        open,
        instant,
        focusOnOpen,
        show: (id, { after = 0, focus = false } = {}) => {
            window.clearTimeout(timer.current);
            if (current.current === id) {
                return;
            }
            if (current.current === null && after > 0) {
                timer.current = window.setTimeout(() => set(id, focus), after);
            } else {
                set(id, focus);
            }
        },
        hide: ({ after = 0, force = false } = {}) => {
            window.clearTimeout(timer.current);
            const close = () => {
                if (!force && busy()) {
                    timer.current = window.setTimeout(close, CLOSE_AFTER);
                } else {
                    set(null);
                }
            };
            if (after > 0) {
                timer.current = window.setTimeout(close, after);
            } else {
                close();
            }
        },
        toggle: (id, focus) => (current.current === id ? set(null) : set(id, focus)),
    };

    useEffect(() => () => window.clearTimeout(timer.current), []);
    useEffect(() => {
        set(null);
        // A new page closes the panel that led to it.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [url]);
    useEffect(() => {
        if (open === null) {
            return;
        }
        const outside = (event: globalThis.PointerEvent) => {
            const target = event.target as Element | null;
            if (!target?.closest('[data-flyout-panel], [data-flyout-trigger]') && !busy()) {
                set(null);
            }
        };
        document.addEventListener('pointerdown', outside);

        return () => document.removeEventListener('pointerdown', outside);
    }, [open]);

    return <FlyoutContext.Provider value={controller}>{children}</FlyoutContext.Provider>;
}

export function useFlyouts(): Controller {
    const controller = useContext(FlyoutContext);
    if (controller === null) {
        throw new Error('A flyout lives inside FlyoutProvider.');
    }

    return controller;
}

type Place = { left: number; top?: number; bottom?: number; maxHeight: number };

type ItemProps = {
    id: string;
    label: string;
    icon: ReactNode;
    /** A count or a mark over the icon. */
    badge?: ReactNode;
    current?: boolean;
    /** A place with no options: the icon is a link and the panel shows only its name. */
    href?: string;
    onNavigate?: () => void;
    /** The panel opens up from the icon, for the icons at the bottom of the column. */
    align?: 'start' | 'end';
    /** Lists scroll inside the panel; the search keeps `overflow: visible` for its suggestions. */
    scroll?: boolean;
    width?: number;
    children?: ReactNode;
};

const iconClass =
    'relative flex size-11 items-center justify-center rounded-xl text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink aria-expanded:bg-canvas aria-expanded:text-ink aria-[current=page]:bg-canvas aria-[current=page]:text-accent data-current:text-accent';

export function FlyoutItem({
    id,
    label,
    icon,
    badge,
    current = false,
    href,
    onNavigate,
    align = 'start',
    scroll = true,
    width = 288,
    children,
}: ItemProps) {
    const flyouts = useFlyouts();
    const open = flyouts.open === id;
    const panelId = useId();
    const trigger = useRef<HTMLElement | null>(null);
    const panel = useRef<HTMLDivElement>(null);
    const pointer = useRef('mouse');
    const [place, setPlace] = useState<Place | null>(null);

    useLayoutEffect(() => {
        if (!open || !trigger.current) {
            return;
        }
        const box = trigger.current.getBoundingClientRect();
        const column = trigger.current.closest('aside')?.getBoundingClientRect() ?? box;
        const left = column.right + GAP;
        setPlace(
            align === 'end'
                ? { left, bottom: window.innerHeight - box.bottom, maxHeight: box.bottom - MARGIN }
                : { left, top: box.top, maxHeight: window.innerHeight - box.top - MARGIN },
        );
    }, [open, align]);

    useEffect(() => {
        if (open && place && flyouts.focusOnOpen) {
            panel.current?.querySelector<HTMLElement>('input, a[href], button:not([disabled])')?.focus();
        }
    }, [open, place, flyouts.focusOnOpen]);

    const enter = (event: PointerEvent) => {
        pointer.current = event.pointerType;
        if (event.pointerType === 'mouse') {
            flyouts.show(id, { after: OPEN_AFTER });
        }
    };
    const leave = (event: PointerEvent) => {
        if (event.pointerType === 'mouse') {
            flyouts.hide({ after: CLOSE_AFTER });
        }
    };
    const click = (event: MouseEvent) => {
        if (href) {
            onNavigate?.();

            return;
        }
        const keyboard = event.detail === 0;
        if (keyboard || pointer.current !== 'mouse') {
            flyouts.toggle(id, keyboard);
        } else {
            // The hover opened it already; a click must not close what the user is about to use.
            flyouts.show(id);
        }
    };
    const keys = (event: KeyboardEvent) => {
        if (event.key === 'ArrowRight' && !href) {
            event.preventDefault();
            flyouts.show(id, { focus: true });
        }
    };
    const close = (event: KeyboardEvent) => {
        if (event.key === 'Escape' && !busy()) {
            event.stopPropagation();
            flyouts.hide({ force: true });
            trigger.current?.focus();
        }
    };

    const shared = {
        'data-flyout-trigger': '',
        'aria-label': label,
        onPointerEnter: enter,
        onPointerLeave: leave,
        onClick: click,
        onKeyDown: keys,
        className: iconClass,
    };

    return (
        <>
            {href ? (
                <Link
                    {...shared}
                    ref={(element: HTMLAnchorElement | null) => {
                        trigger.current = element;
                    }}
                    href={href}
                    aria-current={current ? 'page' : undefined}
                >
                    {icon}
                    {badge}
                </Link>
            ) : (
                <button
                    {...shared}
                    ref={(element) => {
                        trigger.current = element;
                    }}
                    type="button"
                    aria-expanded={open}
                    aria-controls={open ? panelId : undefined}
                    data-current={current || undefined}
                >
                    {icon}
                    {badge}
                </button>
            )}
            {open && place && (
                <div
                    ref={panel}
                    id={panelId}
                    data-flyout-panel=""
                    data-instant={flyouts.instant || flyouts.focusOnOpen || undefined}
                    data-align={align}
                    role={href ? undefined : 'region'}
                    aria-label={href ? undefined : label}
                    aria-hidden={href ? true : undefined}
                    onPointerEnter={() => flyouts.show(id)}
                    onPointerLeave={(event) => event.pointerType === 'mouse' && flyouts.hide({ after: CLOSE_AFTER })}
                    onKeyDown={close}
                    onClick={(event) => {
                        if ((event.target as Element).closest('a[href]')) {
                            onNavigate?.();
                            flyouts.hide({ force: true });
                        }
                    }}
                    onBlur={(event) => {
                        const next = event.relatedTarget as Node | null;
                        if (next && !panel.current?.contains(next) && next !== trigger.current) {
                            flyouts.hide();
                        }
                    }}
                    style={{
                        left: place.left,
                        top: place.top,
                        bottom: place.bottom,
                        maxHeight: place.maxHeight,
                        width: href ? undefined : width,
                    }}
                    className={`flyout fixed z-40 flex flex-col rounded-xl border border-line bg-panel text-ink shadow-lg ${scroll ? 'overflow-y-auto overscroll-contain' : ''} ${href ? 'pointer-events-none px-3 py-2 text-sm font-medium whitespace-nowrap' : ''}`}
                >
                    {href ? label : children}
                </div>
            )}
        </>
    );
}
