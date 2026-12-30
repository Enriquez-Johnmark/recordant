// Whose scans these are and whether they can be sent now (W15.5, D-252).
import { answered } from '@/lib/answers';
import { drawnForPage } from '@/lib/company';
import { knownWhose, rememberWhose, type Whose } from '@/lib/scans';
import { uploadsBelongTo } from '@/lib/uploads';

export type Standing =
    | { state: 'asking'; whose: Whose | null }
    | { state: 'connected'; whose: Whose }
    /** The scans wait; whoever was here last goes on. */
    | { state: 'no-connection'; whose: Whose | null }
    | { state: 'signed-out'; whose: Whose | null }
    | { state: 'refused'; whose: null; why: string };

const PATIENCE = 10_000;

/** Ask Recordant who is signed in, and make this page theirs. */
export async function askWhose(): Promise<Standing> {
    const answer = await fetch('/scan/for', { headers: { Accept: 'application/json' }, credentials: 'same-origin', signal: AbortSignal.timeout(PATIENCE) }).catch(() => null);
    if (!answer || answer.status >= 500 || answer.status === 429) return { state: 'no-connection', whose: knownWhose() };
    if (answer.status === 401 || answer.redirected) return { state: 'signed-out', whose: knownWhose() };
    const said = answered(await answer.json().catch(() => null));
    if (!answer.ok) return { state: 'refused', whose: null, why: said?.message || 'You cannot send files to this company.' };
    const whose = said as Whose;
    rememberWhose(whose);
    drawnForPage({ props: { auth: { company: { id: whose.company } } } });
    uploadsBelongTo(whose.user);
    return { state: 'connected', whose };
}
