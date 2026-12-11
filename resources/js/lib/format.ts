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

const manilaDate = new Intl.DateTimeFormat('en-PH', {
    timeZone: 'Asia/Manila',
    day: 'numeric',
    month: 'short',
    year: 'numeric',
});

function instantOf(iso: string) {
    const instant = new Date(iso);
    if (!withOffset.test(iso) || Number.isNaN(instant.getTime())) {
        throw new RangeError(`Not a time with an offset: ${iso}`);
    }
    return instant;
}

export function formatTime(iso: string) {
    return manila.format(instantOf(iso));
}

/** The Manila calendar date of an instant, for "since" columns. */
export function formatDate(iso: string) {
    return manilaDate.format(instantOf(iso));
}

/**
 * A TIN as printed on a BIR certificate: 123-456-789, then the branch code
 * (000 or 00000). The server stores digits only (W1.1); anything else is
 * shown as given rather than guessed at.
 */
export function formatTin(digits: string) {
    const groups = /^(\d{3})(\d{3})(\d{3})(\d{3}|\d{5})?$/.exec(digits);
    if (!groups) return digits;
    return groups.slice(1).filter(Boolean).join('-');
}
