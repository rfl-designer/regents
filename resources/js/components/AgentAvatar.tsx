import { type CSSProperties, memo, type ReactNode } from 'react';

import MaestroMark from '@/components/MaestroMark';
import { colorIndex } from '@/lib/kit';
import type { AgentEyes, AgentShape, Kit } from '@/types/agents';

export type AvatarRing = 'idle' | 'running' | 'queued' | 'approval' | 'off';

type Point = [number, number];
type Geometry = { points: Point[]; radius: number | number[]; center: Point; scale?: number };

/** The head shapes of the Aro kit, in the 48 × 48 box of the prototype. None is a circle: the circle is the `Member`'s. */
const GEOMETRY: Record<Exclude<AgentShape, 'maestro'>, Geometry> = {
    square: {
        points: [
            [4, 4],
            [44, 4],
            [44, 44],
            [4, 44],
        ],
        radius: 13,
        center: [24, 25],
    },
    wide: {
        points: [
            [1, 6],
            [47, 6],
            [47, 42],
            [1, 42],
        ],
        radius: 12,
        center: [24, 24.5],
    },
    tall: {
        points: [
            [6, 1],
            [42, 1],
            [42, 47],
            [6, 47],
        ],
        radius: 12,
        center: [24, 27],
    },
    hexagon: {
        points: [
            [13, 4],
            [35, 4],
            [46.5, 24],
            [35, 44],
            [13, 44],
            [1.5, 24],
        ],
        radius: 6,
        center: [24, 24.5],
    },
    screen: {
        points: [
            [2, 5],
            [46, 5],
            [40.5, 44],
            [7.5, 44],
        ],
        radius: 9,
        center: [24, 24],
    },
    shield: {
        points: [
            [5, 3.5],
            [43, 3.5],
            [43, 28],
            [24, 46],
            [5, 28],
        ],
        radius: [11, 11, 9, 7, 9],
        center: [24, 21.5],
    },
    diamond: {
        points: [
            [24, 0.5],
            [47.5, 24],
            [24, 47.5],
            [0.5, 24],
        ],
        radius: 7,
        center: [24, 24],
        scale: 0.9,
    },
};

/** Rounds each corner of the polygon with a quadratic curve that starts `radius` before the corner. */
function roundedPath(points: Point[], radius: number | number[]): string {
    const at = (point: Point) => `${point[0].toFixed(2)} ${point[1].toFixed(2)}`;
    const count = points.length;

    return (
        points
            .map((point, index) => {
                const before = points[(index - 1 + count) % count];
                const after = points[(index + 1) % count];
                const corner = Array.isArray(radius) ? radius[index] : radius;
                const toBefore = Math.hypot(before[0] - point[0], before[1] - point[1]);
                const toAfter = Math.hypot(after[0] - point[0], after[1] - point[1]);
                const t1 = Math.min(corner, toBefore / 2) / toBefore;
                const t2 = Math.min(corner, toAfter / 2) / toAfter;
                const start: Point = [point[0] + (before[0] - point[0]) * t1, point[1] + (before[1] - point[1]) * t1];
                const end: Point = [point[0] + (after[0] - point[0]) * t2, point[1] + (after[1] - point[1]) * t2];

                return `${index === 0 ? 'M' : 'L'}${at(start)}Q${at(point)} ${at(end)}`;
            })
            .join('') + 'Z'
    );
}

const PATHS = Object.fromEntries(
    Object.entries(GEOMETRY).map(([shape, { points, radius }]) => [shape, roundedPath(points, radius)]),
) as Record<keyof typeof GEOMETRY, string>;

/** `[gaze x, gaze y, scale x, scale y]` of the eyes for each mood. */
const MOODS = {
    idle: [0, 0, 1, 1],
    focus: [0, 0.3, 1.06, 0.58],
    side: [-2.3, 1.4, 1, 1],
    up: [0, -1.7, 1.15, 1.15],
    off: [0, 0.4, 1, 1],
} as const;

