// The API for people who build on it (W15.1, D-240): the description that
// software reads at /api/v1/openapi.json, as a page. It needs no sign-in and
// says nothing of any company.
import { Head } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { StatusLabel } from '@/components/status-label';
import { type Api, choicesOf, givenBy, kindOf, type Parameter, type Part, partsOf, refusalsOf, type Route, routesOf, type Schema } from '@/lib/api-reference';

export default function ApiReference({ api }: { api: Api }) {
    const objects = Object.entries(api.components.schemas).filter(([name]) => name !== 'Refusal' && name !== 'Invalid');
    const messages = api.tags.find((tag) => tag.name === 'Messages');
    return (
        <div className="min-h-screen bg-background">
            <Head title="API reference" />
            <header className="bg-shell px-4 py-4 text-shell-foreground sm:px-6">
                <a href="/" className="text-[15px] font-semibold tracking-tight text-white">Recordant</a>
            </header>
            <div className="mx-auto max-w-6xl gap-12 px-4 py-8 sm:px-6 lg:grid lg:grid-cols-[13rem_minmax(0,1fr)]">
                <nav aria-label="On this page" className="mb-8 text-sm lg:sticky lg:top-8 lg:mb-0 lg:max-h-[calc(100vh-4rem)] lg:self-start lg:overflow-y-auto">
                    <ul className="flex flex-wrap gap-x-5 gap-y-1 lg:block lg:space-y-1">
                        {[...api.tags.map((tag) => tag.name), 'Refusals', 'Objects'].map((name) => (
                            <li key={name}><a href={`#${name}`} className="inline-block py-1 text-muted-foreground hover:text-foreground">{name}</a></li>
                        ))}
                    </ul>
                </nav>
                <main className="min-w-0">
                    <h1 className="text-2xl font-semibold tracking-tight">{api.info.title}</h1>
                    <div className="mt-3 max-w-prose space-y-3 text-sm">
                        {api.info.description.split('\n\n').map((text) => <p key={text}>{marked(text)}</p>)}
                        <p>
                            For your tools, the same as <a href="/api/v1/openapi.json" className="underline underline-offset-4">an OpenAPI document</a>.
                        </p>
                    </div>
                    {api.tags.filter((tag) => tag !== messages).map((tag) => (
                        <section key={tag.name} aria-labelledby={tag.name} className="mt-10">
                            <h2 id={tag.name} className="scroll-mt-6 text-lg font-semibold">{tag.name}</h2>
                            <p className="mt-1 max-w-prose text-sm text-muted-foreground">{tag.description}</p>
                            <div className="mt-4 divide-y rounded-lg border bg-card">
                                {routesOf(api, tag.name).map((route) => <OneRoute key={route.id} route={route} />)}
                            </div>
                        </section>
                    ))}
                    {messages && (
                        <section aria-labelledby={messages.name} className="mt-10">
                            <h2 id={messages.name} className="scroll-mt-6 text-lg font-semibold">{messages.name}</h2>
                            <div className="mt-1 max-w-prose space-y-3 text-sm">
                                {messages.description.split('\n\n').map((text) => <p key={text}>{marked(text)}</p>)}
                                <p>Each is a <Kind schema={{ $ref: 'Message' }} />.</p>
                            </div>
                            <dl className="mt-4 divide-y rounded-lg border bg-card text-sm">
                                {Object.entries(api.webhooks).map(([name, { post }]) => (
                                    <div key={name} className="gap-4 px-5 py-3 sm:flex">
                                        <dt className="shrink-0 font-mono text-[13px] sm:w-40">{name}</dt>
                                        <dd className="min-w-0">{post.summary}.{post.description && <span className="text-muted-foreground"> {post.description}</span>}</dd>
                                    </div>
                                ))}
                            </dl>
                        </section>
                    )}
                    <section aria-labelledby="Refusals" className="mt-10">
                        <h2 id="Refusals" className="scroll-mt-6 text-lg font-semibold">Refusals</h2>
                        <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                            {marked('Each says why in `message`, for a person to read. What does not fit is under `errors` as well, by the part it is about.')}
                        </p>
                        <dl className="mt-4 divide-y rounded-lg border bg-card text-sm">
                            {Object.entries(api.components.responses).map(([code, answer]) => (
                                <div key={code} className="flex gap-4 px-5 py-3">
                                    <dt className="font-mono">{code}</dt>
                                    <dd className="min-w-0">{marked(answer.description ?? '')}</dd>
                                </div>
                            ))}
                        </dl>
                    </section>
                    <section aria-labelledby="Objects" className="mt-10">
                        <h2 id="Objects" className="scroll-mt-6 text-lg font-semibold">Objects</h2>
                        <p className="mt-1 max-w-prose text-sm text-muted-foreground">What is sent and answered, as JSON.</p>
                        <div className="mt-4 divide-y rounded-lg border bg-card">
                            {objects.map(([name, schema]) => (
                                <section key={name} aria-labelledby={`object-${name}`} className="p-5">
                                    <h3 id={`object-${name}`} className="scroll-mt-6 font-mono text-sm font-semibold">{name}</h3>
                                    <p className="mt-1 text-sm text-muted-foreground">{marked(schema.description ?? '')}</p>
                                    <Parts parts={partsOf(schema)} sent={!('additionalProperties' in schema)} />
                                </section>
                            ))}
                        </div>
                    </section>
                </main>
            </div>
        </div>
    );
}

