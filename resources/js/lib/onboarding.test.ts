import { expect, test } from 'vite-plus/test';

import { blockers, nextStep, progress, resolve, type Step, type StepId } from '@/lib/onboarding';

const ALL: StepId[] = ['vps', 'device', 'grant', 'agent', 'invitation', 'run'];

function steps(done: StepId[], deferred: StepId[] = [], ids = ALL): Step[] {
    return ids.map((id) => ({ id, done: done.includes(id), deferred: deferred.includes(id) }));
}

test('either Device unblocks the DeviceGrant', () => {
    expect(blockers(steps([]), 'grant')).toEqual(['vps', 'device']);
    expect(blockers(steps(['device']), 'grant')).toEqual([]);
    expect(blockers(steps([], [], ['device', 'grant']), 'grant')).toEqual(['device']);
});

test('resuming a step walks only the part of the chain that is missing', () => {
    expect(resolve(steps([]), 'run')).toBe('vps');
    expect(resolve(steps([], ['vps']), 'run')).toBe('device');
    expect(resolve(steps([], ['vps', 'device']), 'agent')).toBe('vps');
    expect(resolve(steps(['device']), 'run')).toBe('grant');
    expect(resolve(steps(['device', 'grant', 'agent']), 'run')).toBe('run');
});

test('the guide leads to the first Run, and then to what was not left for later', () => {
    expect(nextStep(steps(['vps', 'grant']))).toBe('agent');
    expect(nextStep(steps(['vps', 'grant', 'agent', 'run'], ['device']))).toBe('invitation');
    expect(nextStep(steps(['vps', 'grant', 'agent', 'run'], ['device', 'invitation']))).toBeNull();
});

test('the User and the Workspace are the first step', () => {
    expect(progress(steps(['vps']))).toEqual({ done: 2, total: 7 });
    expect(progress(steps([], [], ALL.slice(1)))).toEqual({ done: 1, total: 6 });
});
