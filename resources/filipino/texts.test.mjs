import assert from 'node:assert/strict';
import { test } from 'node:test';
import { textsOf } from './texts.mjs';

const found = (code) => textsOf(code, 'page.tsx').found.map(({ text }) => text);
const made = (code) => textsOf(code, 'page.tsx').code.toString().replace(/^import .*\n/, '');

test('what someone reads is found, wherever it stands', () => {
    assert.deepEqual(found('const Page = () => <p title="Read me" className="Big flex" id="Main">Send it</p>;'), ['Send it', 'Read me']);
    assert.deepEqual(found("const all = { label: 'Inbox', to: '/inbox', name: 'is_admin' };"), ['Inbox']);
    assert.deepEqual(found("const line = (n) => (n === 1 ? '1 page' : `${n} pages`);"), ['1 page', '{0} pages']);
    assert.deepEqual(found("const line = (n) => `${n} files ${n === 1 ? 'is' : 'are'} here`;"), ['{0} files {1} here', 'is', 'are']);
});

test('what is compared, sent or looked up is left alone', () => {
    for (const code of [
        "const ended = state === 'Ended early';",
        "import One from 'The file';",
        "const has = all.includes('A word');",
        "const type: 'Some text' = value;",
        "const box = cn('Big flex', 'text-sm font-medium');",
        "switch (what) { case 'A thing': break; }",
        "const by = all['Some name'];",
        'const to = `/documents/${id}/move it`;',
        "fetch('/scan', { cache: 'no-store' });",
    ]) assert.deepEqual(found(code), [], code);
});

test('a sentence is one text, with a place for each value, bold word and link', () => {
    assert.deepEqual(found('const Page = () => <p>Tap <b>Send</b> before {day}, or <Link href="/x">go back</Link>.</p>;'), ['Tap <1>Send</1> before {3}, or <5>go back</5>.']);
    assert.deepEqual(found('const Page = () => <Button><Icon /> Upload files</Button>;'), ['Upload files']);
    assert.deepEqual(found('const Page = () => <p>Printers &amp; Scanners\n   of {name}</p>;'), ['Printers & Scanners of {1}']);
});

test('a page with something of its own called `said` still gets the look-up', () => {
    const { code } = textsOf("const Page = () => { const said = 'x'; return <p title={said}>Send it</p>; };", 'page.tsx');
    assert.match(code.toString(), /^import \{ said as \$said \} from .*\n.*title=\{said\}>\{\$said\("Send it"\)\}/);
});

test('what a component of ours is given to say is found too', () => {
    assert.deepEqual(found('const Page = () => <Ask submitLabel="Let them in" variant="Big one" none="None" name="reason" />;'), ['Let them in', 'None']);
    assert.deepEqual(found("const more = open ? ' · takes longer than usual' : ', so far';"), [' · takes longer than usual', ', so far']);
});

test('only a text with Filipino gets a look-up, and the rest of the page stays as written', () => {
    const page = "const Page = () => <p title=\"Read me\">{n ? 'Two words' : `${n} of them`}</p>;";
    assert.equal(textsOf(page, 'page.tsx', () => false).code.hasChanged(), false);
    assert.equal(made(page), 'const Page = () => <p title={$said("Read me")}>{n ? $said("Two words") : $saidWith("{0} of them", [n])}</p>;');
    assert.equal(made('const Pick = () => <option>{n} of {all ? \'all of them\' : \'\'}</option>;'), 'const Pick = () => <option>{$saidWith("{0} of {2}", [n, \'\', all ? $said("all of them") : \'\'])}</option>;');
});
