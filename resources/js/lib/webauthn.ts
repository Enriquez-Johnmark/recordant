// Passkeys in the browser (W1.6, D-144). The server sends WebAuthn options
// as JSON, with binary fields in base64url; the browser's API wants
// ArrayBuffers, and answers with them. These helpers convert both ways, so
// the server reads the same JSON a software passkey sends in the tests.

import { answered } from './answers.ts';
import { companyHeaders } from './company.ts';

type Json = Record<string, unknown>;

export function toBase64Url(bytes: ArrayBuffer | ArrayBufferView): string {
    const view = bytes instanceof ArrayBuffer
        ? new Uint8Array(bytes)
        : new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    let binary = '';
    for (const byte of view) binary += String.fromCharCode(byte);
    return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function fromBase64Url(text: string): ArrayBuffer {
    const base64 = text.replace(/-/g, '+').replace(/_/g, '/');
    const binary = atob(base64 + '='.repeat((4 - (base64.length % 4)) % 4));
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
    return bytes.buffer;
}

type Descriptor = { type: string; id: string; transports?: string[] };

function descriptors(list: unknown): PublicKeyCredentialDescriptor[] | undefined {
    if (!Array.isArray(list)) return undefined;
    return (list as Descriptor[]).map((item) => ({
        type: 'public-key',
        id: fromBase64Url(item.id),
        ...(item.transports ? { transports: item.transports as AuthenticatorTransport[] } : {}),
    }));
}

/** The server's `{ publicKey }` for a new passkey, ready for `credentials.create`. */
export function toCreationOptions(options: Json): PublicKeyCredentialCreationOptions {
    const publicKey = options.publicKey as Json;
    const user = publicKey.user as Json;
    const exclude = descriptors(publicKey.excludeCredentials);
    return {
        ...(publicKey as unknown as PublicKeyCredentialCreationOptions),
        challenge: fromBase64Url(publicKey.challenge as string),
        user: { ...(user as unknown as PublicKeyCredentialUserEntity), id: fromBase64Url(user.id as string) },
        ...(exclude ? { excludeCredentials: exclude } : {}),
    };
}

/** The server's `{ publicKey }` for a sign-in, ready for `credentials.get`. */
export function toRequestOptions(options: Json): PublicKeyCredentialRequestOptions {
    const publicKey = options.publicKey as Json;
    const allow = descriptors(publicKey.allowCredentials);
    return {
        ...(publicKey as unknown as PublicKeyCredentialRequestOptions),
        challenge: fromBase64Url(publicKey.challenge as string),
        ...(allow ? { allowCredentials: allow } : {}),
    };
}

/** The parts of a browser credential this app reads. */
export type BrowserCredential = {
    id: string;
    rawId: ArrayBuffer;
    type: string;
    response: {
        clientDataJSON: ArrayBuffer;
        attestationObject?: ArrayBuffer;
        getTransports?: () => string[];
        authenticatorData?: ArrayBuffer;
        signature?: ArrayBuffer;
        userHandle?: ArrayBuffer | null;
    };
    getClientExtensionResults: () => unknown;
};

/** The browser's answer as JSON for the server: a new passkey or a sign-in. */
export function credentialJson(credential: BrowserCredential): Json {
    const { response } = credential;
    const common = {
        id: credential.id,
        rawId: toBase64Url(credential.rawId),
        type: credential.type,
        extensions: credential.getClientExtensionResults(),
    };
    if (response.attestationObject) {
        return {
            ...common,
            response: {
                attestationObject: toBase64Url(response.attestationObject),
                clientDataJSON: toBase64Url(response.clientDataJSON),
                transports: response.getTransports?.() ?? [],
            },
        };
    }
    return {
        ...common,
        response: {
            authenticatorData: toBase64Url(response.authenticatorData ?? new ArrayBuffer(0)),
            clientDataJSON: toBase64Url(response.clientDataJSON),
            signature: toBase64Url(response.signature ?? new ArrayBuffer(0)),
            userHandle: response.userHandle ? toBase64Url(response.userHandle) : null,
        },
    };
}

/** Whether this browser can use passkeys at all. */
export function passkeysSupported(): boolean {
    return typeof window !== 'undefined' && 'PublicKeyCredential' in window && !!navigator.credentials;
}

/** The token that proves a request comes from this page. */
export function xsrfToken(): string {
    const match = document.cookie.match(/(?:^|; )XSRF-TOKEN=([^;]*)/);
    return match?.[1] ? decodeURIComponent(match[1]) : '';
}

/**
 * Why the server would not give options: the step is over, or a message.
 * `errors` holds the server's validation errors by field, so a page can
 * ask for a password re-entry (`reentry`) and try again.
 */
export class OptionsRefused extends Error {
    readonly restart: boolean;
    readonly errors: Record<string, string>;

    constructor(message: string, restart: boolean, errors: Record<string, string> = {}) {
        super(message);
        this.restart = restart;
        this.errors = errors;
    }
}

/** The first message for each field of a validation error body. */
export function firstErrors(detail: unknown): Record<string, string> {
    const errors = (detail as { errors?: unknown } | null)?.errors;
    if (!errors || typeof errors !== 'object') return {};
    const first: Record<string, string> = {};
    for (const [field, messages] of Object.entries(errors as Record<string, unknown>)) {
        const message = Array.isArray(messages) ? messages[0] : messages;
        if (typeof message === 'string') first[field] = message;
    }
    return first;
}

/** Ask the server for a ceremony's options. */
export async function fetchOptions(url: string): Promise<Json> {
    const response = await fetch(url, {
        method: 'POST',
        credentials: 'same-origin',
        headers: { Accept: 'application/json', 'X-XSRF-TOKEN': xsrfToken(), ...companyHeaders() },
    });
    if (response.ok) return response.json() as Promise<Json>;

    const detail: unknown = answered(await response.json().catch(() => null));
    const errors = firstErrors(detail);
    const message = Object.values(errors).join(' ');
    if (message) throw new OptionsRefused(message, false, errors);
    // A tab of another company (W1.5): the server says to reload.
    const said = (detail as { message?: unknown } | null)?.message;
    if (response.status === 409 && typeof said === 'string') throw new OptionsRefused(said, false);
    if (response.status === 429) throw new OptionsRefused('Too many tries. Wait a minute, then try again.', false);
    throw new OptionsRefused('This sign-in has ended. Start again with your password.', true);
}

/** What to tell the person when the browser's passkey prompt fails. */
export function promptFailure(error: unknown): string {
    const name = error instanceof Error ? error.name : '';
    if (name === 'NotAllowedError') {
        return 'The passkey request was cancelled or timed out. Try again, or use another way to sign in.';
    }
    if (name === 'InvalidStateError') {
        return 'This device already has a passkey for your account.';
    }
    return 'Your browser could not use a passkey. Try again, or use another way to sign in.';
}

/** A first guess at a passkey's name: the kind of device it is on. */
export function deviceName(userAgent: string): string {
    if (/iPhone/.test(userAgent)) return 'iPhone';
    if (/iPad/.test(userAgent)) return 'iPad';
    if (/Android/.test(userAgent)) return 'Android phone';
    if (/Macintosh|Mac OS X/.test(userAgent)) return 'Mac';
    if (/Windows/.test(userAgent)) return 'Windows computer';
    if (/Linux|CrOS/.test(userAgent)) return 'Computer';
    return 'My passkey';
}
