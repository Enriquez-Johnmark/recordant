//! W14.10 (D-217): making a Document from a template, an ordinary Word
//! Document with places in it. What is made has the right Contact's and
//! Project's data, passes the same checks as an upload and is filed as a
//! Draft; nobody learns of a template they cannot open.

mod support;

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use app::models::User;
use app::projects::Word;
use app::storage::Marks;
use app::templates::{EMPTY, NAME_IT, fill, places};
use app::tenancy;
use app::testing::fixtures;
use app::zip::Zip;
use flate2::read::DeflateDecoder;
use laravel::db;
use laravel::queue::{self, QueueFake};
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use support::antivirus::TOO_DEEP;
use support::arriving::scan;
use support::folders::{Office, in_a, logged, office};
use support::reading::{read, storage, version_of};
use support::storage::{app_with_storage, storage_running};
use support::tools::tools_ready;
use support::zips::zip;

const WORD: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

const BODY: &str = "word/document.xml";
const HEADER: &str = "word/header1.xml";

/// A Word file with these paragraphs, each of pieces as Word leaves them,
/// and a header.
fn letter(paragraphs: &[&[&str]], header: &str) -> Vec<u8> {
    let text = |pieces: &[&str]| {
        let runs: String = pieces
            .iter()
            .map(|piece| format!("<w:r><w:rPr><w:b/></w:rPr><w:t>{piece}</w:t></w:r>"))
            .collect();
        format!("<w:p>{runs}</w:p>")
    };
    let body: String = paragraphs.iter().map(|pieces| text(pieces)).collect();
    let names = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let types = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let of = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let relations = "http://schemas.openxmlformats.org/package/2006/relationships";
    packed(&[
        (
            "[Content_Types].xml",
            format!(
                r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="{types}.document.main+xml"/><Override PartName="/word/header1.xml" ContentType="{types}.header+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0"?><Relationships xmlns="{relations}"><Relationship Id="rId1" Type="{of}/officeDocument" Target="word/document.xml"/></Relationships>"#
            ),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(
                r#"<?xml version="1.0"?><Relationships xmlns="{relations}"><Relationship Id="rId1" Type="{of}/header" Target="header1.xml"/></Relationships>"#
            ),
        ),
        (
            "word/document.xml",
            format!(
                r#"<?xml version="1.0"?><w:document {names}><w:body>{body}<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr></w:body></w:document>"#
            ),
        ),
        (
            "word/header1.xml",
            format!(
                r#"<?xml version="1.0"?><w:hdr {names}>{}</w:hdr>"#,
                text(&[header])
            ),
        ),
        // Not words, though it holds the letters of a place.
        ("customXml/item1.xml", "<a>{{today}}</a>".to_owned()),
    ])
}

fn packed(files: &[(&str, impl AsRef<[u8]>)]) -> Vec<u8> {
    let mut zip = Zip::new(Timestamp::now()).expect("a zip");
    for (name, content) in files {
        zip.start(name, true).expect("a file");
        zip.write(content.as_ref()).expect("its content");
        zip.end().expect("its end");
    }
    zip.finish().expect("the list");
    zip.take()
}

/// What is in the part `name` of a zip.
fn part(file: &[u8], name: &str) -> String {
    let entries = app::formats::zip_list(&mut Cursor::new(file), file.len() as u64)
        .expect("read")
        .expect("whole");
    let entry = entries
        .iter()
        .find(|entry| entry.name == name)
        .expect("the part");
    let at = usize::try_from(entry.at).expect("small");
    let long = |at: usize| usize::from(u16::from_le_bytes([file[at], file[at + 1]]));
    let start = at + 30 + long(at + 26) + long(at + 28);
    let mut content = String::new();
    DeflateDecoder::new(&file[start..])
        .read_to_string(&mut content)
        .expect("packed");
    content
}

/// What a part of a Word file says, a line for each paragraph.
fn says(file: &[u8], name: &str) -> String {
    let mut said = String::new();
    for tag in part(file, name).split('<') {
        let (tag, text) = tag.split_once('>').unwrap_or_default();
        if tag == "w:t" || tag.starts_with("w:t ") {
            said += text;
        } else if tag == "/w:p" || tag == "w:br/" {
            said += "\n";
        }
    }
    said.trim_end().to_owned()
}

