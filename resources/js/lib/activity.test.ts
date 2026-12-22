// W5.4 (D-162): the Activity page's address, filters and export messages.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { aboutIn, activeFilters, activityQuery, dayProblem, exportRefusal, fileName, filtersOf } from './activity.ts';

const none = { person: null, kind: null, from: null, to: null };

test('the address holds only the filters in use', () => {
    assert.equal(activityQuery(filtersOf(none)), '');
    assert.equal(
        activityQuery({ ...filtersOf({ person: 7, kind: 'access', from: '2026-12-01', to: null }), about: 'ABC', before: 'XYZ' }),
        '?about=ABC&person=7&kind=access&from=2026-12-01&before=XYZ',
    );
    assert.equal(aboutIn('/activity?kind=access&about=ABC'), 'ABC');
    assert.equal(aboutIn('/activity?about='), null);
    assert.equal(aboutIn('/activity'), null);
});

test('each filter in use is named, and clears itself', () => {
    const lists = { people: [{ id: 7, name: 'Pia Lim' }], kinds: [{ value: 'access', label: 'Views, downloads and exports' }] };
    assert.deepEqual(activeFilters({ asked: none, about: null, ...lists }), []);
    assert.deepEqual(
        activeFilters({ asked: { person: 7, kind: 'access', from: '2026-12-01', to: '2026-12-22' }, about: { name: 'Lease' }, ...lists }),
        [
            { clears: 'about', label: 'Everything about Lease' },
            { clears: 'person', label: 'Pia Lim' },
            { clears: 'kind', label: 'Views, downloads and exports' },
            { clears: 'from', label: 'From Dec 1, 2026' },
            { clears: 'to', label: 'To Dec 22, 2026' },
        ],
    );
    // The same words whether it cannot be opened or never was.
    assert.equal(activeFilters({ asked: none, about: { name: null }, ...lists })[0]?.label, 'Everything about one Document, Folder or Contact');
});

test('a last day before the first is caught', () => {
    assert.equal(dayProblem({ from: '2026-12-02', to: '2026-12-01' }), 'This is before the first day.');
    assert.equal(dayProblem({ from: '2026-12-01', to: '2026-12-01' }), null);
    assert.equal(dayProblem({ from: '2026-12-02', to: '' }), null);
    assert.equal(dayProblem({ from: '', to: '2026-12-01' }), null);
});

test('no file always comes with a reason', () => {
    assert.equal(exportRefusal(422, {}, { rows: 'Choose a shorter period.' }), 'Choose a shorter period.');
    assert.equal(exportRefusal(503, { message: 'Not recorded.' }, {}), 'Not recorded.');
    assert.equal(exportRefusal(409, { message: 'Reload.' }, {}), 'Reload.');
    assert.match(exportRefusal(429, { message: 'Too Many Requests' }, {}), /Wait a minute/);
    assert.match(exportRefusal(403, { message: 'Forbidden' }, {}), /no longer allows/);
    assert.match(exportRefusal(500, { message: 'Server Error' }, {}), /could not be made/);
    assert.match(exportRefusal(0, null, {}), /could not be made/);
});

test('the file keeps the name the server gave it', () => {
    assert.equal(fileName('attachment; filename=recordant-activity-2026-12-22.csv'), 'recordant-activity-2026-12-22.csv');
    assert.equal(fileName('attachment; filename="a-1.csv"'), 'a-1.csv');
    assert.equal(fileName(null), 'recordant-activity.csv');
});
