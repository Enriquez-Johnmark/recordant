import assert from 'node:assert/strict';
import { test } from 'node:test';
import { currentSection } from './sections.ts';

const sections = [{ href: '/console' }, { href: '/console/search' }, { href: '/folders', also: '/documents' }];

test('one section is the current one, the closest', () => {
    assert.equal(currentSection(sections, '/console'), '/console');
    assert.equal(currentSection(sections, '/console?sort=name'), '/console');
    assert.equal(currentSection(sections, '/console/search'), '/console/search');
    assert.equal(currentSection(sections.toReversed(), '/console/search?page=2'), '/console/search');
    assert.equal(currentSection(sections, '/documents/01J'), '/folders');
});

test('an address that only begins like one is in no section', () => {
    assert.equal(currentSection(sections, '/consoles'), undefined);
    assert.equal(currentSection(sections, '/'), undefined);
});
