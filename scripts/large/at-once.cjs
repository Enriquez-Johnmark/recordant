// Several people doing things to the same record at the same moment, on the
// running app (Q5, D-176). The Rust tests run each in one transaction, so
// nothing ever waits for anything there; here three admins send their
// requests together, and afterwards the database must still make sense.
//
// It fails when the app answers with an error of its own (500, a deadlock
// among them), when a rule is broken, or when no request of a race went
// through, which would prove nothing.
//
// Called by scripts/large-database.sh on the restored database, which it
// changes. Names of races as arguments run those alone.
const { chromium } = require('playwright');
const crypto = require('crypto');
const { ask, base, id, later, signIn } = require('./support.cjs');

const company = id('CM', 1, 0);
const admins = [1, 6, 7];
const user = (n) => Number(ask(`SELECT id FROM users WHERE email = 'person${n}@large.test'`));
const role = (preset) => ask(`SELECT id FROM roles WHERE company_id = '${company}' AND preset = '${preset}'`);
const some = () => crypto.randomBytes(3).toString('hex');
const count = (what) => Number(ask(`SELECT count(*) FROM ${what}`));
const logged = (action, subject) => count(`activity_log WHERE company_id = '${company}' AND action = '${action}' AND subject_id = '${subject}'`);

/** A session that sends what the pages send, without waiting for a page. */
async function session(browser, email) {
  const context = await signIn(browser, email);
  const jar = await context.cookies();
  const headers = {
    cookie: jar.map((cookie) => `${cookie.name}=${cookie.value}`).join('; '),
    'x-xsrf-token': decodeURIComponent(jar.find((cookie) => cookie.name === 'XSRF-TOKEN').value),
    accept: 'application/json',
    'content-type': 'application/json',
    origin: base,
    'sec-fetch-site': 'same-origin',
  };
  return async (method, path, body = {}) => {
    const answer = await fetch(base + path, { method, redirect: 'manual', headers, body: method === 'GET' ? undefined : JSON.stringify(body) });
    return { status: answer.status, text: (await answer.text()).slice(0, 400), path };
  };
}

