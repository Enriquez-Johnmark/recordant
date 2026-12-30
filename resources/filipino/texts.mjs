// Finds every text we wrote in a file of the front end, for Filipino (W15.9,
// D-253). Pages are written in English as before: the build puts a look-up
// around each text (`plugin.mjs`), and `scripts/filipino.mjs` lists those
// without Filipino. Only what is written in our own code is ever looked up,
// never what a company typed.
import { MagicString } from 'magic-string';
import { parseSync } from 'vite';

/** Attributes someone reads or hears. */
const READ = /^(title|label|placeholder|aria-label|aria-description|description|alt|hint)$/;
/** What our own components are given that nobody reads. */
const UNREAD = /^(?:className|class|style|href|id|data-.*|type|role|value|variant|size|tone|as|asChild|rel|target|method|src|htmlFor|autoComplete|inputMode|pattern)$/;
/** Elements that belong to the sentence they stand in. */
const INLINE = /^(a|b|em|strong|span|Link)$/;
/** Elements that take text and nothing else. */
const TEXT_ONLY = /^(option|title|Head)$/;
const HERE = '@/lib/language';

const letters = (text) => /\p{L}{2}/u.test(text);

/** What React makes of the text between two tags. */
function cleaned(raw) {
    const lines = raw.split(/\r\n|\n|\r/);
    const last = lines.findLastIndex((line) => /[^ \t]/.test(line));
    let text = '';
    for (const [at, line] of lines.entries()) {
        let kept = line.replaceAll('\t', ' ');
        if (at > 0) kept = kept.replace(/^ +/, '');
        if (at < lines.length - 1) kept = kept.replace(/ +$/, '');
        if (kept) text += at < last ? `${kept} ` : kept;
    }
    return text.replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&');
}

const nameOf = (element) => (element?.type === 'JSXElement' && element.openingElement.name.type === 'JSXIdentifier' ? element.openingElement.name.name : '');

const quoted = (text) => JSON.stringify(text);
/** Whether a part of an element is of its sentence, as an icon is not. */
const isSaid = ({ node, text }) => text !== null || node.type === 'JSXExpressionContainer';
/** The words of a part in bold or in a link, when it is nothing but words. */
const inside = ({ node }) => (INLINE.test(nameOf(node)) && node.children.length === 1 && node.children[0].type === 'JSXText' ? cleaned(node.children[0].value) : null);