fn values(of: &[(&str, &str)]) -> BTreeMap<String, String> {
    of.iter()
        .map(|(place, says)| ((*place).to_owned(), (*says).to_owned()))
        .collect()
}

#[test]
fn places_are_found_however_they_are_typed() {
    let cases: [(&str, &[&str]); 8] = [
        ("Dear {{contact.name}},", &["contact.name"]),
        ("{{ Contact . Name }}{{TODAY}}", &["contact.name", "today"]),
        ("{{contact.\nname}}", &["contact.name"]),
        ("an open {{ pair, then {{today}}", &["today"]),
        ("{{}} {{ }} {today} today}} {{today", &[]),
        ("{{{today}}} {{a}b}} {{a{b}}", &["today"]),
        ("}}{{today}}", &["today"]),
        ("", &[]),
    ];
    for (text, expected) in cases {
        assert_eq!(places(text), expected, "{text}");
    }
    assert!(places(&format!("{{{{{}}}}}", "x".repeat(101))).is_empty());
    assert_eq!(places(&format!("{{{{{}}}}}", "x".repeat(100))).len(), 1);
}

#[test]
fn a_letter_is_filled_and_the_rest_stays() {
    let file = letter(
        &[
            &["Dear ", "{{", "contact", ".name}} and", " all,"],
            &["{{contact.address}}"],
            &["No. {{matter.code}}/{{matter.code}}, {{Contact.", "TIN}}"],
            &["{{your name}} &amp; {{contact.name", "}}"],
            &["{{contact", "."],
            &["name}} is in two paragraphs"],
        ],
        "{{company.name}}",
    );
    let values = values(&[
        ("contact.name", "Reyes & <Sons>\u{1}"),
        ("contact.address", "9 Rizal St\nMakati "),
        ("contact.tin", "000-101-528-000"),
        ("matter.code", "{{today}}"),
        ("company.name", "Dela Cruz Trading"),
        ("today", "5 January 2027"),
    ]);
    let filled = fill(&file, &values, Timestamp::now())
        .expect("no error of ours")
        .expect("filled");
    assert_eq!(
        says(&filled, BODY),
        "Dear Reyes &amp; &lt;Sons&gt; and all,\n9 Rizal St\nMakati\nNo. {{today}}/{{today}}, 000-101-528-000\n{{your name}} &amp; Reyes &amp; &lt;Sons&gt;\n{{contact.\nname}} is in two paragraphs"
    );
    assert_eq!(says(&filled, HEADER), "Dela Cruz Trading");
    for untouched in ["[Content_Types].xml", "customXml/item1.xml"] {
        assert_eq!(part(&filled, untouched), part(&file, untouched));
    }
    // The space after a place is kept, and so is the look of each piece.
    let body = part(&filled, BODY);
    assert!(
        body.contains(r#"<w:t xml:space="preserve"> and</w:t>"#),
        "{body}"
    );
    assert_eq!(body.matches("<w:b/>").count(), 13);
}

#[test]
fn a_file_that_cannot_be_filled_says_why() {
    let values = values(&[("today", "5 January 2027")]);
    let why = |file: &[u8]| {
        fill(file, &values, Timestamp::now())
            .expect("no error of ours")
            .expect_err("not filled")
    };
    let plain = letter(&[&["Dear {{contact.name}}"]], "");
    assert!(why(&plain).contains("no place"));
    assert!(why(b"PK\x03\x04 and nothing more").contains("can't be opened"));
    let mut cut = letter(&[&["{{today}}"]], "");
    let start = cut.windows(4).position(|four| four == b"PK\x03\x04");
    cut[start.expect("a start")] = b'X';
    assert!(why(&cut).contains("can't be opened"));
    let signed = packed(&[
        ("word/document.xml", "<w:t>{{today}}</w:t>"),
        ("_xmlsignatures/sig1.xml", "<a/>"),
    ]);
    assert!(why(&signed).contains("digitally signed"));
    // 201 MB of nothing, in a file of some 200 kB.
    let mut zip = Zip::new(Timestamp::now()).expect("a zip");
    zip.start("word/media/image1.bmp", true).expect("a file");
    for _ in 0..201 {
        zip.write(&vec![0; 1_048_576]).expect("its content");
    }
    zip.end().expect("its end");
    zip.finish().expect("the list");
    assert!(why(&zip.take()).contains("too large"));
    // Nor half of that twice.
    let mut zip = Zip::new(Timestamp::now()).expect("a zip");
    for name in ["word/media/image1.bmp", "word/media/image2.bmp"] {
        zip.start(name, true).expect("a file");
        for _ in 0..101 {
            zip.write(&vec![0; 1_048_576]).expect("its content");
        }
        zip.end().expect("its end");
    }
    zip.finish().expect("the list");
    assert!(why(&zip.take()).contains("too large"));
}

/// The Lease contract with a letter as its Official Version, read.
async fn template(office: &Office, file: &[u8]) -> laravel::Result<Ulid> {
    let pair = &office.pair;
    let version = version_of(pair, file, WORD, Marks::clean(None)).await?;
    fixtures::state(pair.a.company, version, "official").await?;
    let text = [says(file, HEADER), says(file, BODY)].join("\n");
    said(pair.a.company, version, &text).await?;
    Ok(*pair.a.documents.last().expect("one"))
}

/// Keep `text` as what the only page of `version` says.
async fn said(company: Ulid, version: Ulid, text: &str) -> laravel::Result<()> {
    db::query!("DELETE FROM version_texts WHERE version_id = {version}")
        .delete()
        .await?;
    db::query!(
        "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done)
         VALUES ({company}, {version}, 'read', 1, 1)"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO page_texts (company_id, version_id, page, body, read_from)
         VALUES ({company}, {version}, 1, {text}, 'file')"
    )
    .insert()
    .await?;
    Ok(())
}

async fn get(app: &Application, office: &Office, user: &User, uri: &str) -> TestResponse {
    app.get(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// The titles of the templates `user` is offered.
async fn offered(app: &Application, office: &Office, user: &User) -> Vec<String> {
    let page = get(app, office, user, "/templates").await;
    page.assert_ok();
    let list = page.assert_inertia().prop("templates").cloned();
    let list = list.expect("templates");
    let each = list.as_array().expect("a list").iter();
    each.map(|one| one["title"].as_str().expect("a title").to_owned())
        .collect()
}

async fn make(
    app: &Application,
    office: &Office,
    user: &User,
    template: Ulid,
    body: &Value,
) -> TestResponse {
    app.post(format!("/templates/{template}"))
        .acting_as(user)
        .with_session(in_a(office))
        .from(&format!("/templates/{template}"))
        .json(body.clone())
        .await
}

/// Run `sql` as the database's owner, `$1` in it the template.
async fn change(sql: &str, template: Ulid) -> laravel::Result<()> {
    let sql = sql.replace("$1", &template.to_string());
    db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(sql.clone()))
            .unprepared()
            .await?;
        Ok(())
    })
    .await
}

