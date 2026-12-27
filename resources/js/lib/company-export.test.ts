import assert from 'node:assert/strict';
import { test } from 'node:test';
import { type CompanyExport, inTheWorks, whatBecame } from './company-export.ts';

const ready: CompanyExport = {
    id: '01', by: 'Maria', mine: true, asked_at: '2026-12-27T01:00:00Z', state: 'ready', size_bytes: 2_097_152,
    documents: 1200, files: 1, problems: 0, until: '2027-01-03T01:00:00Z',
};

test('a ready export says what it holds and who can download it until when', () => {
    assert.match(whatBecame(ready), /^1,200 Documents and 1 file, 2(\.0)? MB\. You can download it until Jan 3, 09:00 AM\.$/);
    assert.match(whatBecame({ ...ready, mine: false }), / Maria can download it until /);
    assert.match(whatBecame({ ...ready, problems: 1 }), /\. 1 file is missing or not as stored: .*\. You can/);
    assert.match(whatBecame({ ...ready, problems: 2 }), /\. 2 files are missing/);
});

test('one that is over, failed or withdrawn offers nothing', () => {
    assert.match(whatBecame({ ...ready, state: 'over' }), /^1,200 Documents.* It can no longer be downloaded\.$/);
    for (const state of ['failed', 'withdrawn'] as const) {
        const said = whatBecame({ ...ready, state });
        assert.doesNotMatch(said, /Documents|until/);
        assert.match(said, /again|new one/);
    }
});

test('only one that waits or runs is being made', () => {
    const made = (['waiting', 'running', 'ready', 'over', 'failed', 'withdrawn'] as const).filter((state) => inTheWorks({ ...ready, state }));
    assert.deepEqual(made, ['waiting', 'running']);
});
