export function formatSize(bytes: number) {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
    if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
    return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
}

// D-063, W1.12: times are stored as instants and shown in Asia/Manila, whatever
// the viewer's own computer is set to. Pages format times only through here
// (Semgrep rule recordant.times-shown-through-format).
const manila = new Intl.DateTimeFormat('en-PH', {
    timeZone: 'Asia/Manila',
    hour: '2-digit',
    minute: '2-digit',
    day: 'numeric',
    month: 'short',
});

// An ISO 8601 time that names its offset: Z, +08:00 or -0500. Without one,
// the browser would read the time in the viewer's own zone.
const withOffset = /(?:[zZ]|[+-]\d{2}:?\d{2})$/;

export function formatTime(iso: string) {
    const instant = new Date(iso);
    if (!withOffset.test(iso) || Number.isNaN(instant.getTime())) {
        throw new RangeError(`Not a time with an offset: ${iso}`);
    }
    return manila.format(instant);
}