/// Give `user` a role of their own with these abilities.
async fn role(company: Ulid, user: &User, abilities: &[&str]) -> laravel::Result<()> {
    let role = fixtures::role(company, &format!("Of {}", user.name), abilities).await?;
    db::query!(
        "UPDATE memberships SET role_id = {role} WHERE user_id = {user.id} AND company_id = {company}"
    )
    .update()
    .await?;
    Ok(())
}

async fn link_type(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM link_types WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("the Link type"))
}

/// A Contact and a Project of company A, and what the form sends for both.
async fn asked(office: &Office) -> laravel::Result<(Ulid, Ulid, Value)> {
    let (a, jose) = (office.pair.a.company, office.jose.id);
    let contact = fixtures::contact(a, "Reyes & Sons", Some("00010152800000"), jose).await?;
    let address = "9 Rizal St\nMakati";
    db::query!("UPDATE contacts SET address = {address} WHERE id = {contact}")
        .update()
        .await?;
    let project = fixtures::project(a, "Makati fit-out", Some("MF-7"), None, jose).await?;
    let about = link_type(a, "About").await?;
    let body = json!({
        "name": " Demand letter,  Reyes ", "contact": contact, "contact_link_type": about,
        "project": project, "project_link_type": about,
        "document_type": fixtures::preset_type(a, "contract").await?, "folder": office.contracts,
    });
    Ok((contact, project, body))
}

const LETTER: &[&[&str]] = &[
    &["{{today}}"],
    &["Dear {{contact.name}}, TIN {{contact.tin}}, {{contact.email}}"],
    &["{{contact.address}}"],
    &["About {{project.name}} ({{project.code}}), {{our ref}}"],
];

