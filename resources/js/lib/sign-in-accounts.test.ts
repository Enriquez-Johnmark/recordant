import assert from 'node:assert/strict';
import { test } from 'node:test';

import { accountsOf } from './sign-in-accounts.ts';

test('a Google Workspace domain is named, and never the id of a Microsoft tenant', () => {
    assert.equal(accountsOf('google', 'delacruz.ph'), 'a Google account of delacruz.ph');
    assert.equal(accountsOf('microsoft', '4f2c0000-0000-4000-8000-000000000000'), 'a Microsoft account of your company');
});
