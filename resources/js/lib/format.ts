import { locale } from './language.ts';

export function formatSize(bytes: number) {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
    if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
    return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
}

// D-063, W1.12: times are stored as instants and shown in Asia/Manila, whatever
// the viewer's own computer is set to. Pages format times only through here
// (Semgrep rule recordant.times-shown-through-format).
const manila = new Intl.DateTimeFormat(locale(), {
    timeZone: 'Asia/Manila',
    hour: '2-digit',
    minute: '2-digit',
    day: 'numeric',
    month: 'short',
});

// An ISO 8601 time that names its offset: Z, +08:00 or -0500. Without one,
// the browser would read the time in the viewer's own zone.
const withOffset = /(?:[zZ]|[+-]\d{2}:?\d{2})$/;

const manilaDate = new Intl.DateTimeFormat(locale(), {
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

/** A moment on this device as a file name can have it: "2026-12-29 08.15". */
export function formatStamp(at: Date) {
    const inManila = new Date(at.getTime() + 8 * 60 * 60 * 1000).toISOString();
    return `${inManila.slice(0, 10)} ${inManila.slice(11, 16).replace(':', '.')}`;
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

const calendarDay = /^\d{4}-\d{2}-\d{2}$/;

/** A calendar day the server sends as YYYY-MM-DD, such as a document date. */
export function formatDay(day: string) {
    if (!calendarDay.test(day)) throw new RangeError(`Not a day: ${day}`);
    return manilaDate.format(instantOf(`${day}T00:00:00+08:00`));
}

const manilaMonth = new Intl.DateTimeFormat(locale(), { timeZone: 'Asia/Manila', month: 'long', year: 'numeric' });

/** The month of a calendar day the server sends as YYYY-MM-DD: "December 2026". */
export function formatMonth(day: string) {
    if (!calendarDay.test(day)) throw new RangeError(`Not a day: ${day}`);
    return manilaMonth.format(instantOf(`${day}T00:00:00+08:00`));
}

/**
 * An exact amount with its currency: "PHP 1,234.50". It is grouped as text,
 * never turned into a floating-point number, which would round a large one.
 */
export function formatAmount(amount: string, currency: string) {
    const parts = /^(-?)(\d+)(?:\.(\d+))?$/.exec(amount);
    if (!parts) return `${currency} ${amount}`;
    const [, sign = '', whole = '', fraction = ''] = parts;
    return `${currency} ${sign}${whole.replace(/\B(?=(\d{3})+$)/g, ',')}.${fraction.padEnd(2, '0')}`;
}

/** How many of something there are: "1,234". */
export function formatCount(count: number) {
    return new Intl.NumberFormat('en-PH').format(count);
}

/** An amount in cents of a US dollar: "US$10.00". */
export function formatCents(cents: number) {
    return `US$${(cents / 100).toFixed(2)}`;
}