/** Class names, and what a list is ordered by. */
const MACHINE = /(?:^|\s)(?:bg|text|border|flex|grid|gap|size|[mpwh][trblxy]?)-|\b(?:asc|desc)$|\b0{5,}\b|\(min-width/;
/** Whether a string in an expression could be read by someone, by its looks. */
const looksRead = (text) => letters(text) && !MACHINE.test(text) && (/^(?:1 \p{L}|\d+-\p{Ll}+ | ?[·,;(–] ?\p{L})/u.test(text) || /^ \p{L}[^/_=#]* /u.test(text) || /^\p{Lu}\p{Ll}-\p{Ll}+$/u.test(text) || (/^[\p{Lu}“]/u.test(text) && !/^[A-Z][A-Za-z]*(?:[/_-]|[a-z][A-Z])\S*$|^[A-Z0-9_]+$/.test(text)) || /^\p{Ll}[^/_=#:]* [^/_=#:]*$/u.test(text));

/** One of two words, for one and for many: `count === 1 ? 'is' : 'are'`. */
const oneOrMany = (node, parent, key) =>
    (parent.type === 'ConditionalExpression' && key !== 'test' && parent.test.type === 'BinaryExpression' && [parent.test.right, parent.test.left].some((side) => side.type === 'Literal' && side.value === 1)) ||
    (parent.type === 'CallExpression' && key === 'arguments' && /^(?:counted|plural)$/.test(parent.callee.name ?? '')) ||
    (parent.type === 'Property' && key === 'value' && /^(?:one|many)$/.test(parent.key.name ?? ''));

/** Places whose strings are compared or looked up, never shown. */
function compared(node, parent, key) {
    if (parent.type === 'BinaryExpression') return parent.operator !== '+';
    if (parent.type === 'SwitchCase') return key === 'test';
    if (parent.type === 'Property' || parent.type === 'MemberExpression') return key === 'key' || key === 'property';
    if (parent.type === 'CallExpression' && key === 'arguments') {
        const { callee } = parent;
        const called = callee.type === 'MemberExpression' ? callee.property.name : callee.name;
        return /^(includes|startsWith|endsWith|indexOf|split|has|get|set|getItem|setItem|querySelector|DateTimeFormat|cn|cva)$/.test(called ?? '');
    }
    return /^(ImportDeclaration|ExportNamedDeclaration|ExportAllDeclaration|ImportExpression|JSXAttribute|TaggedTemplateExpression|NewExpression)$/.test(parent.type) && !(parent.type === 'NewExpression' && /Error|Refused|Dropped|Unreadable|NotAZip/.test(parent.callee.name ?? ''));
}

/**
 * Every text of `code`, as one line with a place `{0}` for each value and
 * `<0>…</0>` for each part in bold or in a link, and the code with a look-up
 * around each that `wanted` says yes to.
 */
export function textsOf(code, file, wanted = () => true) {
    const { program, errors } = parseSync(file, code);
    if (errors.length > 0) throw new Error(`${file}: ${errors[0].message}`);
    const out = new MagicString(code);
    const found = [];
    const used = new Set();
    const say = (text, sure, node) => {
        found.push({ text, sure, at: node.start });
        return wanted(text);
    };

    function sentence(element) {
        const parts = element.children.map((node) => ({ node, text: node.type === 'JSXText' ? cleaned(node.value) : null }))
            .filter(({ node, text }) => (node.type === 'JSXText' ? text !== '' : node.type !== 'JSXExpressionContainer' || node.expression.type !== 'JSXEmptyExpression'));
        // An icon before the words is no part of them.
        const from = parts.findIndex(isSaid);
        const to = parts.findLastIndex(isSaid);
        const own = from < 0 ? [] : parts.slice(from, to + 1);
        if (!own.some(({ text }) => text !== null && letters(text))) return new Set();

        if (own.length === 1) {
            const [{ node, text }] = own;
            const words = text.trim();
            if (say(words, true, node)) {
                used.add('said');
                const [before, after] = [text.startsWith(' ') ? "{' '}" : '', text.endsWith(' ') ? "{' '}" : ''];
                out.overwrite(node.start, node.end, `${before}{$said(${quoted(words)})}${after}`);
            }
            return new Set();
        }
        const taken = new Set();
        const pattern = own.map((part, at) => {
            if (part.text !== null) return part.text;
            const words = inside(part);
            if (words === null) return `{${at}}`;
            return `<${at}>${words}</${at}>`;
        }).join('');
        if (say(pattern.trim(), true, own[0].node)) {
            const words = pattern.trim();
            const [start, end] = [own[0].node.start, own.at(-1).node.end];
            if (TEXT_ONLY.test(nameOf(element))) {
                used.add('saidWith');
                let done = start;
                let before = `{$saidWith(${quoted(words)}, [`;
                for (const [at, { node, text }] of own.entries()) {
                    if (text !== null) before += "''";
                    else {
                        out.overwrite(done, node.expression.start, before);
                        [done, before] = [node.expression.end, ''];
                    }
                    if (at < own.length - 1) before += ', ';
                }
                out.overwrite(done, end, `${before}])}`);
                return new Set();
            }
            used.add('sentence');
            out.appendLeft(start, `{$sentence(${quoted(words)}, <>`);
            out.prependRight(end, '</>)}');
        }
        for (const part of own) if (part.text === null && inside(part) !== null) taken.add(part.node);
        return taken;
    }

    function visit(node, parent, key) {
        if (Array.isArray(node)) {
            for (const one of node) visit(one, parent, key);
            return;
        }
        if (!node || typeof node.type !== 'string') return;
        if (/^TS(?!As|Satisfies|NonNull)/.test(node.type)) return;
        let taken = new Set();
        if (node.type === 'JSXElement' || node.type === 'JSXFragment') {
            taken = sentence(node);
        } else if (node.type === 'JSXAttribute') {
            if (node.value?.type === 'Literal') {
                const name = String(node.name.name ?? '');
                const read = READ.test(name) ? letters(node.value.value) : /^\p{Lu}/u.test(parent.name?.name ?? '') && !UNREAD.test(name) && looksRead(node.value.value);
                if (read && say(node.value.value, true, node)) {
                    used.add('said');
                    out.overwrite(node.value.start, node.value.end, `{$said(${quoted(node.value.value)})}`);
                }
                return;
            }
            if (/^(className|class|style|href|id|data-)/.test(node.name.name ?? '')) return;
        } else if ((node.type === 'Literal' && typeof node.value === 'string') || (node.type === 'TemplateLiteral' && node.expressions.length === 0)) {
            const text = node.type === 'Literal' ? node.value : node.quasis[0].value.cooked;
            if (!compared(node, parent, key) && (looksRead(text) || (letters(text) && !text.includes('/') && oneOrMany(node, parent, key))) && say(text, false, node)) {
                used.add('said');
                out.overwrite(node.start, node.end, `$said(${quoted(text)})`);
            }
            return;
        } else if (node.type === 'TemplateLiteral' && !compared(node, parent, key)) {
            const text = node.quasis.map((piece, at) => piece.value.cooked + (at < node.expressions.length ? `{${at}}` : '')).join('');
            const words = node.quasis.map((piece) => piece.value.cooked).join('');
            if (/\s/.test(text) && letters(words) && !/[/=#]|\b(?:flex|grid)\b/.test(words) && !MACHINE.test(words) && say(text, false, node)) {
                used.add('saidWith');
                out.overwrite(node.start, node.expressions[0].start, `$saidWith(${quoted(text)}, [`);
                for (const [at, one] of node.expressions.entries()) {
                    const next = node.expressions[at + 1];
                    out.overwrite(one.end, next ? next.start : node.end, next ? ', ' : '])');
                }
            }
        }
        for (const [name, child] of Object.entries(node)) {
            if (name === 'parent' || typeof child !== 'object') continue;
            if (name === 'children' && taken.size > 0) {
                for (const one of child) {
                    // Its words are in the sentence; what else it says is not.
                    if (taken.has(one)) visit(one.openingElement, one, 'openingElement');
                    else visit(one, node, name);
                }
            } else visit(child, node, name);
        }
    }
    visit(program, null, null);
    // Under names no page has: one that calls something of its own `said`
    // would hide the look-up, and nothing but a browser would notice.
    if (used.size > 0) out.prepend(`import { ${[...used].map((name) => `${name} as $${name}`).join(', ')} } from '${HERE}';\n`);
    return { found, code: out };
}
