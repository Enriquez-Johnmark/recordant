// W1.5 (D-146): every request names the company its page was drawn for.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { COMPANY_HEADER, companyHeaders, drawnForPage } from './company.ts';

const page = (id: string | null) => ({ props: { auth: { company: id ? { id, name: 'Acme', others: [] } : null } } });

test('requests name the company the page was drawn for', () => {
    drawnForPage(page('01JABCDEFGHJKMNPQRSTVWXYZ0'));
    assert.deepEqual(companyHeaders(), { [COMPANY_HEADER]: '01JABCDEFGHJKMNPQRSTVWXYZ0' });
});

test('the header follows the page now on screen', () => {
    drawnForPage(page('01JABCDEFGHJKMNPQRSTVWXYZ0'));
    drawnForPage(page('01JZZZZZZZZZZZZZZZZZZZZZZZ'));
    assert.deepEqual(companyHeaders(), { [COMPANY_HEADER]: '01JZZZZZZZZZZZZZZZZZZZZZZZ' });
});

test('a page outside any company sends no header', () => {
    drawnForPage(page('01JABCDEFGHJKMNPQRSTVWXYZ0'));
    drawnForPage(page(null));
    assert.deepEqual(companyHeaders(), {});
    drawnForPage(page('01JABCDEFGHJKMNPQRSTVWXYZ0'));
    drawnForPage({ props: {} });
    assert.deepEqual(companyHeaders(), {});
});