type Mood = keyof typeof MOODS;

function openEyes(eyes: AgentEyes, small: boolean): ReactNode {
    switch (eyes) {
        case 'grain':
            return (
                <>
                    <circle cx="-4.3" r="2.6" />
                    <circle cx="4.3" r="2.6" />
                </>
            );
        case 'bean':
            return (
                <>
                    <ellipse cx="-4.4" rx="3.1" ry="2.2" />
                    <ellipse cx="4.4" rx="3.1" ry="2.2" />
                </>
            );
        case 'pill':
            return (
                <>
                    <rect x="-5.7" y="-3.1" width="3.3" height="6.2" rx="1.65" />
                    <rect x="2.4" y="-3.1" width="3.3" height="6.2" rx="1.65" />
                </>
            );
        case 'moon':
            return (
                <path
                    d="M-6.6 1.4Q-4.4-2.8-2.2 1.4M2.2 1.4Q4.4-2.8 6.6 1.4"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth={small ? 2.9 : 2.1}
                    strokeLinecap="round"
                />
            );
        case 'pixel':
            return (
                <>
                    <rect x="-6.3" y="-1.9" width="3.8" height="3.8" rx="1" />
                    <rect x="2.5" y="-1.9" width="3.8" height="3.8" rx="1" />
                </>
            );
        case 'cyclops':
            return <rect x="-5.2" y="-2.2" width="10.4" height="4.4" rx="2.2" />;
    }
}

function closedEyes(eyes: AgentEyes, small: boolean): ReactNode {
    return (
        <path
            d={eyes === 'cyclops' ? 'M-5 0H5' : 'M-6.4 0H-2.2M2.2 0H6.4'}
            fill="none"
            stroke="currentColor"
            strokeWidth={small ? 2.8 : 1.9}
            strokeLinecap="round"
        />
    );
}

type Props = { kit: Kit; size: number; ring: AvatarRing; agentId: number };

/**
 * The Aro avatar: head (shape and color of the kit), ring (state only), dark visor and eyes.
 * Up to 24 px the art is static and only the ring shows the state; from 32 px the eyes blink, out of phase per
 * `Agent`, and take a mood. `prefers-reduced-motion` stops every animation in the CSS.
 */