/// The criterion.
#[laravel::test(app = app_with_storage)]
async fn what_is_made_has_the_right_data_and_is_a_draft(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let template = template(&office, &letter(LETTER, "{{company.name}}")).await?;
    let (contact, project, body) = asked(&office).await?;
    // One that the type would file as Official.
    let contract = body["document_type"].as_str().expect("an id").to_owned();
    db::query!("UPDATE document_types SET default_file_as = 'official' WHERE id = {contract}")
        .update()
        .await?;

    let page = get(
        &app,
        &office,
        jose,
        &format!("/templates/{template}?contact={contact}"),
    )
    .await;
    let shown = page.assert_inertia().prop("template").cloned().expect("it");
    assert_eq!(
        [
            &shown["asks_contact"],
            &shown["asks_project"],
            &shown["number"]
        ],
        [&json!(true), &json!(true), &json!(3)]
    );
    assert_eq!(shown["unknown"], json!(["ourref"]));
    assert_eq!(shown["folder"], "Contracts");
    let named = page.assert_inertia().prop("contact").cloned();
    assert_eq!(named, Some(json!([contact, "Reyes & Sons"])));

    let sent = make(&app, &office, jose, template, &body).await;
    sent.assert_redirect_to(format!("/contacts/{contact}"));
    let made: Option<Value> = db::query!(
        "SELECT json_build_object('id', d.id, 'title', d.title, 'status', d.status, 'folder', d.folder_id,
                'by', d.created_by, 'state', s.state, 'key', o.storage_key, 'filename', o.filename,
                'size', u.size_bytes = o.size_bytes AND o.size_bytes > 0, 'upload', u.status,
                'arrived', (SELECT v.channel FROM versions v WHERE v.id = s.version_id),
                'links', (SELECT json_agg(coalesce(l.contact_id, l.project_id) ORDER BY l.contact_id) FROM document_links l WHERE l.document_id = d.id),
                'left', (SELECT count(*) FROM upload_templates))
         FROM documents d JOIN uploads u ON u.document_id = d.id
         JOIN version_states s ON s.document_id = d.id
         JOIN original_files o ON o.version_id = s.version_id
         WHERE d.company_id = {a} AND d.title LIKE 'Demand%'"
    )
    .scalar()
    .await?;
    let made = made.expect("a Document");
    let key = made["key"].as_str().expect("a key").to_owned();
    assert_eq!(
        made,
        json!({
            "id": made["id"], "title": "Demand letter, Reyes", "status": "filed",
            "folder": office.contracts, "by": jose.id, "state": "draft", "key": key,
            "filename": "Demand letter, Reyes.docx", "size": true, "upload": "clean",
            "arrived": "template",
            "links": [contact, project], "left": 0,
        })
    );
    let mut file = Vec::new();
    let mut stored = storage().original(&key).await?.expect("the file");
    while let Some(bytes) = stored.next().await {
        file.extend_from_slice(&bytes.expect("bytes"));
    }
    let today: Option<String> =
        db::query!("SELECT to_char(now() AT TIME ZONE 'Asia/Manila', 'FMDD FMMonth YYYY')")
            .scalar()
            .await?;
    let today = today.expect("a day");
    assert_eq!(
        says(&file, BODY),
        format!(
            "{today}\nDear Reyes &amp; Sons, TIN 000-101-528-00000, {EMPTY}\n9 Rizal St\nMakati\nAbout Makati fit-out (MF-7), {{{{our ref}}}}"
        )
    );
    assert_eq!(says(&file, HEADER), office.pair.a.name);

    // The log says how it came to be, and to whom it may of what.
    let document = made["id"].as_str().expect("an id");
    let uploaded = logged(a, "document.uploaded").await?;
    assert_eq!(uploaded.len(), 1, "{uploaded:?}");
    let told = async |user: &User| {
        let page = get(&app, &office, user, &format!("/documents/{document}")).await;
        page.assert_ok();
        page.text()
    };
    assert!(told(jose).await.contains("from the template “"));
    let activity = get(&app, &office, &office.pair.both, "/activity").await;
    assert!(activity.text().contains("from the template “"));
    db::query!("UPDATE documents SET folder_id = {office.payroll} WHERE id = {template}")
        .update()
        .await?;
    let hidden = told(&office.pia).await;
    assert!(hidden.contains("from a template"), "{hidden}");
    // The template is as it was.
    let versions: Option<i64> =
        db::query!("SELECT count(*) FROM versions WHERE document_id = {template}")
            .scalar()
            .await?;
    assert_eq!(versions, Some(3));
    Ok(())
}

