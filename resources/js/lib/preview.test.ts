// W3.6 (D-192): what is said about how a file is shown.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { Unlock } from './unlocking.ts';
import { comes, never, type Preview, previewNote } from './preview.ts';

const file = { checked: null, unchecked: null, unlock: null };
const of = (preview: Preview | null) => ({ ...file, preview });
const unlock = (state: Unlock['state']): Unlock => ({ state, reason: null, virus: null, signed: false });
const preview = (more: Partial<Preview>) => of({ pages: 12, ready: 12, cut: false, problem: null, done: true, text: false, ...more });

test('a file that is shown whole needs no words', () => {
    assert.equal(previewNote(preview({}), false, true), null);
    assert.equal(previewNote(preview({ pages: 1, ready: 1, text: true }), false, true), null);
});

test('one on its way says so, and for how long at most', () => {
    const soon = 'The preview is being made. It is usually here within a minute.';
    for (const nothing of [of(null), preview({ ready: 0, done: false })]) {
        assert.equal(previewNote(nothing, false, true), soon);
        assert.equal(previewNote(nothing, true, true), 'There is no preview yet. Download the file to see it.');
        assert.equal(previewNote(nothing, true, false), 'There is no preview yet.');
        assert.equal(comes(nothing), true);
    }
    const half = preview({ pages: 1200, ready: 20, done: false });
    assert.equal(previewNote(half, false, true), '20 of 1,200 pages are ready. The rest will follow.');
    assert.equal(comes(half), true);
    assert.equal(comes(preview({})), false);
});

test('one that cannot be shown says why, and what to do for those who may', () => {
    const locked = preview({ pages: 0, ready: 0, problem: 'password' });
    assert.equal(previewNote(locked, false, true), 'This file opens only with a password, so it can’t be shown here. Download the file to see it.');
    assert.equal(previewNote(locked, false, false), 'This file opens only with a password, so it can’t be shown here.');
    assert.equal(previewNote(preview({ pages: 80, ready: 20, problem: 'took_too_long' }), false, false), 'The first 20 of 80 pages are shown. The rest took too long to prepare.');
});

test('one that has more than is shown says so', () => {
    assert.equal(previewNote(preview({ pages: 340, ready: 200, cut: true }), false, true), 'The first 200 of 340 pages are shown. Download the file to see the rest.');
    assert.equal(previewNote(preview({ pages: 1, ready: 1, cut: true, text: true }), false, false), 'Only the start of this file is shown.');
});

test('of one that we make nothing of it says why, and nothing is waited for', () => {
    const checked = { at: '2026-12-29T01:00:00Z', sound: false };
    for (const [one, why] of [
        [{ ...of(null), checked }, 'This file is no longer exactly what was stored, so it isn’t shown.'],
        [{ ...of(null), unchecked: 'unfinished' as const }, 'This file could not be checked completely, so it isn’t shown here.'],
        [{ ...of(null), unchecked: 'password' as const }, 'This file opens only with a password, so it can’t be shown here.'],
        [{ ...of(null), unchecked: 'password' as const, unlock: unlock('waiting') }, 'This file opens only with a password, so it can’t be shown here.'],
    ] as const) {
        assert.equal(previewNote(one, false, true), why);
        assert.equal(comes(one), false);
    }
    const virus = 'Eicar';
    assert.equal(previewNote({ ...of(null), virus }, true, true), 'A virus was found in this file, so it isn’t shown.');
    const half = { ...preview({ ready: 5, done: false }), virus };
    assert.equal(previewNote(half, false, true), 'A virus was found in this file, so the rest isn’t shown.');
    assert.equal(comes(half), false);
    assert.equal(previewNote({ ...preview({ pages: 340, ready: 200, cut: true }), virus }, false, true), 'The first 200 of 340 pages are shown.');
    const unlocked = { ...of(null), unchecked: 'password' as const, unlock: unlock('ready') };
    assert.equal(never(unlocked), null);
    assert.equal(comes(unlocked), true);
});