function AgentAvatar({ kit, size, ring, agentId }: Props) {
    if (kit.shape === 'maestro') {
        return <MaestroAvatar size={size} ring={ring} />;
    }
    const shape = kit.shape;
    const small = size <= 24;
    const animated = size >= 32;
    const geometry = GEOMETRY[shape];
    const [cx, cy] = geometry.center;
    const k = geometry.scale ?? 1;
    const off = ring === 'off';

    const outer = 15.9 * k;
    const width = (small ? 6.2 : 4.4) * k;
    const radius = outer - width / 2;
    const visor = outer - width;
    const circumference = 2 * Math.PI * radius;
    const gap = ring === 'running' ? 0.22 : 0;
    const stroke = {
        idle: 'var(--porcelain)',
        running: 'var(--color-accent)',
        queued: 'var(--fg-subtle)',
        approval: 'var(--warn-fg)',
        off: 'var(--off-ring)',
    }[ring];

    const mood: Mood = off
        ? 'off'
        : small
          ? 'idle'
          : ring === 'running'
            ? 'focus'
            : ring === 'queued'
              ? 'side'
              : ring === 'approval'
                ? 'up'
                : 'idle';
    const [gazeX, gazeY, stretchX, stretchY] = MOODS[mood];
    const eyeScale = (small ? 1.18 : 1) * k;
    const blinks = animated && mood !== 'off';
    const blinkDelay = `${-((agentId * 1.7) % 5.6)}s`;

    return (
        <svg viewBox="0 0 48 48" width={size} height={size} aria-hidden="true" className="shrink-0 overflow-visible">
            <path d={PATHS[shape]} style={{ fill: off ? 'var(--off-head)' : `var(--pa${colorIndex(kit.color)})` }} />
            <path
                d={PATHS[shape]}
                fill="none"
                style={{ stroke: 'var(--head-line)' }}
                strokeWidth="1"
                vectorEffect="non-scaling-stroke"
            />
            {gap > 0 ? (
                <g transform={`rotate(-90 ${cx} ${cy})`}>
                    <circle
                        cx={cx}
                        cy={cy}
                        r={radius.toFixed(2)}
                        fill="none"
                        style={{ stroke }}
                        strokeWidth={width.toFixed(2)}
                        strokeLinecap="round"
                        strokeDasharray={`${(circumference * (1 - gap)).toFixed(2)} ${(circumference * gap).toFixed(2)}`}
                        className={animated ? 'avatar-spin' : undefined}
                    />
                </g>
            ) : (
                <circle
                    cx={cx}
                    cy={cy}
                    r={radius.toFixed(2)}
                    fill="none"
                    style={{ stroke }}
                    strokeWidth={width.toFixed(2)}
                />
            )}
            <circle
                cx={cx}
                cy={cy}
                r={(visor + 0.3).toFixed(2)}
                style={{ fill: off ? 'var(--off-visor)' : 'var(--visor)' }}
            />
            {ring === 'approval' && (
                <circle
                    cx={cx}
                    cy={cy}
                    r={(visor - 0.9 * k).toFixed(2)}
                    fill="none"
                    style={{ stroke: 'var(--warn-fg)' }}
                    strokeWidth={(small ? 1.3 : 0.9) * k}
                />
            )}
            <g
                transform={`translate(${(cx + gazeX * k).toFixed(2)} ${(cy + (0.9 + gazeY) * k).toFixed(2)}) scale(${(eyeScale * stretchX).toFixed(3)} ${(eyeScale * stretchY).toFixed(3)})`}
                fill="currentColor"
                style={{ color: off ? 'var(--off-eye)' : 'var(--eye)' }}
            >
                <g
                    className={blinks ? 'avatar-blink' : undefined}
                    style={{ '--blink-delay': blinkDelay } as CSSProperties}
                >
                    {off ? closedEyes(kit.eyes, small) : openEyes(kit.eyes, small)}
                </g>
            </g>
        </svg>
    );
}

const RING_STROKE: Record<AvatarRing, string> = {
    idle: 'var(--porcelain)',
    running: 'var(--color-accent)',
    queued: 'var(--fg-subtle)',
    approval: 'var(--warn-fg)',
    off: 'var(--off-ring)',
};

/** The avatar of the `Maestro`: the mark of Regents on a square head, with the same ring as the other `Agent`s. */
function MaestroAvatar({ size, ring }: { size: number; ring: AvatarRing }) {
    const small = size <= 24;
    const width = small ? 4.2 : 3;
    const off = ring === 'off';

    return (
        <svg viewBox="0 0 48 48" width={size} height={size} aria-hidden="true" className="shrink-0 overflow-visible">
            <path d={PATHS.square} style={{ fill: off ? 'var(--off-head)' : 'var(--color-panel)' }} />
            <path
                d={PATHS.square}
                fill="none"
                style={{ stroke: ring === 'idle' ? 'var(--head-line)' : RING_STROKE[ring] }}
                strokeWidth={ring === 'idle' ? 1 : width}
                vectorEffect={ring === 'idle' ? 'non-scaling-stroke' : undefined}
            />
            <MaestroMark x={8} y={8} size={32} opacity={off ? 0.5 : 1} />
        </svg>
    );
}

export default memo(
    AgentAvatar,
    (before, after) =>
        before.size === after.size &&
        before.ring === after.ring &&
        before.agentId === after.agentId &&
        before.kit.shape === after.kit.shape &&
        before.kit.color === after.kit.color &&
        before.kit.eyes === after.kit.eyes,
);
