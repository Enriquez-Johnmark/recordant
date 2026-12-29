// W15.5 (D-252): what was scanned stays on the phone until it is in
// Recordant, for its own person and company alone.
import assert from 'node:assert/strict';
import { beforeEach, mock, test } from 'node:test';

import { drawnForPage } from './company.ts';
import { sendScans, uploadOf } from './scan-sending.ts';
import { anyWaiting, dropPage, dropScan, fileNameOf, keepPage, keepScan, knownWhose, pagesOf, rememberWhose, type Scan, scanName, scansOf, scansSeenBy, waitingElsewhere, type Whose } from './scans.ts';
import { newPhone, phone } from './testing/phone.ts';
import { newWorld, saved, until, world } from './testing/upload-world.ts';
import { currentUploads, retryUpload, stopUpload, uploadsBelongTo } from './uploads.ts';

let person = 0;
let ana: Whose;
const bytes = (text: string) => new TextEncoder().encode(text).buffer;
const scan = (name: string, text = 'twelve bytes') => ({ name, type: 'application/pdf', bytes: bytes(text), pages: 1, at: 5 });
const page = (small: string) => ({ jpeg: bytes(small), width: 3, height: 4, small });
const names = (rows: Scan[]) => rows.map(({ name }) => name);
const begin = () => { drawnForPage({ props: { auth: { company: { id: ana.company } } } }); uploadsBelongTo(ana.user); };
const waits = () => new Promise((resolve) => { setImmediate(() => setImmediate(() => setImmediate(resolve))); });

beforeEach(() => {
    newWorld();
    newPhone();
    Object.assign(globalThis, { window: new EventTarget() });
    person += 1;
    ana = { user: person, company: 'acme', company_name: 'Acme' };
    begin();
    mock.timers.reset();
    mock.timers.enable({ apis: ['setTimeout'] });
});

test('pages and scans are given to their own person in their own company', async () => {
    const ben = { ...ana, user: ana.user + 1000 };
    const elsewhere = { ...ana, company: 'bravo', company_name: 'Bravo' };
    await keepPage(ana, page('one'));
    await keepScan(ana, scan('Lease.pdf'));
    await keepScan(elsewhere, scan('Permit.pdf'));
    for (const other of [ben, elsewhere]) assert.deepEqual(await pagesOf(other), []);
    assert.deepEqual(await scansOf(ben), []);
    assert.deepEqual(await waitingElsewhere(ben), []);
    assert.deepEqual(names(await scansOf(ana)), ['Lease.pdf']);
    assert.deepEqual(await waitingElsewhere(ana), ['Bravo'], 'the other one is named, by its company');
});

test('the pages of a scan go when it is kept, and only those', async () => {
    for (const small of ['one', 'two', 'three']) await keepPage(ana, page(small));
    const [first, second] = await pagesOf(ana);
    assert.ok(first && second);
    await dropPage(first.id);
    await keepScan(ana, scan('Lease.pdf'), [second]);
    assert.deepEqual((await pagesOf(ana)).map(({ small }) => small), ['three']);
});

test('a phone that is full says so', async () => {
    phone.full = true;
    await assert.rejects(keepScan(ana, scan('Lease.pdf')), /QuotaExceededError/);
    assert.equal(anyWaiting(), false);
});

test('a scan is sent whole, to its company, and then leaves the phone', async () => {
    await keepScan(ana, scan('Lease.pdf'));
    assert.equal(anyWaiting(), true);
    await sendScans(ana, '/inbox');
    await until(() => !anyWaiting());
    assert.deepEqual([...world.uploads.values()].map(({ name, status }) => [name, status]), [['Lease.pdf', 'scanning']]);
    assert.equal(world.stored('up1'), 'twelve bytes');
    assert.ok(world.companies.every((company) => company === 'acme'));
    assert.deepEqual(await scansOf(ana), []);
});

