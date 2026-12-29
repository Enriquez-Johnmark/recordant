import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Fact } from './facts.ts';
import { alsoLine, type Answer, type Asked, choiceLabel, detailsLine, factsTitle, formOf, inUse, NOTHING, placeOf, problemsOf, resultLine, toSend, withoutFilters, stepped, suggestedLine } from './search.ts';

const asked: Asked = {
    text: 'OR Meralco', as_typed: false, history: false, type: 'receipts', folder: null, contact: null, project: null, dated_from: null, dated_to: null,
    currency: null, amount_from: null, amount_to: null, status: null, sort: null, page: 2, true_on: null,
};
const answer: Answer = { asked, read_as: { text: 'OR', type_name: 'Payment Receipt' }, also: [], meant: null, documents: [], total: 0, types: [], folders: [] };
const form = formOf(asked);

test('the form shows what was applied, and starts at the first page', () => {
    assert.deepEqual(form, { ...NOTHING, text: 'OR Meralco', type: 'receipts' });
    assert.deepEqual(formOf(null), NOTHING);
    // The pesos the server adds are no filter of their own.
    assert.equal(formOf({ ...asked, amount_from: '5', currency: 'PHP' }).currency, '');
    assert.equal(formOf({ ...asked, currency: 'PHP' }).currency, 'PHP');
    assert.equal(formOf({ ...asked, amount_to: '5', currency: 'USD' }).currency, 'USD');
    assert.equal(formOf({ ...asked, as_typed: true }).as_typed, 'yes');
    assert.equal(formOf({ ...asked, history: true }).history, 'yes');
});

test('a type that a word was read as goes with the word', () => {
    assert.equal(toSend({ ...form, text: 'lease' }, answer).type, '');
    // One chosen by hand stays.
    assert.equal(toSend({ ...form, text: 'lease', type: 'leases' }, answer).type, 'leases');
    assert.equal(toSend({ ...form, text: 'lease' }, { ...answer, read_as: null }).type, 'receipts');
    assert.deepEqual(toSend({ ...form, sort: 'title' }, answer), { ...form, sort: 'title' });
    // Every type, for the same words, means the word itself.
    assert.equal(toSend({ ...form, type: '' }, answer).as_typed, 'yes');
    assert.equal(toSend({ ...form, type: '' }, { ...answer, read_as: null }).as_typed, '');
    // Which holds for these words alone.
    const typed = { ...answer, read_as: null, asked: { ...asked, as_typed: true, type: null } };
    assert.equal(toSend({ ...formOf(typed.asked), folder: 'one' }, typed).as_typed, 'yes');
    assert.equal(toSend({ ...formOf(typed.asked), text: 'SI' }, typed).as_typed, '');
    assert.deepEqual(toSend(form, null), form);
});

test('Facts are shown with their day, and none only where a day was asked for', () => {
    const found = { on: '2026-12-29', sure: true, facts: [{} as Fact] };
    const none = { ...found, facts: [] };
    const onADay = { ...asked, true_on: '2026-12-29' };
    assert.equal(factsTitle(found, asked), 'Facts true today');
    assert.equal(factsTitle(found, onADay), 'Facts true on Dec 29, 2026');
    assert.equal(factsTitle(none, onADay), 'Facts true on Dec 29, 2026');
    assert.equal(factsTitle(none, asked), null);
    assert.equal(factsTitle(null, onADay), null);
    assert.equal(formOf(onADay).true_on, '2026-12-29');
    assert.deepEqual(inUse({ ...NOTHING, true_on: '2026-12-29' }), { all: 1, further: 1 });
});

test('filters are counted and cleared, the words and the order kept', () => {
    const used = { ...form, history: 'yes', sort: 'title', status: 'expired', contact: 'c', amount_to: '5' };
    assert.deepEqual(inUse(used), { all: 4, further: 2 });
    assert.deepEqual(withoutFilters(used), { ...NOTHING, text: 'OR Meralco', history: 'yes', sort: 'title' });
});

test('an amount that cannot be read is said to be one', () => {
    assert.deepEqual(problemsOf({ ...NOTHING, amount_from: '1,234.50', amount_to: '9' }), {});
    assert.deepEqual(Object.keys(problemsOf({ ...NOTHING, amount_from: 'much', amount_to: '1.234' })), ['amount_from', 'amount_to']);
});

test('results are said in words', () => {
    assert.deepEqual([0, 1, 1234].map(resultLine), ['No results', '1 result', '1,234 results']);
    const [resibo, upa] = [{ text: 'resibo', words: ['receipt'] }, { text: 'upa', words: ['rent', 'lease'] }];
    assert.equal(alsoLine([resibo]), '“resibo” also finds “receipt”.');
    assert.equal(alsoLine([resibo, upa]), '“resibo” also finds “receipt”; “upa” also finds “rent”, “lease”.');
    assert.equal(choiceLabel({ id: 'a', name: 'Contract' }), 'Contract');
    assert.equal(choiceLabel({ id: 'a', name: 'Contract', documents: 0 }), 'Contract (0)');
    const result = {
        id: 'a', title: 'Bill', type_name: 'Invoice', folder: 'Finance › Payables', reference: null, document_date: '2026-03-31', amount: '8452.30', currency: 'PHP',
        expired: false, official: true, waiting_draft: null, snippet: null,
    };
    assert.equal(detailsLine(result), 'Invoice · Finance › Payables · Mar 31, 2026 · PHP 8,452.30');
    assert.equal(placeOf({ state: 'official', version: 1, page: 2 }), 'Page 2');
    assert.equal(placeOf({ state: 'draft', version: 3, page: 2 }), 'Draft, Version 3, page 2');
    assert.equal(placeOf({ state: 'withdrawn', version: 1, page: 4 }), 'Withdrawn, Version 1, page 4');
    assert.equal(placeOf({ state: 'superseded', version: 2, page: 1 }), 'Superseded, Version 2, page 1');
});

test('the arrow keys go through the suggestions and back to the box', () => {
    const places = [-1, 0, 1, 2];
    assert.deepEqual(places.map((at) => stepped(at, 3, 'ArrowDown')), [0, 1, 2, -1]);
    assert.deepEqual(places.map((at) => stepped(at, 3, 'ArrowUp')), [2, -1, 0, 1]);
});

test('how many Documents are suggested is said', () => {
    assert.equal(suggestedLine(0), '');
    assert.match(suggestedLine(1), /^1 Document suggested/);
    assert.match(suggestedLine(4), /^4 Documents suggested/);
});
