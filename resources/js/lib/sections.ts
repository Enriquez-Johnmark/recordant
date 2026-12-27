// Which section of the sidebar the open page belongs to (D-142).

const isWithin = (current: string, href: string) => current === href || current.startsWith(`${href}/`) || current.startsWith(`${href}?`);

/**
 * The `href` of the one section `current` is in, if any. Of two that hold it,
 * such as /console and /console/search, the closer one.
 */
export function currentSection(sections: { href: string; also?: string }[], current: string) {
    let found: { href: string; length: number } | undefined;
    for (const { href, also } of sections) {
        for (const address of [href, also]) {
            if (address !== undefined && isWithin(current, address) && address.length > (found?.length ?? -1)) found = { href, length: address.length };
        }
    }
    return found?.href;
}