test('it stays while anything is missing, and goes on by itself', async () => {
    await keepScan(ana, scan('Lease.pdf'));
    world.offline = true;
    await sendScans(ana, '/inbox');
    await until(() => currentUploads()[0]?.state === 'waiting');
    assert.deepEqual(names(await scansOf(ana)), ['Lease.pdf']);
    world.offline = false;
    globalThis.window.dispatchEvent(new Event('online'));
    await until(() => !anyWaiting());
    assert.equal(world.stored('up1'), 'twelve bytes');
});

test('a refused one stays until trying again ends well', async () => {
    await keepScan(ana, scan('Lease.pdf'));
    world.refusal = { status: 403, body: { message: 'Not now.' } };
    await sendScans(ana, '/inbox');
    await until(() => currentUploads()[0]?.state === 'failed');
    assert.deepEqual(names(await scansOf(ana)), ['Lease.pdf']);
    world.refusal = null;
    retryUpload(currentUploads()[0]?.key ?? '');
    await until(() => !anyWaiting());
});

test('asking twice sends it once, and stopping it keeps it and sends it no more', async () => {
    await keepScan(ana, scan('Lease.pdf'));
    world.offline = true;
    await sendScans(ana, '/inbox');
    await sendScans(ana, '/scan');
    await until(() => currentUploads().length > 0);
    assert.equal(currentUploads().length, 1);
    const [kept] = await scansOf(ana);
    assert.ok(kept);
    assert.equal(uploadOf(kept), currentUploads()[0]?.key);
    stopUpload(currentUploads()[0]?.key ?? '');
    world.offline = false;
    await sendScans(ana, '/inbox');
    await waits();
    assert.deepEqual(currentUploads(), []);
    assert.deepEqual(names(await scansOf(ana)), ['Lease.pdf']);
});

test('one tab sends it: the other leaves it, and asks again later', async () => {
    await keepScan(ana, scan('Lease.pdf'));
    const [kept] = await scansOf(ana);
    phone.locked.add(`recordant-scan-${kept?.id}`);
    await sendScans(ana, '/inbox');
    await waits();
    assert.deepEqual(world.calls, []);
    phone.locked.clear();
    await sendScans(ana, '/inbox');
    await until(() => !anyWaiting());
});

test('a scan deleted meanwhile is not sent, and nobody else’s is', async () => {
    await keepScan(ana, scan('Lease.pdf'));
    await keepScan({ ...ana, company: 'bravo', company_name: 'Bravo' }, scan('Permit.pdf'));
    const [kept] = await scansOf(ana);
    const sending = sendScans(ana, '/inbox');
    await dropScan(kept?.id ?? 0);
    await sending;
    await sendScans({ ...ana, user: ana.user + 1000 }, '/inbox');
    await waits();
    assert.deepEqual(world.calls, []);
    assert.equal(anyWaiting(), true, 'the other company’s still waits');
});

test('who was here last is remembered, until someone else is or they sign out', () => {
    assert.equal(knownWhose(), null);
    rememberWhose(ana);
    assert.deepEqual(knownWhose(), ana);
    scansSeenBy(ana.user);
    assert.deepEqual(knownWhose(), ana);
    scansSeenBy(ana.user + 1000);
    assert.equal(knownWhose(), null);
    rememberWhose(ana);
    scansSeenBy(null);
    assert.equal(knownWhose(), null);
    saved.set('recordant-scan-for', '{"user":"7"}');
    assert.equal(knownWhose(), null);
    saved.set('recordant-scan-for', 'not JSON');
    assert.equal(knownWhose(), null);
});

test('a scan is named as typed, without what no computer takes in a name', () => {
    // Already the next day in Manila, whatever the phone is set to.
    const at = new Date('2026-01-04T17:07:00Z');
    assert.equal(scanName(at), 'Scan 2026-01-05 01.07');
    assert.equal(fileNameOf('  ', at), 'Scan 2026-01-05 01.07.pdf');
    assert.equal(fileNameOf('Lease: Unit 4B/2026.PDF', at), 'Lease Unit 4B 2026.pdf');
    assert.equal(fileNameOf('Señor Peña', at), 'Señor Peña.pdf');
    assert.equal(fileNameOf('a'.repeat(400), at).length, 154);
});
