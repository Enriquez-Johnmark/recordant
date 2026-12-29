// One PDF made of photographed pages, on the phone itself (W15.5, D-252).
// Each page is the JPEG as it is, on a sheet as long as A4.

export type Photo = { jpeg: Uint8Array; width: number; height: number };

/** The long side of A4, in points. */
const LONG_SIDE = 842;

export function pdfOf(photos: readonly Photo[]): Uint8Array<ArrayBuffer> {
    const text = new TextEncoder();
    const chunks: Uint8Array[] = [];
    const starts: number[] = [];
    let length = 0;
    const put = (...pieces: (string | Uint8Array)[]) => {
        for (const piece of pieces) {
            const bytes = typeof piece === 'string' ? text.encode(piece) : piece;
            chunks.push(bytes);
            length += bytes.length;
        }
    };
    const object = (...pieces: (string | Uint8Array)[]) => {
        starts.push(length);
        put(`${starts.length} 0 obj\n`, ...pieces, '\nendobj\n');
    };

    // The four bytes over 127 say that the file is not text.
    put('%PDF-1.4\n%', new Uint8Array([0xe2, 0xe3, 0xcf, 0xd3]), '\n');
    object('<< /Type /Catalog /Pages 2 0 R >>');
    // Each page is three objects, from the third on.
    object(`<< /Type /Pages /Count ${photos.length} /Kids [${photos.map((_, at) => `${3 + at * 3} 0 R`).join(' ')}] >>`);
    for (const { jpeg, width, height } of photos) {
        const self = starts.length + 1;
        const points = (pixels: number) => ((pixels * LONG_SIDE) / Math.max(width, height)).toFixed(2);
        const [w, h] = [points(width), points(height)];
        const drawn = `q ${w} 0 0 ${h} 0 0 cm /P Do Q`;
        object(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${w} ${h}] /Resources << /XObject << /P ${self + 1} 0 R >> >> /Contents ${self + 2} 0 R >>`);
        object(`<< /Type /XObject /Subtype /Image /Width ${width} /Height ${height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length ${jpeg.length} >>\nstream\n`, jpeg, '\nendstream');
        object(`<< /Length ${drawn.length} >>\nstream\n${drawn}\nendstream`);
    }
    const table = length;
    put(`xref\n0 ${starts.length + 1}\n0000000000 65535 f \n`, ...starts.map((start) => `${String(start).padStart(10, '0')} 00000 n \n`));
    put(`trailer\n<< /Size ${starts.length + 1} /Root 1 0 R >>\nstartxref\n${table}\n%%EOF\n`);

    const whole = new Uint8Array(length);
    let at = 0;
    for (const chunk of chunks) {
        whole.set(chunk, at);
        at += chunk.length;
    }
    return whole;
}