(async () => {
  const [admin, staff] = [role('admin'), role('staff')];
  const people = admins.map(user);
  const theirs = `company_id = '${company}' AND user_id IN (${people})`;
  const allAdmins = () => ask(`UPDATE memberships SET role_id = '${admin}', deactivated_at = NULL, deactivated_by = NULL WHERE ${theirs}`);
  allAdmins();
  // Nearly every Document is on hold, and nothing could be deleted (W11.2).
  ask(`SET app.company_id = '${company}'; UPDATE holds SET released_by = ${people[0]}, release_reason = 'For the races' WHERE released_at IS NULL`);
  ask(`DELETE FROM recovery_codes WHERE user_id IN (${people}); UPDATE users SET mfa_secret = NULL, mfa_confirmed_at = NULL WHERE id IN (${people}); DELETE FROM cache`);
  const browser = await chromium.launch();
  const at = [];
  const signAllIn = async () => {
    for (const [i, n] of admins.entries()) at[i] = await session(browser, `person${n}@large.test`);
  };
  await signAllIn();

  /** Nine requests at once, three from each person. */
  const nine = (send) => Promise.all(Array.from({ length: 9 }, (_, i) => send(at[i % 3], i)));
  const done = async (answer) => {
    const given = await answer;
    if (given.status !== 302) throw new Error(`${given.path} answered ${given.status} ${given.text}`);
  };
  const folder = async (name, parent) => {
    await done(at[0]('POST', parent ? `/folders/${parent}/folders` : '/folders', { name }));
    return ask(`SELECT id FROM folders WHERE company_id = '${company}' AND name = '${name}'`);
  };
  const general = ask(`SELECT id FROM folders WHERE company_id = '${company}' AND name = 'General'`);
  const documents = (most) => ask(`SELECT id FROM documents WHERE company_id = '${company}' AND status = 'filed' AND trashed_at IS NULL
    AND NOT EXISTS (SELECT FROM versions v WHERE v.document_id = documents.id AND v.number > 1) ORDER BY random() LIMIT ${most}`).split('\n');
  const official = (most) => ask(`SELECT d.id FROM documents d JOIN version_states s ON s.document_id = d.id AND s.state = 'official' AND s.trashed_at IS NULL
    WHERE d.company_id = '${company}' AND d.status = 'filed' AND d.trashed_at IS NULL ORDER BY random() LIMIT ${most}`).split('\n');
  const anotherVersion = (document) => {
    const version = `01KDVV${crypto.randomBytes(10).toString('hex').toUpperCase()}`;
    ask(`BEGIN;
      INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
      VALUES ('${company}', '${version}', (SELECT storage_folder || '/made-up' FROM companies WHERE id = '${company}'), repeat('a', 64), 1, 'application/pdf', 'again.pdf');
      INSERT INTO versions (company_id, id, document_id, created_by) VALUES ('${company}', '${version}', '${document}', ${people[0]});
      COMMIT`);
    return version;
  };
  const revision = (document) => Number(ask(`SELECT details_revision FROM documents WHERE id = '${document}'`));
  const type = (document) => ask(`SELECT coalesce(document_type_id, '') FROM documents WHERE id = '${document}'`);
  const wrongFolders = () => count(`folders c JOIN folders p ON p.company_id = c.company_id AND p.id = c.parent_id
    WHERE c.confidential <> (c.marked_confidential OR p.confidential) OR c.acl_folder_id <> CASE WHEN c.restricted THEN c.id ELSE p.acl_folder_id END`);

  // Each race gives the answers it got and what must be true after it.
  const races = {
    async 'one Contact saved nine times'() {
      const contact = id('CN', 11);
      const before = Number(ask(`SELECT revision FROM contacts WHERE id = '${contact}'`));
      const entries = logged('contact.changed', contact);
      const answers = await nine((send, i) => send('POST', `/contacts/${contact}`, { revision: before, name: `Saved ${i}`, kind: 'organisation' }));
      return [answers, { 'one save counts': Number(ask(`SELECT revision FROM contacts WHERE id = '${contact}'`)) === before + 1, 'one is logged': logged('contact.changed', contact) === entries + 1 }];
    },
    async 'Contacts merged each into the other'() {
      const answers = [];
      const wrong = () => count(`contacts d JOIN contacts k ON k.company_id = d.company_id AND k.id = d.merged_into
        WHERE k.merged_into IS NOT NULL OR d.deleted_at IS NULL`);
      const merged = [];
      for (let i = 0; i < 8; i += 1) {
        const names = [1, 2, 3].map((n) => `Twin ${n} ${some()}`);
        for (const name of names) await done(at[0]('POST', '/contacts', { name, kind: 'organisation', client: true }));
        const three = names.map((name) => ask(`SELECT id FROM contacts WHERE company_id = '${company}' AND name = '${name}'`));
        answers.push(...await Promise.all([0, 1, 2].map((n) => at[n]('POST', `/contacts/${three[n]}/merge`, { duplicate: three[(n + 1) % 3] }))));
        merged.push(count(`contacts WHERE id IN ('${three.join("','")}') AND merged_into IS NOT NULL`));
      }
      return [answers, { 'nobody follows two pointers': wrong() === 0, 'one or two of three were merged': merged.every((n) => n === 1 || n === 2) }];
    },
    async 'one Project code taken nine times'() {
      const code = `R-${some()}`;
      const answers = await nine((send, i) => send('POST', '/projects', { name: `${code} ${i}`, code, status: 'active' }));
      return [answers, { 'one has it': count(`projects WHERE code = '${code}'`) === 1 }];
    },
    async 'one Folder name taken nine times'() {
      const name = `Same ${some()}`;
      const answers = await nine((send) => send('POST', '/folders', { name }));
      return [answers, { 'one has it': count(`folders WHERE name = '${name}'`) === 1 }];
    },
    async 'three filters of one name shared'() {
      const name = `Filter ${some()}`;
      for (const send of at) await done(send('POST', '/saved-filters?reference=x', { name }));
      const mine = people.map((person) => ask(`SELECT id FROM saved_filters WHERE name = '${name}' AND owner_id = ${person}`));
      const answers = await Promise.all(at.map((send, i) => send('POST', `/saved-filters/${mine[i]}/shared`, { shared: 'yes' })));
      return [answers, { 'one is': count(`saved_filters WHERE name = '${name}' AND private_to IS NULL`) === 1 }];
    },
    async 'one address invited nine times'() {
      const email = `${some()}@new.test`;
      const answers = await nine((send) => send('POST', '/people/invitations', { name: 'New', email, role: staff }));
      return [answers, { 'one invitation': count(`invitations WHERE email = '${email}'`) === 1 }];
    },
    async 'two Folders moved into each other'() {
      const answers = [];
      let loops = 0;
      for (let round = 0; round < 10; round++) {
        const [one, two] = [await folder(`One ${some()}`), await folder(`Two ${some()}`)];
        answers.push(...await Promise.all([at[0]('POST', `/folders/${one}/move`, { parent: two }), at[1]('POST', `/folders/${two}/move`, { parent: one })]));
        loops += count(`folders a JOIN folders b ON b.id = a.parent_id AND a.id = b.parent_id WHERE a.id = '${one}'`);
      }
      return [answers, { 'no loop': loops === 0 }];
    },
    async 'a Folder made inside one being marked Confidential'() {
      const answers = [];
      for (let round = 0; round < 15; round++) {
        const top = await folder(`Closing ${some()}`);
        await done(at[0]('POST', `/folders/${top}/grants`, { grantee: `person:${people[0]}`, level: 'manage' }));
        const middle = await folder(`Middle ${some()}`, top);
        answers.push(...await Promise.all([
          at[1]('POST', `/folders/${middle}/folders`, { name: 'a' }), at[2]('POST', `/folders/${top}/folders`, { name: 'b' }),
          at[0]('POST', `/folders/${top}/confidential`, { confidential: 'yes' }),
          at[1]('POST', `/folders/${middle}/folders`, { name: 'c' }), at[2]('POST', `/folders/${top}/folders`, { name: 'd' }),
        ]));
      }
      return [answers, { 'every Folder follows the one above it': wrongFolders() === 0 }];
    },
    async 'a Folder moved while it or the one above is marked Restricted'() {
      const answers = [];
      for (let round = 0; round < 15; round++) {
        const [one, two] = [await folder(`From ${some()}`), await folder(`To ${some()}`)];
        const inside = await folder(`Inside ${some()}`, one);
        const under = await folder(`Under ${some()}`, inside);
        answers.push(...await Promise.all([
          at[0]('POST', `/folders/${inside}/restricted`, { restricted: 'yes' }), at[1]('POST', `/folders/${one}/move`, { parent: two }),
          at[2]('POST', `/folders/${under}/move`, { parent: two }), at[1]('POST', `/folders/${under}/folders`, { name: 'last' }),
          at[0]('POST', `/folders/${two}/grants`, { grantee: `role:${staff}`, level: 'view' }),
        ]));
      }
      return [answers, { 'every Folder follows the one above it': wrongFolders() === 0 }];
    },
    async 'a Folder deleted while things are put in it'() {
      const answers = [];
      for (const document of documents(10)) {
        const gone = await folder(`Gone ${some()}`);
        answers.push(...await Promise.all([at[0]('DELETE', `/folders/${gone}`), at[1]('POST', `/documents/${document}/move`, { folder: gone }), at[2]('POST', `/folders/${gone}/folders`, { name: 'in' })]));
      }
      return [answers, {}];
    },
    async 'three Versions marked Official at once'() {
      const answers = [];
      let wrong = 0;
      for (const document of documents(10)) {
        const versions = [1, 2, 3].map(() => anotherVersion(document));
        answers.push(...await Promise.all(versions.map((version, i) => at[i]('POST', `/versions/${version}/official`))));
        wrong += Number(count(`version_states WHERE document_id = '${document}' AND state = 'official'`) !== 1);
      }
      return [answers, { 'one Official each': wrong === 0 }];
    },
    async 'the last two Versions moved to Trash at once'() {
      const answers = [];
      let empty = 0;
      for (const document of documents(8)) {
        const versions = [anotherVersion(document), anotherVersion(document)];
        // Version 1, Official in most, is withdrawn and goes there first.
        const [first, state] = ask(`SELECT version_id, state FROM version_states WHERE document_id = '${document}' AND version_id NOT IN ('${versions.join("','")}')`).split('|');
        if (state === 'official') await done(at[0]('POST', `/versions/${first}/withdraw`, { reason: 'error' }));
        await done(at[0]('POST', `/versions/${first}/trash`));
        answers.push(...await Promise.all(versions.map((version, i) => at[i]('POST', `/versions/${version}/trash`))));
        empty += Number(count(`version_states WHERE document_id = '${document}' AND trashed_at IS NULL`) === 0);
      }
      return [answers, { 'one stays': empty === 0 }];
    },
    async 'one Document moved to Trash and back, nine times each'() {
      const [document] = documents(1);
      const there = await nine((send) => send('POST', `/documents/${document}/trash`));
      const back = await nine((send) => send('POST', `/trash/documents/${document}/restore`));
      return [[...there, ...back], { 'each logged once': logged('document.trashed', document) === 1 && logged('document.restored', document) === 1 }];
    },
    async 'a Document changed in every way while it goes to Trash'() {
      const answers = [];
      for (const document of documents(12)) {
        const version = ask(`SELECT id FROM versions WHERE document_id = '${document}' LIMIT 1`);
        answers.push(...await Promise.all([
          at[0]('POST', `/documents/${document}/trash`),
          at[1]('POST', `/documents/${document}/move`, { folder: general }),
          at[1]('POST', `/versions/${version}/labels`, { revision_label: some() }),
          at[2]('POST', `/versions/${version}/withdraw`, { reason: 'error' }),
          at[0]('POST', `/documents/${document}/details`, { revision: revision(document), title: some(), document_type: type(document) }),
        ]));
      }
      return [answers, {}];
    },
    async 'a Document deleted, restored and related at once'() {
      const answers = [];
      for (const document of documents(12)) {
        await done(at[0]('POST', `/documents/${document}/trash`));
        const [other] = documents(1);
        answers.push(...await Promise.all([
          at[0]('DELETE', `/trash/documents/${document}`, { category: 'clean_up', reason: 'made twice' }),
          at[1]('POST', `/trash/documents/${document}/restore`),
          at[2]('POST', `/documents/${other}/related`, { relation: 'amends', other: document }),
        ]));
      }
      return [answers, {}];
    },
    async 'a Folder put on hold while Documents come and go'() {
      const answers = [];
      const missed = [];
      for (let i = 0; i < 6; i += 1) {
        const name = `Case ${some()}`;
        await done(at[0]('POST', '/folders', { name }));
        const folder = ask(`SELECT id FROM folders WHERE company_id = '${company}' AND name = '${name}'`);
        const [one, two, three, ...coming] = documents(7);
        for (const document of [one, two, three]) await done(at[0]('POST', `/documents/${document}/move`, { folder }));
        for (const document of [one, two]) await done(at[0]('POST', `/documents/${document}/trash`));
        answers.push(...await Promise.all([
          at[0]('POST', '/legal-holds', { name, reason: 'They sued us', what: 'folder', id: folder }),
          ...[one, two].map((document, n) => at[n + 1]('DELETE', `/trash/documents/${document}`, { category: 'clean_up', reason: 'made twice' })),
          ...coming.map((document, n) => at[n % 3]('POST', `/documents/${document}/move`, { folder })),
          at[2]('POST', `/documents/${three}/move`, { folder: general }),
        ]));
        const hold = ask(`SELECT id FROM holds WHERE company_id = '${company}' AND name = '${name}'`);
        missed.push(count(`documents d WHERE d.company_id = '${company}' AND d.folder_id = '${folder}'
          AND NOT EXISTS (SELECT 1 FROM held_documents h WHERE h.document_id = d.id AND h.hold_id = '${hold}')`));
        await done(at[1]('POST', `/legal-holds/${hold}/release`, { reason: 'It is over' }));
      }
      return [answers, { 'all that is there is on hold': missed.every((n) => n === 0) }];
    },
    async 'a Contact put on hold while Documents are linked to it'() {
      const answers = [];
      const missed = [];
      const link_type = ask(`SELECT id FROM link_types WHERE company_id = '${company}' AND name = 'Contract of'`);
      for (let i = 0; i < 6; i += 1) {
        const name = `Party ${some()}`;
        for (const which of [name, `${name} twin`]) await done(at[0]('POST', '/contacts', { name: which, kind: 'organisation', client: true }));
        const [contact, twin] = [name, `${name} twin`].map((which) => ask(`SELECT id FROM contacts WHERE company_id = '${company}' AND name = '${which}'`));
        answers.push(...await Promise.all([
          at[0]('POST', '/legal-holds', { name, reason: 'They sued us', what: 'contact', id: contact }),
          ...documents(6).map((document, n) => at[n % 3]('POST', `/documents/${document}/links`, { to: 'contact', id: n % 2 ? twin : contact, link_type })),
          at[1]('POST', `/contacts/${contact}/merge`, { duplicate: twin }),
        ]));
        missed.push(count(`document_links l JOIN contacts c ON c.id = l.contact_id WHERE coalesce(c.merged_into, c.id) = '${contact}'
          AND NOT EXISTS (SELECT 1 FROM held_documents h JOIN holds o ON o.id = h.hold_id WHERE h.document_id = l.document_id AND o.name = '${name}')`));
        const hold = ask(`SELECT id FROM holds WHERE company_id = '${company}' AND name = '${name}'`);
        await done(at[1]('POST', `/legal-holds/${hold}/release`, { reason: 'It is over' }));
      }
      return [answers, { 'all that is linked is on hold': missed.every((n) => n === 0) }];
    },
    async 'one Document kept longer nine times'() {
      const [document] = documents(1);
      const answers = await nine((send, i) => send('POST', `/documents/${document}/keep-longer`, { until: `209${i % 10}-01-01`, reason: 'An audit' }));
      const kept = ask(`SELECT keep_until FROM kept_longer WHERE document_id = '${document}'`);
      const last = ask(`SELECT p.payload ->> 'new' FROM activity_log l JOIN activity_payloads p ON p.entry_id = l.id JOIN activity_chain c ON c.entry_id = l.id WHERE l.action = 'document.kept_longer' AND l.subject_id = '${document}' ORDER BY c.position DESC LIMIT 1`);
      return [answers, { 'the day is the one the log says': kept === last && kept !== '' }];
    },
    async 'one disposal approved nine times, as one of its Documents is put on hold'() {
      const answers = [];
      const wrong = [];
      for (let i = 0; i < 4; i += 1) {
        await done(at[0]('POST', '/disposals', { longest: true }));
        const disposal = ask(`SELECT id FROM disposals WHERE company_id = '${company}' ORDER BY prepared_at DESC LIMIT 1`);
        const items = `disposal_items WHERE disposal_id = '${disposal}'`;
        const document = ask(`SELECT document_id FROM ${items} ORDER BY random() LIMIT 1`);
        answers.push(...await Promise.all([
          ...Array.from({ length: 9 }, (_, n) => at[n % 3]('POST', `/disposals/${disposal}/approve`)),
          at[1]('POST', '/legal-holds', { name: `Case ${some()}`, reason: 'They sued us', what: 'document', id: document }),
        ]));
        const gone = count(`activity_log l JOIN disposal_items i ON i.document_id = l.subject_id WHERE i.disposal_id = '${disposal}' AND l.action = 'document.permanently_deleted'`);
        const there = count(`documents WHERE id = '${document}'`);
        wrong.push(count(items) !== gone, count(`documents d JOIN disposal_items i ON i.document_id = d.id WHERE i.disposal_id = '${disposal}'`) !== 0,
          logged('disposal.done', disposal) !== 1, count(`held_documents WHERE document_id = '${document}'`) !== there);
      }
      return [answers, { 'each went once, and what is on hold is there': wrong.every((one) => !one) }];
    },
    async 'one hold released nine times'() {
      const name = `Case ${some()}`;
      const [document] = documents(1);
      await done(at[0]('POST', '/legal-holds', { name, reason: 'They sued us', what: 'document', id: document }));
      const hold = ask(`SELECT id FROM holds WHERE company_id = '${company}' AND name = '${name}'`);
      const answers = await nine((send) => send('POST', `/legal-holds/${hold}/release`, { reason: 'It is over' }));
      return [answers, { 'one is logged': logged('hold.released', hold) === 1, 'it is free': count(`held_documents WHERE hold_id = '${hold}'`) === 0 }];
    },
    async 'two Documents related from both sides'() {
      const [one, two] = documents(2);
      const answers = await nine((send, i) => (i % 2 ? send('POST', `/documents/${one}/related`, { relation: 'amends', other: two }) : send('POST', `/documents/${two}/related`, { relation: 'amends', other: one })));
      return [answers, { 'one relation': count(`document_relations WHERE from_id IN ('${one}', '${two}') AND to_id IN ('${one}', '${two}')`) === 1 }];
    },
    async 'one Link added nine times'() {
      const [document] = documents(1);
      const contact = ask(`SELECT id FROM contacts WHERE company_id = '${company}' AND deleted_at IS NULL ORDER BY random() LIMIT 1`);
      const link_type = ask(`SELECT id FROM link_types WHERE company_id = '${company}' AND name = 'Contract of'`);
      const answers = await nine((send) => send('POST', `/documents/${document}/links`, { to: 'contact', id: contact, link_type }));
      return [answers, { 'one Link': count(`document_links WHERE document_id = '${document}' AND type_id = '${link_type}' AND contact_id = '${contact}'`) === 1, 'one is logged': logged('document.linked', document) === 1 }];
    },
    async 'one Link removed nine times'() {
      const [document] = documents(1);
      const [link] = ask(`SELECT id FROM document_links WHERE document_id = '${document}'`).split('\n');
      const answers = await nine((send) => send('DELETE', `/documents/${document}/links/${link}`));
      return [answers, { 'it is gone': count(`document_links WHERE id = '${link}'`) === 0, 'one is logged': logged('document.unlinked', document) === 1 }];
    },
    // Facts (W14.12): the first is recorded, and the others are told of it.
    async 'nine rents recorded of one Contact'() {
      const [document] = official(1);
      const contact = id('CN', 12);
      const name = `Rent ${some()}`;
      const answers = await nine((send, i) => send('POST', `/documents/${document}/facts`, { to: 'contact', id: contact, name, kind: 'amount', value: `${i + 1}`, from: '2026-01-01' }));
      return [answers, { 'one is recorded': count(`facts WHERE name = '${name}'`) === 1, 'and logged': count(`activity_payloads WHERE payload ->> 'name' = '${name}'`) === 1 }];
    },
    async 'one Fact corrected nine times'() {
      const [document] = official(1);
      const name = `Rent ${some()}`;
      const said = (value) => ({ to: 'contact', id: id('CN', 12), name, kind: 'amount', value: `${value}` });
      await done(at[0]('POST', `/documents/${document}/facts`, said(100)));
      const fact = ask(`SELECT id FROM facts WHERE name = '${name}'`);
      const answers = await nine((send, i) => send('POST', `/documents/${document}/facts/${fact}`, said(i + 1)));
      return [answers, { 'one correction counts': count(`facts WHERE name = '${name}'`) === 2, 'one is held': count(`facts WHERE name = '${name}' AND held_until IS NULL`) === 1 }];
    },
    async 'a Fact said again while its Document is deleted for good'() {
      const answers = [];
      let lost = 0;
      for (let round = 0; round < 12; round++) {
        const [one, two] = official(2);
        const name = `Owner ${some()}`;
        const said = { to: 'contact', id: id('CN', 12), name, kind: 'text', value: 'R. Ang' };
        await done(at[0]('POST', `/documents/${one}/facts`, said));
        await done(at[0]('POST', `/documents/${one}/trash`));
        answers.push(...await Promise.all([
          at[0]('DELETE', `/trash/documents/${one}`, { category: 'clean_up', reason: 'made twice' }),
          at[1]('POST', `/documents/${two}/facts`, said),
        ]));
        lost += Number(count(`facts f JOIN fact_sources s ON s.fact_id = f.id WHERE f.emptied_at IS NULL AND f.name = '${name}'`) !== 1);
      }
      return [answers, { 'what the other Document says is kept': lost === 0 }];
    },
    async 'one name given to nine Link types'() {
      const name = `Type ${some()}`;
      const answers = await nine((send) => send('POST', '/link-types', { name, for_contacts: true, for_projects: true }));
      return [answers, { 'one has it': count(`link_types WHERE company_id = '${company}' AND name = '${name}'`) === 1 }];
    },
    async 'a Contact deleted and a Link type retired while a Document takes them'() {
      const answers = [];
      for (const document of documents(8)) {
        const name = some();
        await done(at[0]('POST', '/contacts', { name, kind: 'organisation', client: true }));
        await done(at[0]('POST', '/link-types', { name, for_contacts: true, for_projects: false }));
        const [contact, link_type] = ['contacts', 'link_types'].map((table) => ask(`SELECT id FROM ${table} WHERE company_id = '${company}' AND name = '${name}'`));
        answers.push(...await Promise.all([
          at[0]('DELETE', `/contacts/${contact}`),
          at[1]('POST', `/documents/${document}/links`, { to: 'contact', id: contact, link_type }),
          at[2]('POST', `/link-types/${link_type}/retired`, { retired: 'yes' }),
        ]));
      }
      return [answers, {}];
    },
    async "one Document's details saved nine times"() {
      const [document] = documents(1);
      const before = revision(document);
      const answers = await nine((send, i) => send('POST', `/documents/${document}/details`, { revision: before, title: `Saved ${i}`, document_type: type(document) }));
      return [answers, { 'one save counts': revision(document) === before + 1, 'one is logged': logged('document.details_changed', document) === 1 }];
    },
    async 'one Document type given nine default Folders'() {
      const type = ask(`SELECT id FROM document_types WHERE company_id = '${company}' ORDER BY id LIMIT 1`);
      const folders = ask(`SELECT id FROM folders WHERE company_id = '${company}' AND acl_folder_id = id AND NOT restricted ORDER BY id LIMIT 9`).split('\n');
      ask(`DELETE FROM document_type_folders WHERE company_id = '${company}' AND type_id = '${type}'`);
      const before = ask(`SELECT coalesce(max(id), '') FROM activity_log WHERE company_id = '${company}'`);
      const answers = await nine((send, i) => send('POST', `/document-types/${type}/folder`, { folder: folders[i] }));
      const [olds, news] = ['old', 'new'].map((which) => ask(`SELECT coalesce(p.payload->>'${which}_folder_id', 'none') FROM activity_log l
        JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
        WHERE l.company_id = '${company}' AND l.id > '${before}' AND l.action = 'document_type.default_folder_changed' AND l.subject_id = '${type}'`).split('\n'));
      const last = ask(`SELECT folder_id FROM document_type_folders WHERE company_id = '${company}' AND type_id = '${type}'`);
      const steps = JSON.stringify([...olds, last].sort()) === JSON.stringify(['none', ...news].sort());
      return [answers, { 'nine Folders to choose from': folders.length === 9, 'each change is logged': news.length === 9, 'each starts where the one before ended': steps }];
    },
    async 'one Inbox item filed three times'() {
      const answers = [];
      let wrong = 0;
      const chosen = ask(`SELECT id FROM document_types WHERE company_id = '${company}' AND retired_at IS NULL LIMIT 1`);
      for (const document of ask(`SELECT id FROM documents WHERE company_id = '${company}' AND status = 'inbox' LIMIT 6`).split('\n')) {
        answers.push(...await Promise.all(at.map((send) => send('POST', `/inbox/${document}/file`, { document_type: chosen, file_as: 'official', title: some(), folder: general }))));
        wrong += Number(logged('document.filed', document) !== 1);
      }
      return [answers, { 'filed once each': wrong === 0 }];
    },
    async 'two Inbox items with one file, each left for the other'() {
      const answers = [];
      let wrong = 0;
      const waiting = ask(`SELECT id FROM documents WHERE company_id = '${company}' AND status = 'inbox' AND put_aside_at IS NULL AND created_by = ${people[0]} LIMIT 12`).split('\n');
      for (let i = 0; i < waiting.length - 1; i += 2) {
        const [one, two] = [waiting[i], waiting[i + 1]];
        answers.push(...await Promise.all([[one, two], [two, one]].map(([item, document]) => at[0]('POST', `/inbox/${item}/use-existing`, { document }))));
        wrong += Number(count(`documents WHERE id IN ('${one}', '${two}') AND put_aside_at IS NOT NULL`) !== 1);
      }
      return [answers, { 'there were some': waiting.length === 12, 'one of the two stays': wrong === 0 }];
    },
    async 'a Document type deleted while it is given'() {
      const answers = [];
      for (const document of documents(8)) {
        const name = `Type ${some()}`;
        await done(at[0]('POST', '/document-types', { name, aliases: [], default_file_as: 'official', issue_statuses: [] }));
        const chosen = ask(`SELECT id FROM document_types WHERE name = '${name}'`);
        answers.push(...await Promise.all([
          at[0]('DELETE', `/document-types/${chosen}`),
          at[1]('POST', `/documents/${document}/details`, { revision: revision(document), title: some(), document_type: chosen }),
          at[2]('POST', `/document-types/${chosen}/retired`, { retired: 'yes' }),
        ]));
      }
      return [answers, {}];
    },
    async 'a Contact deleted while a Project takes it'() {
      const answers = [];
      for (const contact of ask(`SELECT id FROM contacts WHERE company_id = '${company}' AND deleted_at IS NULL ORDER BY random() LIMIT 10`).split('\n')) {
        const now = Number(ask(`SELECT revision FROM contacts WHERE id = '${contact}'`));
        answers.push(...await Promise.all([
          at[0]('DELETE', `/contacts/${contact}`),
          at[1]('POST', '/projects', { name: `With ${some()}`, contact, status: 'active' }),
          at[2]('POST', `/contacts/${contact}`, { revision: now, name: `Late ${some()}`, kind: 'organisation' }),
        ]));
      }
      return [answers, {}];
    },
    async 'a role deleted while it is given'() {
      const answers = [];
      for (let round = 0; round < 8; round++) {
        const name = `Role ${some()}`;
        await done(at[0]('POST', '/roles', { name, abilities: ['use'] }));
        const given = ask(`SELECT id FROM roles WHERE name = '${name}'`);
        const list = await folder(`For ${some()}`);
        answers.push(...await Promise.all([
          at[0]('DELETE', `/roles/${given}`),
          at[1]('POST', `/people/${user(10 + round)}/role`, { role: given }),
          at[2]('POST', '/people/invitations', { name: 'New', email: `${some()}@new.test`, role: given }),
          at[1]('POST', `/folders/${list}/grants`, { grantee: `role:${given}`, level: 'view' }),
        ]));
      }
      return [answers, {}];
    },
    async 'someone deactivated while they are given things'() {
      const answers = [];
      for (let n = 10; n < 16; n++) {
        const list = await folder(`For ${some()}`);
        answers.push(...await Promise.all([
          at[0]('POST', `/people/${user(n)}/deactivated`, { deactivated: true }),
          at[1]('POST', `/folders/${list}/grants`, { grantee: `person:${user(n)}`, level: 'view' }),
          at[2]('POST', `/people/${user(n)}/role`, { role: staff }),
        ]));
      }
      return [answers, {}];
    },
    async 'a comment deleted by three'() {
      const answers = [];
      let once = true;
      for (const document of documents(6)) {
        const says = some();
        await done(at[0]('POST', `/documents/${document}/comments`, { comment: says }));
        const comment = ask(`SELECT id FROM comments WHERE company_id = '${company}' AND body = '${says}'`);
        answers.push(...await nine((send) => send('DELETE', `/documents/${document}/comments/${comment}`)));
        once &&= logged('document.comment_deleted', document) === 1 && count(`comments WHERE id = '${comment}' AND deleted_at IS NOT NULL`) === 1;
      }
      return [answers, { 'one of them deleted it': once && answers.filter(({ status }) => status === 302).length === 6 }];
    },
    async 'an Inbox item filed and taken out at once'() {
      const answers = [];
      let once = true;
      const chosen = ask(`SELECT id FROM document_types WHERE company_id = '${company}' AND preset_key = 'contract'`);
      for (const item of ask(`SELECT id FROM documents WHERE company_id = '${company}' AND status = 'inbox' AND put_aside_at IS NULL LIMIT 6`).split('\n')) {
        answers.push(...await Promise.all([
          at[0]('POST', `/inbox/${item}/take-out`), at[1]('POST', `/inbox/${item}/take-out`),
          at[2]('POST', `/inbox/${item}/file`, { document_type: chosen, file_as: 'official', title: some(), folder: general }),
        ]));
        const filed = logged('document.filed', item), out = logged('document.put_aside', item);
        once &&= filed + out === 1 && count(`documents WHERE id = '${item}' AND (status = 'filed') = ${filed === 1} AND (put_aside_at IS NOT NULL) = ${out === 1}`) === 1;
      }
      return [answers, { 'one of them, and logged once': once }];
    },
    async 'a scan split, filed and taken out at once'() {
      const answers = [];
      let once = true;
      const chosen = ask(`SELECT id FROM document_types WHERE company_id = '${company}' AND preset_key = 'contract'`);
      for (const item of ask(`SELECT id FROM documents WHERE company_id = '${company}' AND status = 'inbox' AND put_aside_at IS NULL LIMIT 6`).split('\n')) {
        ask(`SET session_replication_role = replica; UPDATE original_files SET digitally_signed = false WHERE version_id IN (SELECT id FROM versions WHERE document_id = '${item}')`);
        ask(`INSERT INTO previews (company_id, version_id, pages, ready, cut) SELECT company_id, id, 3, 3, false FROM versions WHERE document_id = '${item}'
          ON CONFLICT (company_id, version_id) DO UPDATE SET pages = 3, ready = 3`);
        const parts = { parts: ['1', '2-3'] };
        answers.push(...await Promise.all([
          at[0]('POST', `/inbox/${item}/split`, parts), at[1]('POST', `/inbox/${item}/split`, parts), at[1]('POST', `/inbox/${item}/take-out`),
          at[2]('POST', `/inbox/${item}/file`, { document_type: chosen, file_as: 'official', title: some(), folder: general }),
        ]));
        const filed = logged('document.filed', item), out = logged('document.put_aside', item), split = logged('document.split', item);
        once &&= filed + out + split === 1 && count(`scan_parts WHERE scan_id = '${item}'`) === 2 * split;
      }
      return [answers, { 'one of them, and split once': once }];
    },
    async 'a request filled and cancelled at once'() {
      const answers = [];
      let once = true;
      const contact = id('CN', 13);
      for (const item of ask(`SELECT id FROM documents WHERE company_id = '${company}' AND status = 'inbox' AND put_aside_at IS NULL LIMIT 6`).split('\n')) {
        const chosen = ask(`SELECT id FROM document_types WHERE company_id = '${company}' AND preset_key = 'contract'`);
        const needed = some();
        await done(at[0]('POST', `/contacts/${contact}/requests`, { document_type: chosen, person: people[1], needed }));
        const request = ask(`SELECT id FROM document_requests WHERE company_id = '${company}' AND needed = '${needed}'`);
        ask(`INSERT INTO upload_attachments (company_id, upload_id, request_id) SELECT company_id, id, '${request}' FROM uploads WHERE document_id = '${item}'
          ON CONFLICT (company_id, upload_id) DO UPDATE SET request_id = excluded.request_id`);
        answers.push(...await Promise.all([
          at[0]('POST', `/inbox/${item}/file`, { document_type: chosen, file_as: 'official', title: some(), folder: general }),
          at[1]('DELETE', `/requests/${request}`),
          at[2]('DELETE', `/requests/${request}`),
        ]));
        const filled = logged('document.request_filled', item);
        const cancelled = count(`activity_log l JOIN activity_payloads p ON p.entry_id = l.id WHERE l.company_id = '${company}' AND l.action = 'contact.request_cancelled' AND p.payload->>'request_id' = '${request}'`);
        once &&= filled + cancelled === 1 && count(`document_requests WHERE id = '${request}' AND state = '${filled ? 'filled' : 'cancelled'}'`) === 1;
      }
      return [answers, { 'it ends once, as the log says': once }];
    },
    async 'a Version approved, rejected and stopped at once'() {
      const answers = [];
      let once = true, whole = true;
      const kind = `01KDTT${crypto.randomBytes(10).toString('hex').toUpperCase()}`;
      ask(`INSERT INTO document_types (company_id, id, name) VALUES ('${company}', '${kind}', 'Approved ${some()}')`);
      for (const document of official(8)) {
        ask(`UPDATE documents SET document_type_id = '${kind}', type_details = '{}' WHERE id = '${document}'`);
        const version = anotherVersion(document);
        // Nine give it its steps; one wins, and none is there twice.
        answers.push(...await nine((send) => send('POST', `/document-types/${kind}/steps`, { steps: [`person:${people[1]}`, `person:${people[2]}`] })));
        whole &&= count(`document_type_steps WHERE type_id = '${kind}'`) === 2;
        answers.push(...await Promise.all([0, 1, 2].map(() => at[0]('POST', `/versions/${version}/approval`))));
        whole &&= count(`approvals WHERE version_id = '${version}'`) === 1;
        const step = (n) => at[n]('POST', `/versions/${version}/approval/approve`);
        answers.push(...await Promise.all([
          step(1), step(1), step(2), step(2), at[2]('POST', `/versions/${version}/approval/reject`, { reason: 'Page 3 is missing' }),
          at[0]('DELETE', `/versions/${version}/approval`), at[0]('POST', `/versions/${version}/official`),
        ]));
        const state = ask(`SELECT state FROM approvals WHERE version_id = '${version}'`);
        const approved = logged('version.approved', version);
        const ended = logged('version.approval_rejected', version) + logged('version.approval_cancelled', version);
        once &&= (state === 'approved' ? approved === 2 && ended === 0 : approved < 2 && ended === (state === 'open' ? 0 : 1))
          && approved === count(`approval_steps s JOIN approvals a ON a.company_id = s.company_id AND a.id = s.approval_id WHERE a.version_id = '${version}' AND s.decided_at IS NOT NULL`);
        whole &&= count(`version_states WHERE version_id = '${version}' AND state = 'official'`) === 0 || state === 'approved';
      }
      return [answers, { 'each step is taken once': once, 'nothing is Official without its approval': whole }];
    },
    async 'a checklist changed, given and deleted at once'() {
      const answers = [];
      const [one, two] = ask(`SELECT id FROM document_types WHERE company_id = '${company}' AND retired_at IS NULL ORDER BY id LIMIT 2`).split('\n');
      const project = id('PR', 13);
      let whole = true;
      for (let round = 0; round < 6; round++) {
        const name = some();
        answers.push(...await nine((send) => send('POST', '/checklists', { name, is_for: 'project', types: [one] })));
        whole &&= count(`checklists WHERE company_id = '${company}' AND name = '${name}'`) === 1;
        const list = ask(`SELECT id FROM checklists WHERE company_id = '${company}' AND name = '${name}'`);
        answers.push(...await nine((send, i) => [
          () => send('POST', `/checklists/${list}`, { name, types: [two] }),
          () => send('POST', `/projects/${project}/checklist`, { checklist: list }),
          () => send('DELETE', `/checklists/${list}`),
        ][i % 3]()));
        whole &&= count(`record_checklists WHERE company_id = '${company}' AND project_id = '${project}'`) <= 1 && count(`checklists WHERE id = '${list}'`) === 0;
      }
      return [answers, { 'one has the name, and a deleted one is nowhere': whole }];
    },
    async 'an industry pack switched on and off at once'() {
      const answers = [];
      const pack = id('PK', 12, 0);
      let once = true;
      for (let round = 0; round < 3; round++) {
        const body = { number: 5, types: ['type_1', 'type_2'], folders: round === 0 ? ['folder_1'] : [] };
        answers.push(...await nine((send) => send('POST', `/packs/${pack}`, body)));
        once &&= count(`document_types WHERE company_id = '${company}' AND name LIKE 'Pack 12 type %'`) === 2
          && count(`pack_parts WHERE company_id = '${company}' AND pack_id = '${pack}' AND kind = 'type'`) === 2;
        answers.push(...await nine((send) => send('DELETE', `/packs/${pack}`)));
        once &&= count(`document_types WHERE company_id = '${company}' AND name LIKE 'Pack 12 type %'`) === 0;
      }
      return [answers, { 'each part is added once': once && count(`folders WHERE company_id = '${company}' AND name = 'Pack 12 Folder 1'`) === 1 }];
    },
    async 'the last connections there may be, made and ended at once'() {
      const answers = [];
      const works = `connections WHERE company_id = '${company}' AND ended_at IS NULL AND expires_at > now()`;
      let kept = true;
      for (let round = 0; round < 3; round++) {
        // Room for one more.
        const spare = ask(`SELECT id FROM ${works} ORDER BY id LIMIT 1`);
        await done(at[0]('DELETE', `/connections/${spare}`));
        const made = await nine((send, i) => send('POST', '/connections', { name: `Race ${round} ${i}`, scopes: ['read'], days: 90 }));
        kept &&= count(works) === 50 && made.filter((one) => one.status === 302).length >= 1;
        const one = ask(`SELECT id FROM ${works} ORDER BY id DESC LIMIT 1`);
        const ended = logged('connection.ended', one);
        answers.push(...made, ...await nine((send) => send('DELETE', `/connections/${one}`)));
        kept &&= logged('connection.ended', one) === ended + 1;
        await done(at[0]('POST', '/connections', { name: `Filling ${round}`, scopes: ['read'], days: 90 }));
      }
      return [answers, { 'never more than there may be, and each ended once': kept }];
    },
    async 'the last share links there may be, made and ended at once'() {
      const answers = [];
      const [document] = official(1);
      const works = `share_links k JOIN versions v ON v.id = k.version_id WHERE v.document_id = '${document}' AND k.ended_at IS NULL`;
      const number = Number(ask(`SELECT v.number FROM versions v JOIN version_states s ON s.version_id = v.id WHERE v.document_id = '${document}' AND s.state = 'official'`));
      const make = (send, name) => send('POST', `/documents/${document}/share-links`, { version: number, for_whom: name, days: 1, download: false, password: null });
      let kept = true;
      for (let n = count(works); n < 17; n++) {
        ask(`SET app.company_id = '${company}'; INSERT INTO share_links (company_id, id, version_id, user_id, for_whom, token_hash, may_download, expires_at)
          SELECT company_id, new_ulid(), version_id, ${people[0]}, 'Filling', encode(sha256(gen_random_uuid()::text::bytea), 'hex'), false, now() + interval '1 day'
          FROM version_states WHERE document_id = '${document}' AND state = 'official'`);
      }
      const made = await nine((send, i) => make(send, `Race ${i}`));
      kept &&= count(works) === 20;
      const one = ask(`SELECT k.id FROM ${works} ORDER BY k.id DESC LIMIT 1`);
      const ended = await nine((send) => send('DELETE', `/documents/${document}/share-links/${one}`));
      kept &&= logged('document.link_ended', document) === 1;
      answers.push(...made, ...ended);
      return [answers, { 'never more than there may be, and each ended once': kept }];
    },
    async 'one upload link begun in three browsers while it is ended'() {
      const answers = [];
      let once = true, few = true;
      for (let round = 0; round < 6; round++) {
        const [token, link] = [some().repeat(7), id('XZ', round + 1, 0)];
        ask(`DELETE FROM cache; SET app.company_id = '${company}'; INSERT INTO upload_links (company_id, id, user_id, for_whom, needed, token_hash, most_files, most_bytes, expires_at)
          VALUES ('${company}', '${link}', ${people[0]}, 'Race', 'Anything', encode(sha256('${token}'), 'hex'), 2, 1048576, now() + interval '1 day')`);
        await Promise.all([0, 1, 2].map((n) => at[n]('GET', `/send/${token}`)));
        const begin = (send, n) => send('POST', `/send/${token}/files`, { filename: `race-${n}.pdf`, mime_type: 'application/pdf', size: 9 });
        answers.push(...await Promise.all([nine(begin), round % 2 ? at[0]('DELETE', `/upload-links/${link}`) : []].flat()).then((all) => all.flat()));
        once &&= logged('upload.link_used', link) <= 1;
        const sent = count(`uploads WHERE channel = 'link' AND sent_from = '${link}'`);
        few &&= sent <= 2 && (round % 2 === 1 || sent === 2);
      }
      return [answers, { 'one browser takes it, once': once, 'it takes no more files than it says': few }];
    },
    async 'one held email let in by three while it is removed, and one address made nine times'() {
      const answers = [];
      let once = true;
      for (let n = 1; n <= 6; n++) {
        const mail = id('MM', n, 0);
        const letIn = (send) => send('POST', `/scan-to-email/messages/${mail}/let-in`, { user: people[0], approve: false });
        answers.push(...await Promise.all([letIn(at[0]), letIn(at[1]), at[2]('DELETE', `/scan-to-email/messages/${mail}`), letIn(at[2])]));
        once &&= logged('upload.mail_let_in', mail) + logged('upload.mail_removed', mail) === 1;
      }
      answers.push(...await nine((send) => send('POST', '/scan-to-email/address')));
      const works = count(`mail_addresses WHERE company_id = '${company}' AND ended_at IS NULL`);
      return [answers, { 'one decision counts and is logged': once, 'one address works': works === 1 }];
    },
    async 'someone outside shut out while a Folder is opened to them'() {
      const answers = [];
      let once = true, nothing = true;
      const chosen = ask(`SELECT id FROM document_types WHERE company_id = '${company}' AND preset_key = 'contract'`);
      const folder = ask(`SELECT id FROM folders WHERE company_id = '${company}' AND acl_folder_id = id AND NOT confidential ORDER BY id LIMIT 1`);
      for (let n = 101; n <= 106; n++) {
        const person = id('XP', n, 0);
        const open = () => at[0]('POST', `/folders/${folder}/outside`, { person, may: n % 2 ? 'look' : 'download' });
        answers.push(...await Promise.all([
          open(), at[1]('POST', `/people/outside/${person}/end`), at[2]('POST', `/people/outside/${person}/end`), open(),
          at[0]('POST', `/contacts/${id('CN', 14)}/requests`, { document_type: chosen, outside: person, needed: some() }),
        ]));
        once &&= logged('portal.ended', person) === 1;
        nothing &&= count(`outside_folders WHERE person_id = '${person}'`) + count(`document_requests WHERE asked_outside = '${person}' AND state = 'open'`) === 0;
      }
      return [answers, { 'their access ends once': once, 'nothing is open to them or asked of them afterwards': nothing }];
    },
    async 'one person outside invited by three at once'() {
      ask(`SET app.company_id = '${company}'; UPDATE outside_people SET ended_at = now(), ended_by = ${people[0]} WHERE company_id = '${company}' AND id > '${id('XP', 190, 0)}' AND ended_at IS NULL`);
      const email = `${some()}@client.test`;
      const answers = await nine((send) => send('POST', '/people/outside', { name: 'Race', email }));
      return [answers, { 'they are in the list once': count(`outside_people WHERE email = '${email}'`) === 1 }];
    },
    async 'someone who opens their notifications while they are sent'() {
      const answers = [];
      for (let round = 0; round < 3; round++) {
        await done(at[0]('POST', '/notifications/emails', { emails: 'never' }));
        // The page comes to them by their ids, and the emails as they lie: from two sides. Someone
        // holds the one in the middle until both stand before it.
        const lie = (n) => `01KDNW${String(n).padStart(20, '0')}`;
        ask(`DELETE FROM notifications WHERE company_id = '${company}' AND user_id = ${people[0]};
          INSERT INTO notifications (company_id, id, user_id, kind, document_id, actor_id)
          SELECT '${company}', '01KDNW' || lpad(n::text, 20, '0'), ${people[0]}, 'filed', '${id('DC', 1)}', ${people[1]} FROM generate_series(90, 1, -1) n`);
        const held = later(`BEGIN; SELECT 1 FROM notifications WHERE company_id = '${company}' AND id = '${lie(45)}' FOR UPDATE; SELECT pg_sleep(1.5); COMMIT`);
        await new Promise((go) => { setTimeout(go, 500); });
        answers.push(...await Promise.all([at[0]('GET', '/notifications'), at[0]('POST', '/notifications/emails', { emails: 'at_once' })]));
        await held;
      }
      return [answers, {}];
    },
    async 'everything at once, 150 requests'() {
      const few = documents(6);
      const place = ask(`SELECT id FROM folders WHERE company_id = '${company}' AND id = '${id('FD', 1)}'`);
      const answers = await Promise.all(Array.from({ length: 150 }, (_, i) => {
        const send = at[i % 3];
        const document = few[i % 6];
        return [
          () => send('POST', `/documents/${document}/move`, { folder: i % 2 ? general : place }),
          () => send('GET', `/documents/${document}`),
          () => send('GET', '/activity'),
          () => send('POST', `/folders/${place}/rename`, { name: `Folder 1 ${i % 4}` }),
          () => send('POST', '/contacts', { name: some(), kind: 'organisation' }),
          () => send('POST', `/documents/${few[(i + 1) % 6]}/trash`),
          () => send('POST', `/trash/documents/${document}/restore`),
        ][i % 7]();
      }));
      return [answers, {}];
    },
    async 'three admins take away one another\'s role'() {
      const answers = [];
      let none = 0;
      for (let round = 0; round < 8; round++) {
        allAdmins();
        answers.push(...await Promise.all(at.map((send, i) => send('POST', `/people/${people[(i + 1) % 3]}/role`, { role: staff }))));
        none += Number(count(`memberships WHERE company_id = '${company}' AND role_id = '${admin}' AND deactivated_at IS NULL`) === 0);
      }
      allAdmins();
      return [answers, { 'an admin is left': none === 0 }];
    },
    // Last: it signs them out.
    async 'three admins deactivate one another'() {
      const answers = await Promise.all(at.map((send, i) => send('POST', `/people/${people[(i + 1) % 3]}/deactivated`, { deactivated: true })));
      const left = count(`memberships WHERE company_id = '${company}' AND role_id = '${admin}' AND deactivated_at IS NULL`);
      allAdmins();
      return [answers, { 'an admin is left': left > 0 }];
    },
  };

  const chosen = process.argv.slice(2);
  let failed = 0;
  for (const [name, race] of Object.entries(races)) {
    if (chosen.length && !chosen.includes(name)) continue;
    const [answers, rules] = await race();
    const wrong = Object.entries(rules).filter(([, kept]) => !kept).map(([rule]) => `not so: ${rule}`);
    // 302 is done; 403, 404 and 422 are the app's own refusals.
    for (const answer of answers.filter(({ status }) => ![200, 302, 403, 404, 422].includes(status)).slice(0, 2)) wrong.push(`${answer.path} answered ${answer.status} ${answer.text}`);
    if (!answers.some(({ status }) => status === 302)) wrong.push(`nothing went through: ${answers[0]?.text}`);
    const tally = Object.entries(Object.groupBy(answers, ({ status }) => status)).map(([status, those]) => `${those.length} × ${status}`).join(', ');
    console.log(`${wrong.length ? 'FAILED' : 'ok'}: ${name} (${tally})`);
    if (process.env.REFUSALS) for (const text of new Set(answers.filter(({ status }) => status > 399).map((answer) => `${answer.status} ${answer.text}`))) console.log(`    ${text}`);
    for (const line of wrong) console.log(`    ${line}`);
    failed += Number(wrong.length > 0);
  }
  await browser.close();
  process.exit(failed ? 1 : 0);
})().catch((error) => {
  console.error(error);
  process.exit(1);
});
