// Reading a ZIP file in the browser (W15.4, D-220): its list of files, and
// each file when its turn comes. Only what is needed of it is read, so a ZIP
// of many gigabytes takes no more memory than its largest file, and our
// servers never unpack anything.

/** A file in a ZIP. */
export type Entry = {
    path: string;
    size: number;
    /** What it says; an error when it is damaged or cannot be opened. */
    open: () => Promise<Blob>;
};

export class NotAZip extends Error {}

const DAMAGED = 'This ZIP file is damaged or not complete. Make it or download it again.';
const END = 0x06054b50;
const END_64 = 0x06064b50;
const FINDER_64 = 0x07064b50;
const LISTED = 0x02014b50;
const LOCAL = 0x04034b50;
/** What a field says when the number is in the ZIP64 part instead. */
const ELSEWHERE = 0xffffffff;

async function view(file: Blob, start: number, length: number): Promise<DataView> {
    if (start < 0 || start + length > file.size) throw new NotAZip(DAMAGED);
    return new DataView(await file.slice(start, start + length).arrayBuffer());
}

/** Where the list is and how long, from the end of the file. */
async function list(file: Blob): Promise<{ start: number; length: number; count: number }> {
    // A comment of up to 65,535 bytes may come after the end record.
    const from = Math.max(0, file.size - 22 - 0xffff);
    const tail = await view(file, from, file.size - from);
    let at = tail.byteLength - 22;
    while (at >= 0 && tail.getUint32(at, true) !== END) at -= 1;
    if (at < 0) throw new NotAZip(DAMAGED);
    const [count, length, start] = [tail.getUint16(at + 10, true), tail.getUint32(at + 12, true), tail.getUint32(at + 16, true)];
    if (count !== 0xffff && length !== ELSEWHERE && start !== ELSEWHERE) return { start, length, count };
    const finder = from + at - 20;
    if (finder < 0) return { start, length, count };
    const found = await view(file, finder, 20);
    if (found.getUint32(0, true) !== FINDER_64) return { start, length, count };
    const large = await view(file, Number(found.getBigUint64(8, true)), 56);
    if (large.getUint32(0, true) !== END_64) throw new NotAZip(DAMAGED);
    return { count: Number(large.getBigUint64(32, true)), length: Number(large.getBigUint64(40, true)), start: Number(large.getBigUint64(48, true)) };
}

/** A name as whoever made the ZIP wrote it: UTF-8, or an older Windows one. */
function decoded(bytes: Uint8Array<ArrayBuffer>): string {
    try {
        return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    } catch {
        return new TextDecoder('windows-1252').decode(bytes);
    }
}

/** The files in `file`, without the folders. More than `most` are not read. */
export async function entries(file: Blob, most: number): Promise<Entry[]> {
    const { start, length, count } = await list(file);
    // Folders are listed too, and what a computer puts there itself.
    if (count > most * 4) throw new NotAZip('There are too many files in this ZIP file. Unpack it and import its folders one after another.');
    const all = await view(file, start, length);
    const found: Entry[] = [];
    let at = 0;
    for (let each = 0; each < count; each += 1) {
        if (at + 46 > all.byteLength || all.getUint32(at, true) !== LISTED) throw new NotAZip(DAMAGED);
        const [flags, method, crc] = [all.getUint16(at + 8, true), all.getUint16(at + 10, true), all.getUint32(at + 16, true)];
        let [packed, size, local] = [all.getUint32(at + 20, true), all.getUint32(at + 24, true), all.getUint32(at + 42, true)];
        const [names, extras, comment] = [all.getUint16(at + 28, true), all.getUint16(at + 30, true), all.getUint16(at + 32, true)];
        const next = at + 46 + names + extras + comment;
        if (next > all.byteLength) throw new NotAZip(DAMAGED);
        const path = decoded(new Uint8Array(all.buffer as ArrayBuffer, at + 46, names)).replaceAll('\\', '/');
        for (let extra = at + 46 + names; extra + 4 <= at + 46 + names + extras; extra += 4 + all.getUint16(extra + 2, true)) {
            if (all.getUint16(extra, true) !== 1) continue;
            const over = Math.min(extra + 4 + all.getUint16(extra + 2, true), all.byteLength);
            let field = extra + 4;
            const large = (value: number) => {
                if (value !== ELSEWHERE) return value;
                if (field + 8 > over) throw new NotAZip(DAMAGED);
                field += 8;
                return Number(all.getBigUint64(field - 8, true));
            };
            size = large(size);
            packed = large(packed);
            local = large(local);
            break;
        }
        at = next;
        if (path.endsWith('/')) continue;
        found.push({ path, size, open: () => open(file, { flags, method, crc, packed, size, local }) });
    }
    return found;
}

type Kept = { flags: number; method: number; crc: number; packed: number; size: number; local: number };

async function open(file: Blob, { flags, method, crc, packed, size, local }: Kept): Promise<Blob> {
    if ((flags & 1) !== 0) throw new Error('It is locked with a password in the ZIP file. Unpack the ZIP file and import the folder.');
    if (method !== 0 && method !== 8) throw new Error('It is packed in a way browsers can’t read. Unpack the ZIP file and import the folder.');
    const head = await view(file, local, 30);
    if (head.getUint32(0, true) !== LOCAL) throw new Error(DAMAGED);
    const start = local + 30 + head.getUint16(26, true) + head.getUint16(28, true);
    if (start + packed > file.size) throw new Error(DAMAGED);
    const bytes = file.slice(start, start + packed).stream();
    let [read, sum] = [0, 0];
    // It may say less than it holds, to fill a computer: it is stopped there.
    const checked = new TransformStream<Uint8Array<ArrayBuffer>, Uint8Array<ArrayBuffer>>({
        transform(chunk, out) {
            read += chunk.byteLength;
            if (read > size) throw new Error(DAMAGED);
            sum = crc32(chunk, sum);
            out.enqueue(chunk);
        },
    });
    const plain = method === 8 ? bytes.pipeThrough(new DecompressionStream('deflate-raw')) : bytes;
    const blob = await new Response(plain.pipeThrough(checked)).blob().catch(() => {
        throw new Error(DAMAGED);
    });
    if (read !== size || sum !== crc) throw new Error(DAMAGED);
    return blob;
}

const TABLE = Uint32Array.from({ length: 256 }, (_, byte) => {
    let value = byte;
    for (let bit = 0; bit < 8; bit += 1) value = (value & 1) === 1 ? 0xedb88320 ^ (value >>> 1) : value >>> 1;
    return value;
});

/** The checksum a ZIP keeps of each file, going on from `before`. */
export function crc32(bytes: Uint8Array, before = 0): number {
    let sum = ~before;
    for (const byte of bytes) sum = (TABLE[(sum ^ byte) & 0xff] ?? 0) ^ (sum >>> 8);
    return ~sum >>> 0;
}
