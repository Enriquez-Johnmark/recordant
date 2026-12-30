/** The capture record (W3.7, D-247; src/captures.rs): by which way a file arrived, and from what browser or connection. */
export type Capture = { channel: 'person' | 'template' | 'import' | 'connection' | 'portal' | 'link' | 'email'; sent_from: string };

/** "Sent from Chrome on Windows". */
export function captureSaid({ channel, sent_from }: Capture): string {
    switch (channel) {
        case 'person': return `Sent from ${sent_from}`;
        case 'template': return `Made from a template, in ${sent_from}`;
        case 'import': return `Sent in an import, from ${sent_from}`;
        case 'portal': return `Sent in the client portal by ${sent_from}, who is outside the company`;
        case 'link': return `Sent through an upload link for ${sent_from}, who is outside the company`;
        case 'email': return `Sent by email from ${sent_from}`;
        case 'connection': return `Sent by the connection “${sent_from}”`;
    }
}
