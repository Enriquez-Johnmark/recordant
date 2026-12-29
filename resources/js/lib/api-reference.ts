// Reads the description of the API (docs/api/openapi.json, W15.1) for the page
// that shows it: only the words of OpenAPI that the description uses, which
// tests/api.rs holds it to.

export type Schema = {
    $ref?: string;
    type?: string | string[];
    description?: string;
    enum?: (string | null)[];
    format?: string;
    items?: Schema;
    properties?: Record<string, Schema>;
    required?: string[];
};
type Content = Record<string, { schema: Schema }>;
export type Parameter = { name: string; in: 'path' | 'query'; description: string; schema: Schema };
export type Answer = { $ref?: string; description?: string; content?: Content };
export type Operation = {
    tags: string[];
    summary: string;
    description?: string;
    'x-scope'?: string;
    parameters?: Parameter[];
    requestBody?: { content: Content };
    responses: Record<string, Answer>;
    security?: unknown[];
};
type Path = { parameters?: Parameter[] } & Partial<Record<Method, Operation>>;
export type Api = {
    info: { title: string; description: string };
    servers: { url: string }[];
    tags: { name: string; description: string }[];
    paths: Record<string, Path>;
    /** What we send to a connection's software (W15.2, D-241). */
    webhooks: Record<string, { post: Operation }>;
    components: { schemas: Record<string, Schema>; responses: Record<string, Answer> };
};

const METHODS = ['get', 'post', 'delete'] as const;
type Method = (typeof METHODS)[number];

export type Route = { id: string; method: Uppercase<Method>; path: string; parameters: Parameter[]; operation: Operation };

/** The routes of `tag`, in the order of the description. */
export function routesOf(api: Api, tag: string): Route[] {
    const base = api.servers[0]?.url ?? '';
    return Object.entries(api.paths).flatMap(([path, of]) =>
        METHODS.flatMap((method) => {
            const operation = of[method];
            if (!operation?.tags.includes(tag)) return [];
            return [{
                id: `${method}${path.replace(/[^a-z]+/gi, '-').replace(/-$/, '')}`,
                method: method.toUpperCase() as Uppercase<Method>,
                path: `${base}${path}`,
                parameters: [...(of.parameters ?? []), ...(operation.parameters ?? [])],
                operation,
            }];
        }));
}

export const nameOf = (ref: string) => ref.split('/').at(-1) ?? ref;

/** What a value is, in words, with the name of what it holds when that has one of its own. */
export function kindOf(schema: Schema): { words: string; name: string | null } {
    if (schema.$ref) return { words: '', name: nameOf(schema.$ref) };
    const types = [schema.type ?? 'anything'].flat();
    const type = types.find((one) => one !== 'null') ?? 'anything';
    const empty = types.includes('null') ? ', or null' : '';
    if (type === 'array') {
        const of = kindOf(schema.items ?? {});
        return { words: `list of${of.name ? '' : ` ${of.words}`}`, name: of.name };
    }
    const formats: Record<string, string> = { date: 'day, as 2026-12-31', 'date-time': 'time, as 2026-12-31T09:00:00Z', binary: 'the file' };
    const words: Record<string, string> = { string: 'text', integer: 'number', boolean: 'true or false', object: 'object' };
    return { words: `${formats[schema.format ?? ''] ?? words[type] ?? type}${empty}`, name: null };
}

/** What it can be, when it is one of a few. */
export const choicesOf = (schema: Schema) => (schema.enum ?? []).filter((one) => one !== null);

export type Part = { name: string; schema: Schema; required: boolean };

export function partsOf(schema: Schema): Part[] {
    return Object.entries(schema.properties ?? {}).map(([name, part]) => ({ name, schema: part, required: schema.required?.includes(name) ?? false }));
}

/** What a route answers when it did what was asked: its status, and what is under `data`. */
export function givenBy(operation: Operation): { status: string; schema: Schema | null; pages: boolean; file: boolean } {
    const [status = '', answer] = Object.entries(operation.responses).find(([code]) => code.startsWith('2')) ?? [];
    const content = answer?.content ?? {};
    const schema = content['application/json']?.schema;
    return { status, schema: schema?.properties?.data ?? null, pages: Boolean(schema?.properties?.total), file: 'application/octet-stream' in content };
}

/** The refusals a route can give. */
export const refusalsOf = (operation: Operation) => Object.keys(operation.responses).filter((code) => !code.startsWith('2')).toSorted();
