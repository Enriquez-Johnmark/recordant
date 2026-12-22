// W2.13 (D-158): a Folder's list lives in its address, and its filters are
// said in words.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { TypeField } from '@/types';
import {
    activeFilters,
    type Asked,
    askedOrder,
    askedQuery,
    filterForm,
    filterProblems,
    headerOrder,
    hiddenInUse,
    listUrl,
    ORDERS,
    orderValue,
    paging,
    standing,
    totalLine,
} from './folder-list.ts';

const nothing: Asked = {
    type: null, dated_from: null, dated_to: null, expires_from: null, expires_to: null, event_from: null, event_to: null,
    reference: null, currency: null, amount_from: null, amount_to: null, sensitivity: null, paper: null, expired: null,
    expires_within: null, official: null, field: null, value: null, value_from: null, value_to: null, value_currency: null, sort: null, direction: null, page: 1,
};

const field = (id: string, label: string, kind: TypeField['kind']): TypeField => ({ id, label, kind, options: [], retired: false, preset_key: null });
const fields = [field('V', 'VAT amount', 'amount'), field('D', 'Due date', 'date'), field('N', 'Quantity', 'number'), field('E', 'E-invoice', 'yes_no'), field('T', 'Supplier TIN', 'text')];
const types = [{ id: 'I', name: 'Supplier Invoice', retired: false }];

const form = (changes: Partial<Asked>) => filterForm({ ...nothing, ...changes }, fields);
const labels = (asked: Partial<Asked>) => activeFilters({ asked: { ...nothing, ...asked }, types, fields }).map((each) => each.label);
const daysProblem = (days: string) => filterProblems({ ...filterForm(nothing, fields), expires_within: days }, fields).expires_within;

test('the address holds what is asked and leaves out what is not', () => {
    assert.equal(listUrl('F', nothing), '/folders?folder=F');
    assert.equal(
        listUrl('F', { ...nothing, type: 'I', reference: ' A&B 1 ', amount_from: '', sort: 'amount', direction: 'asc', page: 3 }),
        '/folders?folder=F&type=I&reference=A%26B+1&sort=amount&direction=asc&page=3',
    );
    assert.equal(filterForm({ ...nothing, type: 'I' }, fields).type, 'I');
    assert.equal(filterForm(nothing, fields).reference, '');
    // One number or day, as an older address has it, is a range of one.
    for (const ranged of ['V', 'N', 'D']) {
        const { value, value_from, value_to } = form({ field: ranged, value: '5' });
        assert.deepEqual([value, value_from, value_to], ['', '5', '5'], ranged);
    }
    assert.equal(form({ field: 'T', value: '5' }).value, '5');
});

// W2.12 (D-160).
test('what a saved filter keeps is what the list asks for, not its Folder or page', () => {
    assert.equal(askedQuery({ ...nothing, page: 3 }), '');
    assert.equal(askedQuery({ ...nothing, official: 'no', expires_within: 60, sort: 'title', direction: 'asc', page: 2 }), 'expires_within=60&official=no&sort=title&direction=asc');
    assert.deepEqual(labels({ expires_within: 60, official: 'no' }), ['Expires in the next 60 days', 'No Official version']);
    assert.deepEqual(labels({ expires_within: 1, official: 'yes' }), ['Expires today or tomorrow', 'Has an Official version']);
});

test('days ahead are a whole number from 1 to 3,650', () => {
    for (const fine of ['', ' 1 ', '60', '3650']) assert.equal(daysProblem(fine), undefined, fine);
    for (const wrong of ['0', '3651', '1.5', '-1', 'soon']) assert.equal(daysProblem(wrong), 'Enter a number of days from 1 to 3,650.', wrong);
});

test('the order a list starts in adds nothing to the address; any other does', () => {
    assert.deepEqual(askedOrder(ORDERS[0].value), { sort: null, direction: null });
    assert.deepEqual(askedOrder('title asc'), { sort: 'title', direction: 'asc' });
    assert.equal(orderValue({ by: 'expiry_date', descending: false }), 'expiry_date asc');
});

test('a header puts its column first, then turns it round', () => {
    const newest = { by: 'document_date', descending: true } as const;
    assert.equal(headerOrder(newest, 'document_date'), 'document_date asc');
    assert.equal(headerOrder({ by: 'document_date', descending: false }, 'document_date'), 'document_date desc');
    assert.equal(headerOrder(newest, 'title'), 'title asc');
    assert.equal(headerOrder(newest, 'amount'), 'amount desc');
    const offered: string[] = ORDERS.map((order) => order.value);
    for (const by of ['title', 'document_date', 'amount'] as const) assert.ok(offered.includes(headerOrder(newest, by)));
});

test('the status says the same whatever the reason there is no Official Version', () => {
    assert.deepEqual(standing({ official: true, waiting_draft: null }), { label: 'Official', draft: null });
    assert.deepEqual(standing({ official: true, waiting_draft: 3 }), { label: 'Official', draft: 'v3 is a Draft' });
    assert.deepEqual(standing({ official: false, waiting_draft: null }), { label: 'No Official version', draft: null });
});

