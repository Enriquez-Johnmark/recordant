import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { afterEach, test } from 'node:test';
import { answered, answeredBody, heard } from './answers.ts';

const speak = () => Object.assign(globalThis, { recordantAnswers: JSON.parse(readFileSync(new URL('../../filipino/answers.json', import.meta.url), 'utf8')) });
afterEach(() => Object.assign(globalThis, { recordantAnswers: undefined }));

test('without Filipino what the server says is as it came', () => {
    const page = { props: { errors: { name: 'Enter the name.' }, flash: { status: 'Details saved.' } } };
    assert.equal(answered(page), page);
    assert.equal(heard('Details saved.'), 'Details saved.');
});

test('a message is known by its words, and its values stay as they are', () => {
    speak();
    assert.equal(heard('Details saved.'), 'Na-save ang mga detalye.');
    assert.equal(heard('There is already a Contact “Santos (Main) & Co.”.'), 'Mayroon nang Contact na “Santos (Main) & Co.”.');
    assert.equal(heard('There is already a Contact “A”, and “B” has this TIN.'), 'Mayroon nang Contact na “A”, at nasa “B” ang TIN na ito.');
    // The longer one, though the shorter could be read into it.
    assert.equal(heard("You've joined Acme. Confirm it's you to start working there."), 'Sumali ka na sa Acme. Patunayang ikaw ito para makapagsimula roon.');
    assert.equal(heard('The name field is required.'), 'Kailangan ito.');
    assert.equal(heard('A sentence nobody wrote.'), 'A sentence nobody wrote.');
});

test('one of our sentences inside another is in Filipino too', () => {
    speak();
    assert.equal(heard("You switched to Acme in another tab. Reload the page to continue."), 'Lumipat ka sa Acme sa ibang tab. I-reload ang page para magpatuloy.');
    // What a company typed is not one, whatever it says.
    assert.equal(heard('“Access ended.” restored.'), 'Naibalik ang “Access ended.”.');
});

test('only what the server says is changed in a page', () => {
    speak();
    const page = {
        props: {
            errors: { 'people.0.name': ['Enter this contact person’s name.'] },
            comments: [{ says: 'Details saved.' }],
            document: { title: 'Details saved.', arriving: [{ filename: 'Details saved.', reject_reason: 'The file is empty.' }] },
        },
        flash: { status: 'Details saved.' },
    };
    const { data } = answeredBody({ status: 200, data: JSON.stringify(page) });
    assert.deepEqual(JSON.parse(data), {
        props: {
            errors: { 'people.0.name': ['Ilagay ang pangalan ng contact person na ito.'] },
            comments: [{ says: 'Details saved.' }],
            document: { title: 'Details saved.', arriving: [{ filename: 'Details saved.', reject_reason: 'Walang laman ang file.' }] },
        },
        flash: { status: 'Na-save ang mga detalye.' },
    });
    assert.equal(answeredBody({ data: '<html>' }).data, '<html>');
});