/** Text whose `code` is between backticks. */
function marked(text: string): ReactNode[] {
    return text.split('`').map((part, at) =>
        at % 2 === 1 ? <code key={at} className="rounded bg-muted px-1 py-0.5 font-mono text-[0.9em] break-words">{part}</code> : part);
}

function Kind({ schema }: { schema: Schema }) {
    const { words, name } = kindOf(schema);
    return <>{words}{name && <>{words && ' '}<a href={`#object-${name}`} className="underline underline-offset-4">{name}</a></>}</>;
}

function OneRoute({ route }: { route: Route }) {
    const { operation } = route;
    const given = givenBy(operation);
    const sends = operation.requestBody?.content['application/json']?.schema;
    const [inPath, asked] = (['path', 'query'] as const).map((where) => route.parameters.filter((one) => one.in === where));
    return (
        <section aria-labelledby={route.id} className="p-5 text-sm">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <h3 id={route.id} className="scroll-mt-6 text-base font-semibold">{operation.summary}</h3>
                {operation['x-scope'] ? <StatusLabel tone="neutral">{`Scope ${operation['x-scope']}`}</StatusLabel> : null}
            </div>
            <p className="mt-2 font-mono text-[13px] break-all"><span className="font-semibold">{route.method}</span> {route.path}</p>
            {operation.description && <p className="mt-2 max-w-prose">{marked(operation.description)}</p>}
            <dl className="mt-3 grid gap-x-4 gap-y-2 sm:grid-cols-[7rem_minmax(0,1fr)]">
                {inPath && inPath.length > 0 && <Line name="In the address"><Asked parameters={inPath} /></Line>}
                {asked && asked.length > 0 && <Line name="Can ask"><Asked parameters={asked} /></Line>}
                {sends && <Line name="Sends"><Kind schema={sends} /></Line>}
                <Line name="Answers">
                    {given.status}, {given.file ? 'the file' : given.schema ? <>{given.pages && 'one page: '}<Kind schema={given.schema} />{marked(' under `data`')}</> : 'an OpenAPI document'}
                </Line>
                <Line name="Refuses">{refusalsOf(operation).map((code, at) => <span key={code}>{at > 0 && ', '}<a href="#Refusals" className="underline underline-offset-4">{code}</a></span>)}</Line>
            </dl>
        </section>
    );
}

function Line({ name, children }: { name: string; children: ReactNode }) {
    return (
        <>
            <dt className="text-muted-foreground">{name}</dt>
            <dd className="min-w-0">{children}</dd>
        </>
    );
}

function Asked({ parameters }: { parameters: Parameter[] }) {
    return (
        <ul className="space-y-1">
            {parameters.map((one) => (
                <li key={one.name}><code className="font-mono text-[13px]">{one.name}</code> <span className="text-muted-foreground">{marked(one.description)}{choices(one.schema)}</span></li>
            ))}
        </ul>
    );
}

function choices(schema: Schema): ReactNode {
    const all = choicesOf(schema);
    return all.length > 0 && <> One of {marked(all.map((one) => `\`${one}\``).join(', '))}.</>;
}

function Parts({ parts, sent }: { parts: Part[]; sent: boolean }) {
    return (
        <dl className="mt-3 grid gap-x-4 gap-y-1 text-sm sm:grid-cols-[10rem_minmax(0,1fr)] sm:gap-y-2">
            {parts.map((part) => (
                <div key={part.name} className="contents">
                    <dt className="font-mono text-[13px] break-all">{part.name}</dt>
                    <dd className="mb-2 min-w-0 sm:mb-0">
                        <Kind schema={part.schema} />{sent && part.required && ', needed'}
                        {part.schema.description && <span className="block text-muted-foreground">{marked(part.schema.description)}{choices(part.schema)}</span>}
                    </dd>
                </div>
            ))}
        </dl>
    );
}
