/** The capture record (W3.7, D-247; src/captures.rs): by which way a file arrived, and from what browser or connection. */
export type Capture = { channel: 'person' | 'template' | 'import' | 'connection'; sent_from: string };

/** "Sent from Chrome on Windows". */
export function captureSaid({ channel, sent_from }: Capture): string {
    switch (channel) {
        case 'person': return `Sent from ${sent_from}`;
        case 'template': return `Made from a template, in ${sent_from}`;
        case 'import': return `Sent in an import, from ${sent_from}`;
        case 'connection': return `Sent by the connection “${sent_from}”`;
    }
}
