import type { Key } from '@/lib/i18n';
import type { AgentColor, AgentEyes, AgentShape, Kit } from '@/types/agents';

export const SHAPES: { value: AgentShape; label: Key }[] = [
    { value: 'square', label: 'kit.shape_square' },
    { value: 'wide', label: 'kit.shape_wide' },
    { value: 'tall', label: 'kit.shape_tall' },
    { value: 'hexagon', label: 'kit.shape_hexagon' },
    { value: 'screen', label: 'kit.shape_screen' },
    { value: 'shield', label: 'kit.shape_shield' },
    { value: 'diamond', label: 'kit.shape_diamond' },
];

/** `hue` is the head color: the `--pa0`…`--pa5` tokens, the same in both themes. */
export const COLORS: { value: AgentColor; label: Key; hue: string }[] = [
    { value: 'pink', label: 'kit.color_pink', hue: '#f7c4d9' },
    { value: 'lilac', label: 'kit.color_lilac', hue: '#d8ccfa' },
    { value: 'indigo', label: 'kit.color_indigo', hue: '#c4cdfa' },
    { value: 'mint', label: 'kit.color_mint', hue: '#b4ebd3' },
    { value: 'lime', label: 'kit.color_lime', hue: '#dcf2a2' },
    { value: 'orchid', label: 'kit.color_orchid', hue: '#efc8f7' },
];

export const EYES: { value: AgentEyes; label: Key }[] = [
    { value: 'grain', label: 'kit.eyes_grain' },
    { value: 'bean', label: 'kit.eyes_bean' },
    { value: 'pill', label: 'kit.eyes_pill' },
    { value: 'moon', label: 'kit.eyes_moon' },
    { value: 'pixel', label: 'kit.eyes_pixel' },
    { value: 'cyclops', label: 'kit.eyes_cyclops' },
];

export function colorIndex(color: AgentColor): number {
    return COLORS.findIndex((entry) => entry.value === color);
}

export function sameKit(a: Kit, b: Kit): boolean {
    return a.shape === b.shape && a.color === b.color && a.eyes === b.eyes;
}

/** A random kit that no `Agent` of the `Workspace` uses, or any kit when all of them are used. */
export function randomFreeKit(used: Kit[]): Kit {
    const all = SHAPES.flatMap((shape) =>
        COLORS.flatMap((color) => EYES.map((eyes) => ({ shape: shape.value, color: color.value, eyes: eyes.value }))),
    );
    const free = all.filter((kit) => !used.some((taken) => sameKit(taken, kit)));
    const pool = free.length > 0 ? free : all;

    return pool[Math.floor(Math.random() * pool.length)];
}