/// A company may call its Projects what it likes, and a word that begins
/// other places stays with those.
#[test]
fn a_word_for_projects_takes_no_other_place() {
    let places = |one: &str| {
        app::templates::every_place(&Word {
            one: one.to_owned(),
            many: format!("{one}s"),
        })
    };
    let holds = |places: &[String], place: &str| places.iter().any(|one| one == place);
    let work_order = places("Work Order");
    assert!(holds(&work_order, "workorder.code"));
    assert!(!holds(&work_order, "project.code"));
    for taken in ["Contact", "Company"] {
        let places = places(taken);
        for place in [
            "contact.name",
            "company.name",
            "project.name",
            "project.code",
        ] {
            assert!(holds(&places, place), "{taken}: {place}");
        }
        assert_eq!(places.len(), work_order.len());
        let own = format!("{}.code", taken.to_lowercase());
        assert!(!holds(&places, &own), "{own}");
    }
}

#[laravel::test(app = app_with_storage)]
async fn only_what_someone_can_open_is_a_template_to_them(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, jose, pia, vera) = (
        office.pair.a.company,
        &office.jose,
        &office.pia,
        &office.vera,
    );
    // A Viewer may not download.
    get(&app, &office, vera, "/templates")
        .await
        .assert_forbidden();
    role(a, vera, &["use", "download"]).await?;
    let template = template(&office, &letter(LETTER, "")).await?;
    let title: Option<String> = db::query!("SELECT title FROM documents WHERE id = {template}")
        .scalar()
        .await?;
    let title = title.expect("a title");
    let none: [&str; 0] = [];
    let page = format!("/templates/{template}");
    let is_there = async |user: &User| {
        let list = offered(&app, &office, user).await;
        let page = get(&app, &office, user, &page).await.status().as_u16();
        assert_eq!(list.len() == 1, page == 200, "{list:?} {page}");
        page == 200
    };
    assert_eq!(offered(&app, &office, pia).await, [title.as_str()]);
    assert!(is_there(jose).await);
    // She has no Folder but General.
    assert!(!is_there(vera).await);
    // In company B it is nowhere, though the person works there too.
    let there = app
        .get(&page)
        .acting_as(&office.pair.both)
        .with_session(json!({ "company_id": office.pair.b.company }))
        .await;
    there.assert_not_found();

    let version: Option<Ulid> =
        db::query!("SELECT max(id) FROM versions WHERE document_id = {template}")
            .scalar()
            .await?;
    let version = version.expect("a Version");
    // The database gives the places of one company alone.
    for (company, seen) in [(a, vec![version]), (office.pair.b.company, vec![])] {
        let found: Vec<Ulid> = tenancy::within(company, async |tx| {
            db::query!(tx, "SELECT version_id FROM places_written()")
                .select()
                .await?
                .iter()
                .map(|row| row.try_get("version_id"))
                .collect()
        })
        .await?;
        assert_eq!(found, seen);
    }
    // Its own page says that a Document can be made from it.
    let says_so = async || {
        let page = get(&app, &office, pia, &format!("/documents/{template}")).await;
        page.assert_inertia().prop("template").cloned()
    };
    assert_eq!(says_so().await, Some(json!(true)));
    // Each of these makes it no template, and is put back.
    for (breaks, mends) in [
        (
            "UPDATE documents SET folder_id = (SELECT id FROM folders WHERE name = 'Payroll' AND company_id = documents.company_id) WHERE id = '$1'",
            "UPDATE documents SET folder_id = (SELECT id FROM folders WHERE name = 'Contracts' AND company_id = documents.company_id) WHERE id = '$1'",
        ),
        (
            "UPDATE page_texts SET body = '{{today}} {{our ref}}' WHERE version_id = (SELECT max(id) FROM versions WHERE document_id = '$1')",
            "UPDATE page_texts SET body = 'For {{ Project.Name }}' WHERE version_id = (SELECT max(id) FROM versions WHERE document_id = '$1')",
        ),
        (
            "UPDATE documents SET trashed_at = now(), trashed_by = created_by WHERE id = '$1'",
            "UPDATE documents SET trashed_at = NULL, trashed_by = NULL WHERE id = '$1'",
        ),
        // Brackets in a file of another kind are not places.
        (
            of_the_file("media_type = 'application/pdf'").as_str(),
            of_the_file(&format!("media_type = '{WORD}'")).as_str(),
        ),
        // Nobody could look into it (D-193).
        (
            of_the_file("unchecked = 'unfinished'").as_str(),
            of_the_file("unchecked = NULL").as_str(),
        ),
        // It is no longer what was stored (D-196).
        (found("changed", 1).as_str(), found("sound", 2).as_str()),
        // A virus was found in it since (D-257).
        (infected(), "DELETE FROM virus_checks"),
    ] {
        change(breaks, template).await?;
        assert!(!is_there(pia).await, "{breaks}");
        change(mends, template).await?;
        assert!(is_there(pia).await, "{mends}");
    }
    // A role that may not download makes nothing of it.
    role(a, pia, &["use"]).await?;
    get(&app, &office, pia, "/templates")
        .await
        .assert_forbidden();
    get(&app, &office, pia, &page).await.assert_forbidden();
    fixtures::grant_person(a, office.contracts, pia.id, "view").await?;
    assert_eq!(says_so().await, Some(json!(false)));

    // A Draft is not used, nor is a Withdrawn one.
    fixtures::state(a, version, "withdrawn").await?;
    assert_eq!(offered(&app, &office, jose).await, none);
    get(&app, &office, jose, &page).await.assert_not_found();
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn what_does_not_fit_is_told_and_makes_nothing(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (jose, pia) = (&office.jose, &office.pia);
    let template = template(&office, &letter(LETTER, "")).await?;
    let (_, _, good) = asked(&office).await?;
    let theirs = fixtures::contact(b, "Reyes & Sons", None, office.pair.both.id).await?;
    let queue: QueueFake = queue::fake();
    for (field, value, says) in [
        ("name", json!("  "), NAME_IT),
        ("contact", json!("Reyes"), app::links::CHOOSE),
        ("contact", json!(theirs), app::links::CHOOSE),
        ("contact_link_type", json!(""), app::links::CHOOSE_TYPE),
        ("project", Value::Null, app::links::CHOOSE),
        ("project_link_type", json!(theirs), app::links::CHOOSE_TYPE),
        ("document_type", json!(""), app::document_types::NOT_OFFERED),
        (
            "folder",
            json!(office.payroll),
            app::attaching::CHOOSE_FOLDER,
        ),
        (
            "folder",
            json!(office.pair.b.folders[1]),
            app::attaching::CHOOSE_FOLDER,
        ),
    ] {
        let mut body = good.clone();
        body[field] = value;
        let refused = make(&app, &office, pia, template, &body).await;
        assert_eq!(refused.status().as_u16(), 422, "{field}");
        assert_eq!(refused.json()["errors"][field][0], says, "{field}");
    }
    // What was left out is told all at once.
    let refused = make(&app, &office, pia, template, &json!({})).await;
    assert_eq!(
        refused.json()["errors"],
        json!({
            "name": [NAME_IT],
            "contact": [app::links::CHOOSE],
            "contact_link_type": [app::links::CHOOSE_TYPE],
            "project": [app::links::CHOOSE],
            "project_link_type": [app::links::CHOOSE_TYPE],
            "document_type": [app::document_types::NOT_OFFERED],
            "folder": [app::attaching::CHOOSE_FOLDER],
        })
    );
    // Only what the template asks for.
    let version: Option<Ulid> =
        db::query!("SELECT max(id) FROM versions WHERE document_id = {template}")
            .scalar()
            .await?;
    said(a, version.expect("one"), "To {{contact.name}}").await?;
    let mut body = good.clone();
    (body["project"], body["project_link_type"]) = (Value::Null, Value::Null);
    make(&app, &office, jose, template, &body)
        .await
        .assert_redirect();
    let waiting: Option<Value> = db::query!(
        "SELECT json_agg(json_build_object('says', t.says, 'project', t.project_id, 'status', u.status))
         FROM upload_templates t JOIN uploads u ON u.id = t.upload_id WHERE t.company_id = {a}"
    )
    .scalar()
    .await?;
    assert_eq!(
        waiting,
        Some(
            json!([{ "says": { "contact.name": "Reyes & Sons" }, "project": null, "status": "quarantined" }])
        )
    );
    queue.assert_pushed_times::<app::jobs::ScanUpload>(1);
    // Someone in no Folder makes nothing.
    role(a, &office.vera, &["use", "download"]).await?;
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let refused = make(&app, &office, &office.vera, template, &good).await;
    assert_eq!(
        refused.json()["errors"]["folder"][0],
        app::attaching::CHOOSE_FOLDER
    );
    let page = get(
        &app,
        &office,
        &office.vera,
        &format!("/templates/{template}"),
    )
    .await;
    assert_eq!(page.assert_inertia().prop("attach"), Some(&Value::Null));
    Ok(())
}

