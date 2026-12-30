// What the server says, in Filipino (W15.9, D-253): "Details saved.", what is
// wrong with a form, why a file was refused. It says so in English, and a
// message is known here by its words, with a place for each value. One we
// have no Filipino for is shown as it came.
type Answers = Readonly<Record<string, string | null>>;
type Form = { readonly words: RegExp; readonly filipino: string };

const answers = (): Answers | undefined => (globalThis as { recordantAnswers?: Answers }).recordantAnswers;

let made: { of: Answers; forms: Form[] } | null = null;

/** How many letters of a message are its own. */
const own = (text: string) => text.replaceAll(/\{\d+\}/g, '').length;

/** The messages with values in them, the ones with the most words of their own first. */
function forms(of: Answers): readonly Form[] {
    if (made?.of === of) return made.forms;
    const with_values = Object.entries(of).flatMap(([text, filipino]) => (filipino !== null && text.includes('{0}') ? [{ text, filipino }] : []));
    made = {
        of,
        forms: with_values.toSorted((a, b) => own(b.text) - own(a.text)).map(({ text, filipino }) => ({
            words: new RegExp(`^${text.replaceAll(/[.*+?^$()|[\]\\]/g, String.raw`\$&`).replaceAll(/\{\d+\}/g, '(.+?)')}$`, 's'),
            filipino,
        })),
    };
    return made.forms;
}

/** `message` in Filipino, when that is the language and there is any. */
export function heard(message: string): string {
    const all = answers();
    if (!all) return message;
    const whole = all[message];
    if (typeof whole === 'string') return whole;
    for (const { words, filipino } of forms(all)) {
        const values = words.exec(message)?.slice(1);
        // `{0!}` is a sentence of ours too; any other value stays as it is.
        if (values) return filipino.replaceAll(/\{(\d+)(!?)\}/g, (_, at: string, ours: string) => {
            const value = values[Number(at)] ?? '';
            return ours ? heard(value) : value;
        });
    }
    return message;
}

const each = (value: unknown): unknown =>
    typeof value === 'string' ? heard(value) : Array.isArray(value) ? value.map(each) : value && typeof value === 'object' ? Object.fromEntries(Object.entries(value).map(([key, one]) => [key, each(one)])) : value;

/** Where a page or an answer has what the server says. Everything else in one is a company’s own. */
const SAID = new Set(['errors', 'flash', 'message', 'reject_reason']);

/** `data`, as the server sent it, with what it says in Filipino. */
export function answered<T>(data: T): T {
    if (!answers() || !data || typeof data !== 'object') return data;
    if (Array.isArray(data)) return data.map((one: unknown) => answered(one)) as T;
    return Object.fromEntries(Object.entries(data).map(([key, value]) => [key, SAID.has(key) ? each(value) : answered(value)])) as T;
}

/** The same for the body of an answer to Inertia. */
export function answeredBody<T extends { data: unknown }>(response: T): T {
    if (!answers() || typeof response.data !== 'string' || !response.data.startsWith('{')) return response;
    return { ...response, data: JSON.stringify(answered(JSON.parse(response.data))) };
}
