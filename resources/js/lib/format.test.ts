// W1.12: times are shown in Manila time, whatever zone the test machine uses.
// Run with `npm test` (Node's own test runner; no extra packages).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { formatAmount, formatCents, formatCount, formatDate, formatDay, formatMonth, formatTime, formatTin } from './format.ts';

test('a UTC evening is the next morning in Manila', () => {
    assert.equal(formatTime('2026-12-10T16:30:00Z'), 'Dec 11, 12:30 AM');
});

test('the year turns over at Manila midnight, not UTC midnight', () => {
    assert.equal(formatTime('2026-12-31T23:59:00+00:00'), 'Jan 1, 07:59 AM');
    assert.equal(formatTime('2026-12-31T15:59:00Z'), 'Dec 31, 11:59 PM');
});

test('the same instant reads the same in any offset', () => {
    const manila = formatTime('2026-12-10T09:05:00+08:00');
    assert.equal(manila, 'Dec 10, 09:05 AM');
    assert.equal(formatTime('2026-12-10T01:05:00Z'), manila);
    assert.equal(formatTime('2026-12-09T20:05:00-0500'), manila);
});

test('microseconds from the server are accepted', () => {
    assert.equal(formatTime('2026-12-10T08:00:00.123456Z'), 'Dec 10, 04:00 PM');
});

test('a time without an offset is refused, not guessed', () => {
    assert.throws(() => formatTime('2026-12-10T08:00:00'), RangeError);
    assert.throws(() => formatTime('2026-12-10 08:00:00'), RangeError);
    assert.throws(() => formatTime('not a time Z'), RangeError);
    assert.throws(() => formatTime(''), RangeError);
});

test('a date is the Manila calendar date', () => {
    assert.equal(formatDate('2026-12-10T16:30:00Z'), 'Dec 11, 2026');
    assert.equal(formatDate('2026-12-31T16:00:00Z'), 'Jan 1, 2027');
    assert.throws(() => formatDate('2026-12-10'), RangeError);
});

test('a TIN is grouped as on the BIR certificate', () => {
    assert.equal(formatTin('123456789'), '123-456-789');
    assert.equal(formatTin('123456789000'), '123-456-789-000');
    assert.equal(formatTin('12345678900000'), '123-456-789-00000');
    assert.equal(formatTin('1234'), '1234');
    assert.equal(formatTin('1234567890'), '1234567890');
});

test('a calendar day is that day, in any zone', () => {
    assert.equal(formatDay('2026-03-01'), 'Mar 1, 2026');
    assert.equal(formatDay('2026-12-31'), 'Dec 31, 2026');
    assert.throws(() => formatDay('2026-13-01'), RangeError);
    assert.throws(() => formatDay('2026-03-01T00:00:00Z'), RangeError);
});

test('a month is the one in Manila', () => {
    assert.equal(formatMonth('2026-12-01'), 'December 2026');
    assert.throws(() => formatMonth('2026-12'), RangeError);
});

test('an amount keeps every digit and is grouped by thousands', () => {
    assert.equal(formatAmount('1234.5', 'PHP'), 'PHP 1,234.50');
    assert.equal(formatAmount('90071992547409931234.56', 'PHP'), 'PHP 90,071,992,547,409,931,234.56');
    assert.equal(formatAmount('-999', 'USD'), 'USD -999.00');
    assert.equal(formatAmount('much', 'USD'), 'USD much');
});

test('a count is grouped in thousands', () => {
    assert.equal(formatCount(57), '57');
    assert.equal(formatCount(1234567), '1,234,567');
});

test('an amount in cents is one in dollars', () => {
    assert.equal(formatCents(0), 'US$0.00');
    assert.equal(formatCents(5), 'US$0.05');
    assert.equal(formatCents(1000), 'US$10.00');
});