/// Between asking and making, the template may close, or its Version go.
#[laravel::test(app = app_with_storage)]
async fn a_template_that_closed_meanwhile_is_not_used(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, pia) = (office.pair.a.company, &office.pia);
    let template = template(&office, &letter(LETTER, "")).await?;
    let (_, _, mut body) = asked(&office).await?;
    // Another Folder, which she keeps.
    body["folder"] = json!(office.general);
    let gone = "The template is no longer there, or you can no longer open it.";
    let large = "The template is too large to fill.";
    let payroll = format!(
        "UPDATE documents SET folder_id = '{}' WHERE id = '$1'",
        office.payroll
    );
    // Each is put back before the next.
    for (breaks, why, mends) in [
        (
            payroll,
            gone,
            format!(
                "UPDATE documents SET folder_id = '{}' WHERE id = '$1'",
                office.contracts
            ),
        ),
        (
            "UPDATE documents SET trashed_at = now(), trashed_by = created_by WHERE id = '$1'"
                .to_owned(),
            gone,
            "UPDATE documents SET trashed_at = NULL, trashed_by = NULL WHERE id = '$1'".to_owned(),
        ),
        (
            of_the_file("unchecked = 'unfinished'"),
            gone,
            of_the_file("unchecked = NULL"),
        ),
        (
            of_the_file("size_bytes = size_bytes + 31457280"),
            large,
            of_the_file("size_bytes = size_bytes - 31457280"),
        ),
        (found("changed", 1), gone, found("sound", 2)),
        (
            infected().to_owned(),
            gone,
            "DELETE FROM virus_checks".to_owned(),
        ),
    ] {
        let queue: QueueFake = queue::fake();
        make(&app, &office, pia, template, &body)
            .await
            .assert_redirect();
        drop(queue);
        change(&breaks, template).await?;
        let upload: Option<Ulid> = db::query!("SELECT upload_id FROM upload_templates")
            .scalar()
            .await?;
        let upload = upload.expect("one waits");
        app.job(scan(a, upload)).await;
        let kept: Option<Value> = db::query!(
            "SELECT json_build_array(status, reject_reason, document_id, (SELECT count(*) FROM upload_templates))
             FROM uploads WHERE id = {upload}"
        )
        .scalar()
        .await?;
        assert_eq!(kept, Some(json!(["rejected", why, null, 0])), "{breaks}");
        change(&mends, template).await?;
    }
    Ok(())
}

