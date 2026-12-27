import assert from 'node:assert/strict';
import { test } from 'node:test';
import { codeOn, offLine, sumLine } from './findings.ts';

const lines = { page: 1, columns: ['Qty', 'Amount'], amounts: 1, rows: [['1', '50.00']], off: [], total: null, adds_up: false, more: false };

test('a code is named with its kind and its page', () => {
    assert.equal(codeOn({ number: 'OR-1', page: 1, square: true }), 'the QR code on page 1');
    assert.equal(codeOn({ number: 'OR-1', page: 3, square: false }), 'the barcode on page 3');
});

test('it says whether the amounts add up, and to what', () => {
    assert.equal(sumLine(lines), 'No total was found below them, so nothing says whether all lines are here.');
    assert.equal(sumLine({ ...lines, total: ['Kabuuan', '50.00'], adds_up: true }), 'The amounts add up to Kabuuan, 50.00.');
    assert.equal(sumLine({ ...lines, total: ['', '60.00'] }), 'The amounts don’t add up to the total, 60.00.');
});

test('lines to look at again are counted from one', () => {
    assert.equal(offLine([]), null);
    assert.equal(offLine([0]), 'Check line 1: its quantity times its price is not its amount.');
    assert.equal(offLine([0, 2]), 'Check lines 1 and 3: quantity times price is not the amount.');
    assert.equal(offLine([0, 1, 2, 3, 4]), 'Check lines 1, 2, 3, 4 and 5: quantity times price is not the amount.');
    assert.equal(offLine([0, 1, 2, 3, 4, 5]), 'Check the 6 marked lines: quantity times price is not the amount.');
});