test('each filter in use is said in words', () => {
    assert.deepEqual(labels({}), []);
    assert.deepEqual(labels({ type: 'I', field: 'V', value: '1200.5', value_currency: 'USD' }), ['Type: Supplier Invoice', 'VAT amount: USD 1,200.50']);
    assert.deepEqual(labels({ type: 'I', field: 'D', value: '2026-03-01' })[1], 'Due date: Mar 1, 2026');
    // A range, either end open (W9.7).
    const vat = { type: 'I', field: 'V', value_currency: 'USD' };
    assert.equal(labels({ ...vat, value_from: '100', value_to: '2000.5' })[1], 'VAT amount: USD 100.00 to USD 2,000.50');
    assert.equal(labels({ ...vat, value_from: '100' })[1], 'VAT amount: from USD 100.00');
    assert.equal(labels({ ...vat, value_from: '100', value_to: '100' })[1], 'VAT amount: USD 100.00');
    assert.equal(labels({ type: 'I', field: 'D', value_to: '2026-03-01' })[1], 'Due date: up to Mar 1, 2026');
    assert.deepEqual(labels({ type: 'I', field: 'E', value: 'no' })[1], 'E-invoice: No');
    assert.deepEqual(labels({ type: 'I', field: 'T', value: '123' })[1], 'Supplier TIN: 123');
    assert.deepEqual(labels({ dated_from: '2026-01-01', dated_to: '2026-03-31' }), ['Document date: Jan 1, 2026 to Mar 31, 2026']);
    assert.deepEqual(labels({ dated_from: '2026-01-01', dated_to: '2026-01-01' }), ['Document date: Jan 1, 2026']);
    assert.deepEqual(labels({ expires_from: '2026-01-01' }), ['Expiry date: from Jan 1, 2026']);
    assert.deepEqual(labels({ event_to: '2026-01-01' }), ['Event date: up to Jan 1, 2026']);
    assert.deepEqual(labels({ expired: 'no', reference: 'OR-1' }), ['Not expired', 'Reference has “OR-1”']);
    assert.deepEqual(labels({ currency: 'PHP' }), ['Amount in PHP']);
    assert.deepEqual(labels({ currency: 'PHP', amount_from: '1000' }), ['Amount: from PHP 1,000.00']);
    assert.deepEqual(labels({ sensitivity: 'unset', paper: 'unset' }), ['Sensitivity: Not recorded', 'Paper original: Not recorded']);
    assert.deepEqual(labels({ sensitivity: 'sensitive_personal', paper: 'kept' }), ['Sensitivity: Sensitive personal information', 'Paper original: We keep it']);
});

test('removing the type removes its field, and removing an amount its currency', () => {
    const active = activeFilters({ asked: { ...nothing, type: 'I', field: 'V', value: '1', currency: 'PHP', amount_to: '5' }, types, fields });
    assert.deepEqual(active.map((each) => each.clears), [
        ['type', 'field', 'value', 'value_from', 'value_to', 'value_currency'],
        ['field', 'value', 'value_from', 'value_to', 'value_currency'],
        ['currency', 'amount_from', 'amount_to'],
    ]);
});

test('"More filters" opens for a filter it hides, not for one in view', () => {
    assert.equal(hiddenInUse({ ...nothing, type: 'I', dated_from: '2026-01-01', dated_to: '2026-01-02' }), false);
    assert.equal(hiddenInUse({ ...nothing, paper: 'none' }), true);
});

test('a number that cannot be read is said, not dropped', () => {
    assert.deepEqual(filterProblems(form({ amount_from: '1,234.50', amount_to: '-3' }), fields), {});
    assert.deepEqual(Object.keys(filterProblems(form({ amount_from: 'much', amount_to: '1.234' }), fields)), ['amount_from', 'amount_to']);
    assert.deepEqual(Object.keys(filterProblems(form({ field: 'V', value_from: '1.234', value_to: 'x' }), fields)), ['value_from', 'value_to']);
    assert.deepEqual(filterProblems(form({ field: 'N', value_from: '1.234' }), fields), {});
    assert.deepEqual(Object.keys(filterProblems(form({ field: 'N', value_to: '1.2345678' }), fields)), ['value_to']);
    assert.deepEqual(filterProblems(form({ field: 'T', value: 'much' }), fields), {});
});

test('the list says how many it holds and where the page is', () => {
    assert.equal(totalLine(1, false), '1 Document');
    assert.equal(totalLine(1200, false), '1,200 Documents');
    assert.equal(totalLine(1, true), '1 Document matches');
    assert.equal(totalLine(2, true), '2 Documents match');
    const documents = Array.from({ length: 10 }) as never[];
    assert.deepEqual(paging({ total: 60, page: 2, per_page: 50, documents }), { pages: 2, line: '51 to 60 of 60' });
    assert.equal(paging({ total: 50, page: 1, per_page: 50, documents }).pages, 1);
});
