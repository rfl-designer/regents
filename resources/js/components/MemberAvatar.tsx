type Props = { memberId: number; name: string; size: number };

function initials(name: string): string {
    const words = name.trim().split(/\s+/).filter(Boolean);
    const letters = words.length > 1 ? words[0][0] + words[words.length - 1][0] : (words[0] ?? '?').slice(0, 2);

    return letters.toUpperCase();
}

/** A `Member` is always a circle (agents get other shapes), with the Regent's baton at 32°. */
export default function MemberAvatar({ memberId, name, size }: Props) {
    const text = initials(name);

    return (
        <svg width={size} height={size} viewBox="0 0 48 48" role="img" aria-label={name} className="shrink-0">
            <circle cx="21" cy="21" r="19" fill={`hsl(${(memberId * 47) % 360}, 55%, 42%)`} />
            <text
                x="21"
                y="26.4"
                textAnchor="middle"
                fontFamily="Inter, sans-serif"
                fontWeight="600"
                fontSize={text.length > 1 ? 15 : 19}
                fill="#fff"
            >
                {text}
            </text>
            <g transform="translate(38.5 43.5) rotate(32)" className="stroke-canvas" strokeWidth="3.2">
                <path
                    d="M-1.35 -0.6L-0.55 -17.5H0.55L1.35 -0.6Z"
                    className="fill-ink"
                    paintOrder="stroke"
                    strokeLinejoin="round"
                />
                <rect x="-2.75" y="-1.2" width="5.5" height="5.5" rx="2.75" className="fill-ink" paintOrder="stroke" />
                <circle cy="-17" r="1.6" className="fill-accent" stroke="none" />
            </g>
        </svg>
    );
}
