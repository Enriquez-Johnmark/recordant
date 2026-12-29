import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { type Api, choicesOf, givenBy, kindOf, nameOf, partsOf, refusalsOf, routesOf } from './api-reference.ts';

const api = JSON.parse(readFileSync(new URL('../../../docs/api/openapi.json', import.meta.url), 'utf8')) as Api;
const every = api.tags.flatMap((tag) => routesOf(api, tag.name));

test('every route is under one of the headings, with an address of its own on the page', () => {
    const described = Object.values(api.paths).flatMap((path) => Object.keys(path).filter((word) => word !== 'parameters'));
    assert.equal(every.length, described.length);
    assert.equal(new Set(every.map((route) => route.id)).size, every.length);
    assert.ok(every.every((route) => route.path.startsWith('/api/v1/')));
});

test('a value is said in words', () => {
    assert.deepEqual(kindOf({ type: 'string' }), { words: 'text', name: null });
    assert.deepEqual(kindOf({ type: ['string', 'null'], format: 'date' }), { words: 'day, as 2026-12-31, or null', name: null });
    assert.deepEqual(kindOf({ type: 'array', items: { $ref: '#/components/schemas/Link' } }), { words: 'list of', name: 'Link' });
    assert.deepEqual(kindOf({ type: 'array', items: { type: 'integer' } }), { words: 'list of number', name: null });
    assert.deepEqual(kindOf({ description: 'x' }), { words: 'anything', name: null });
    assert.deepEqual(choicesOf({ enum: ['a', null] }), ['a']);
    // And every one in the description has a kind and says what it is.
    for (const [name, schema] of Object.entries(api.components.schemas)) {
        for (const part of partsOf(schema)) {
            const kind = kindOf(part.schema);
            assert.ok(kind.name ?? kind.words, `${name}.${part.name}`);
            assert.ok(part.schema.$ref ?? part.schema.description, `${name}.${part.name} says nothing`);
        }
    }
});

test('what a route takes and gives', () => {
    const list = every.find((route) => route.id === 'get-folders-folder-documents');
    assert.ok(list);
    assert.deepEqual(list.parameters.slice(0, 2).map((one) => one.name), ['folder', 'page']);
    const given = givenBy(list.operation);
    assert.deepEqual([given.status, given.pages, given.file], ['200', true, false]);
    assert.equal(kindOf(given.schema ?? {}).name, 'ListedDocument');
    assert.deepEqual(refusalsOf(list.operation), ['401', '403', '404', '429']);
    const file = every.find((route) => route.path.endsWith('/file'));
    assert.equal(file && givenBy(file.operation).file, true);
    assert.equal(nameOf('#/components/responses/404'), '404');
});