/// The Project may be deleted in between: the Document is made as it was
/// asked for, without that Link.
#[laravel::test(app = app_with_storage)]
async fn a_project_deleted_meanwhile_loses_its_link_alone(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, pia) = (office.pair.a.company, &office.pia);
    let template = template(&office, &letter(LETTER, "")).await?;
    let (contact, project, body) = asked(&office).await?;
    let queue: QueueFake = queue::fake();
    make(&app, &office, pia, template, &body)
        .await
        .assert_redirect();
    drop(queue);
    db::query!(
        "UPDATE projects SET deleted_at = now(), deleted_by = {pia.id} WHERE id = {project}"
    )
    .update()
    .await?;
    let upload: Option<Ulid> = db::query!("SELECT upload_id FROM upload_templates")
        .scalar()
        .await?;
    app.job(scan(a, upload.expect("one waits")))
        .await
        .assert_succeeded();
    let made: Option<Value> = db::query!(
        "SELECT json_build_array(d.status, (SELECT json_agg(coalesce(l.contact_id, l.project_id)) FROM document_links l WHERE l.document_id = d.id))
         FROM documents d WHERE d.company_id = {a} AND d.title LIKE 'Demand%'"
    )
    .scalar()
    .await?;
    assert_eq!(made, Some(json!(["filed", [contact]])));
    Ok(())
}

