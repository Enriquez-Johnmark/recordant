import assert from 'node:assert/strict';
import { test } from 'node:test';
import { givesLine, lasting, openedLine, type ShareLink, stateLine, stoppedWhy } from './sharing.ts';

const link: ShareLink = {
    id: '1', number: 2, for_whom: 'The bank', by: 'Maria Santos', state: 'works', download: false, password: false,
    expires_at: '2027-01-05T02:00:00Z', opened: 0, opened_at: null,
};

test('a link says until when it works, or why it opens nothing', () => {
    assert.match(stateLine(link), /^Works until Jan 5, 10:00/);
    assert.equal(stoppedWhy(link), null);
    assert.equal(stateLine({ ...link, state: 'expired' }), 'Expired Jan 5, 2027');
    assert.equal(stoppedWhy({ ...link, state: 'expired' }), null);
    const stopped: ShareLink = { ...link, state: 'stopped' };
    assert.equal(stateLine(stopped), 'Opens nothing now');
    assert.equal(stoppedWhy(stopped), 'Either v2 is not the Official Version any more, or Maria Santos can’t share this Document any more.');
    assert.match(stoppedWhy({ ...stopped, by: null }) ?? '', /whoever made it can’t share/);
});

test('a link says what it gives', () => {
    assert.equal(givesLine(link), 'v2, to look at only');
    assert.equal(givesLine({ ...link, download: true }), 'v2, to look at and download');
    assert.equal(givesLine({ ...link, password: true }), 'v2, to look at only, with a password');
    assert.deepEqual([1, 7].map(lasting), ['1 day', '7 days']);
});

test('a link says how often it was opened', () => {
    const at = '2026-12-29T02:00:00Z';
    assert.equal(openedLine(link), 'Not opened yet');
    assert.match(openedLine({ ...link, opened: 1, opened_at: at }), /^Opened once, Dec 29, 10:00/);
    assert.match(openedLine({ ...link, opened: 1200, opened_at: at }), /^Opened 1,200 times, the last Dec 29, 10:00/);
});
