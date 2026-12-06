import type { AgentColor, AgentEyes, AgentShape, Kit } from '@/types/agents';

export const SHAPES: { value: AgentShape; label: string }[] = [
    { value: 'square', label: 'quadrado' },
    { value: 'wide', label: 'retângulo largo' },
    { value: 'tall', label: 'retângulo alto' },
    { value: 'hexagon', label: 'hexágono' },
    { value: 'screen', label: 'tela' },
    { value: 'shield', label: 'escudo' },
    { value: 'diamond', label: 'losango' },
];

/** `hue` is the head color: the `--pa0`…`--pa5` tokens, the same in both themes. */
export const COLORS: { value: AgentColor; label: string; hue: string }[] = [
    { value: 'pink', label: 'rosa', hue: '#f7c4d9' },
    { value: 'lilac', label: 'lilás', hue: '#d8ccfa' },
    { value: 'indigo', label: 'índigo', hue: '#c4cdfa' },
    { value: 'mint', label: 'menta', hue: '#b4ebd3' },
    { value: 'lime', label: 'lima', hue: '#dcf2a2' },
    { value: 'orchid', label: 'orquídea', hue: '#efc8f7' },
];

export const EYES: { value: AgentEyes; label: string }[] = [
    { value: 'grain', label: 'grão' },
    { value: 'bean', label: 'feijão' },
    { value: 'pill', label: 'pílula' },
    { value: 'moon', label: 'lua' },
    { value: 'pixel', label: 'pixel' },
    { value: 'cyclops', label: 'ciclope' },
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