/// Changes what never changes in the app: the record of a template's file.
fn of_the_file(change: &str) -> String {
    format!(
        "SET LOCAL session_replication_role = replica;
         UPDATE original_files SET {change} WHERE version_id = (SELECT max(id) FROM versions WHERE document_id = '$1');
         SET LOCAL session_replication_role = origin"
    )
}

/// What a check of the template's file found, so many hours from now (W5.3).
fn found(outcome: &str, hours: u8) -> String {
    format!(
        "INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome)
         SELECT company_id, max(id), now() + interval '{hours} hours', '{outcome}' FROM versions WHERE document_id = '$1' GROUP BY company_id"
    )
}

/// The scanner found a virus in the template's file since it arrived.
const fn infected() -> &'static str {
    "INSERT INTO virus_checks (company_id, version_id, checked_at, virus, found_at)
     SELECT company_id, max(id), now(), 'Eicar', now() FROM versions WHERE document_id = '$1' GROUP BY company_id"
}

/// The scanner could not look into what was made: an admin decides, as on
/// any file, and accepts the one content that was held (D-193).
#[laravel::test(app = app_with_storage)]
async fn one_that_was_held_is_made_again_the_same(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let file = zip(&[
        (
            "word/document.xml",
            b"<w:t>{{contact.name}}</w:t>".as_slice(),
        ),
        ("word/embeddings/plan.bin", TOO_DEEP),
    ]);
    let version = version_of(&office.pair, &file, WORD, Marks::clean(None)).await?;
    fixtures::state(a, version, "official").await?;
    said(a, version, "{{contact.name}}").await?;
    let template = *office.pair.a.documents.last().expect("one");
    let (contact, _, body) = asked(&office).await?;
    make(&app, &office, jose, template, &body)
        .await
        .assert_redirect_to(format!("/contacts/{contact}"));
    let upload: Option<Ulid> = db::query!("SELECT upload_id FROM upload_templates")
        .scalar()
        .await?;
    let upload = upload.expect("what it is made of stays until it is decided");
    let status = async || -> laravel::Result<Option<String>> {
        db::query!("SELECT status FROM uploads WHERE id = {upload}")
            .scalar()
            .await
    };
    assert_eq!(status().await?.as_deref(), Some("held"));
    // A ZIP file knows the time to two seconds.
    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
    let mut session = in_a(&office);
    session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    app.post(format!("/uploads/{upload}/accept"))
        .acting_as(&office.pair.both)
        .with_session(session)
        .await
        .assert_redirect();
    assert_eq!(status().await?.as_deref(), Some("clean"));
    let made: Option<Value> = db::query!(
        "SELECT json_build_array(s.state, o.unchecked, (SELECT count(*) FROM upload_templates))
         FROM uploads u JOIN version_states s ON s.document_id = u.document_id
         JOIN original_files o ON o.version_id = s.version_id WHERE u.id = {upload}"
    )
    .scalar()
    .await?;
    assert_eq!(made, Some(json!(["draft", "unfinished", 0])));
    Ok(())
}

/// The file opens in a real program, which reads in it what was filled.
#[laravel::test(app = app_with_storage)]
async fn a_word_processor_opens_what_was_made(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let pair = &office.pair;
    // Saved by a word processor, with a place in three pieces.
    let file = support::reading::sample("templates/demand-letter.docx");
    let version = version_of(pair, &file, WORD, Marks::clean(None)).await?;
    read(pair, version).await?;
    fixtures::state(pair.a.company, version, "official").await?;
    // Its places are found in the text we read of it.
    assert_eq!(offered(&app, &office, &office.jose).await.len(), 1);
    let filled = fill(
        &file,
        &values(&[("contact.name", "Reyes & Sons"), ("company.name", "Acme")]),
        Timestamp::now(),
    )?
    .expect("filled");
    let made = version_of(pair, &filled, WORD, Marks::clean(None)).await?;
    read(pair, made).await?;
    let pages = support::reading::pages(made).await?;
    let text: String = pages.iter().map(|(body, ..)| body.as_str()).collect();
    assert!(text.contains("Dear Reyes & Sons"), "{text}");
    assert!(text.contains("Acme"), "{text}");
    assert!(text.contains("{{contact.tin}}"), "{text}");
    Ok(())
}
