import assert from 'node:assert/strict';
import { test } from 'node:test';
import { cameLine, filesOf, moreOf, standsLine, takesLine, type UploadLink } from './upload-links.ts';

const link: UploadLink = { id: 'a', for_whom: 'Ana', needed: 'Bank statements', by: 'Ben', state: 'works', taken: false, most_files: 5, megabytes: 50, expires_at: '2027-01-05T02:00:00Z', files: 0 };

test('how much a link takes is said for one file and for several', () => {
    assert.equal(filesOf(1), '1 file');
    assert.equal(filesOf(3), '3 files');
    assert.equal(moreOf(3, false), '3 files');
    assert.equal(moreOf(3, true), '3 more files');
    assert.equal(moreOf(1, true), '1 more file');
    assert.equal(takesLine(1, 10), '1 file of up to 10 MB');
    assert.equal(takesLine(5, 50), 'Up to 5 files of 50 MB each');
});

test('how it stands with a link', () => {
    assert.match(standsLine(link), /^Works until Jan 5/);
    assert.equal(standsLine({ ...link, taken: true }), 'In use now');
    assert.equal(standsLine({ ...link, state: 'stopped' }), 'Takes no files now');
    assert.equal(standsLine({ ...link, state: 'ended' }), 'Ended');
    assert.equal(standsLine({ ...link, state: 'ended', taken: true }), 'Used');
    assert.match(standsLine({ ...link, state: 'expired' }), /^Expired .*Jan/);
});

test('what came through it', () => {
    assert.equal(cameLine(link), 'Up to 5 files of 50 MB each');
    assert.equal(cameLine({ ...link, files: 2 }), '2 files arrived');
    assert.equal(cameLine({ ...link, state: 'expired' }), 'Nothing arrived');
});
