//! The container that opens people's files (W3.4, D-051, D-190): that it can
//! reach nothing, that its limits hold, and what each task makes of a real
//! file. It needs the image: `scripts/tools-image.sh`.

mod support;

use std::path::Path;
use std::time::{Duration, Instant};

use app::tools::{self, Ending, Task, Tools};
use laravel::testing::prelude::*;
use support::tools::tools_ready;
use tempfile::TempDir;

/// The settings, with less time and memory than a real file gets.
fn settings(seconds: u64) -> Tools {
    let config = laravel::config();
    let mut tools = Tools::clone(config.section::<Tools>());
    tools.seconds = seconds;
    tools.memory_mib = 512;
    tools
}

/// Run `script` on a small file: how it went, and what came back.
async fn script(tools: &Tools, script: &str) -> laravel::Result<(Ending, TempDir)> {
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("arrived");
    std::fs::write(&file, "Hello")?;
    let ending = tools::run_script(tools, script, &file, folder.path()).await?;
    Ok((ending, folder))
}

/// Do `task` with one of the test files.
async fn done(task: Task, file: &str) -> laravel::Result<(Ending, TempDir)> {
    let folder = tempfile::tempdir()?;
    let copy = folder.path().join("arrived");
    let from = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/files")
        .join(file);
    std::fs::copy(from, &copy)?;
    let ending = tools::run(&settings(60), task, &copy, folder.path()).await?;
    Ok((ending, folder))
}

fn part(folder: &TempDir, number: usize) -> Vec<u8> {
    std::fs::read(folder.path().join(number.to_string())).expect("the part")
}

#[laravel::test]
async fn a_tool_can_reach_nothing(_app: Application) -> laravel::Result<()> {
    if !tools_ready() {
        return Ok(());
    }
    // Each line says what was tried and whether it worked.
    let tried = r#"
        try() { what=$1; shift; if "$@" >/dev/null 2>&1; then echo "$what: yes"; else echo "$what: no"; fi; }
        {
            echo "networks: $(ls /sys/class/net | tr '\n' ' ')"
            echo "routes: $(tail -n +2 /proc/net/route | wc -l)"
            try "connect" timeout 5 bash -c 'echo > /dev/tcp/1.1.1.1/53'
            try "ask for a name" getent hosts example.com
            echo "who: $(id -u):$(id -g)"
            echo "rights: $(sed -n 's/^CapBnd:\t//p' /proc/self/status) $(sed -n 's/^NoNewPrivs:\t//p' /proc/self/status)"
            try "write to the system" touch /var/tmp/new
            try "write to the file" sh -c 'echo more >> /in/file'
            echo "the file: $(sed -n 's/^.* \/in\/file [^ ]* \(r[ow]\),.*/\1/p' /proc/mounts)"
            try "run its own program" sh -c 'cp /bin/true /tmp/true && /tmp/true'
            try "see the engine" ls /var/run/docker.sock
            try "read the file" grep -q Hello /in/file
        } > /tmp/out/1"#;
    // The programs that open files, and the one that reads text (W4.1).
    let mut reader = settings(30);
    reader.image = reader.reader_image.clone();
    assert_ne!(reader.image, settings(30).image);
    for tools in [settings(30), reader] {
        let (ending, folder) = script(&tools, tried).await?;
        assert_eq!(ending, Ending::Made(1), "{}", tools.image);
        assert_eq!(
            String::from_utf8(part(&folder, 1))?
                .lines()
                .collect::<Vec<_>>(),
            [
                "networks: lo ",
                "routes: 0",
                "connect: no",
                "ask for a name: no",
                "who: 65534:65534",
                "rights: 0000000000000000 1",
                "write to the system: no",
                "write to the file: no",
                "the file: ro",
                "run its own program: no",
                "see the engine: no",
                "read the file: yes",
            ],
            "{}",
            tools.image
        );
    }
    Ok(())
}

#[laravel::test]
async fn a_tool_that_hangs_is_stopped_at_the_limit(_app: Application) -> laravel::Result<()> {
    if !tools_ready() {
        return Ok(());
    }
    let started = Instant::now();
    // It ignores a polite request to end, and leaves another one behind.
    let hang = "trap '' TERM; (trap '' TERM; sleep 300) & sleep 300";
    let (ending, _) = script(&settings(2), hang).await?;
    assert_eq!(ending, Ending::TookTooLong);
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "stopped in time"
    );
    Ok(())
}

#[laravel::test]
async fn a_tool_that_takes_too_much_is_stopped(_app: Application) -> laravel::Result<()> {
    if !tools_ready() {
        return Ok(());
    }
    let mut small = settings(30);
    small.memory_mib = 64;
    // In its memory, and in the temporary folder that is part of it.
    let grow = "x=a; while :; do x=$x$x; done";
    let fill = "cat /dev/zero > /tmp/out/1";
    let bomb = "for i in $(seq 400); do sleep 5 & done; wait; echo all > /tmp/out/1";
    let endings = [
        script(&small, grow).await?.0,
        script(&small, fill).await?.0,
        script(&settings(30), bomb).await?.0,
    ];
    assert_eq!(endings[0], Ending::TooLarge);
    assert_ne!(endings[1], Ending::Made(1), "the folder has a limit");
    assert_eq!(endings[2], Ending::Unreadable, "it cannot start so many");
    Ok(())
}

#[laravel::test]
async fn what_a_tool_hands_back_is_not_trusted(_app: Application) -> laravel::Result<()> {
    if !tools_ready() {
        return Ok(());
    }
    // What it says while it works is no part of what it made.
    let (ending, folder) = script(&settings(30), "echo 5; echo Made > /tmp/out/x").await?;
    assert_eq!(ending, Ending::Made(1));
    assert_eq!(part(&folder, 1), b"Made\n");

    // A file that says it is larger than all it may hand back, though it
    // takes no room, and more parts than a file has pages.
    for made in [
        "truncate --size 2G /tmp/out/1",
        "for i in $(seq 1001); do : > /tmp/out/$i; done",
    ] {
        let (ending, _) = script(&settings(30), made).await?;
        assert_eq!(ending, Ending::TooLarge, "{made}");
    }
    let (ending, _) = script(&settings(30), "true").await?;
    assert_eq!(ending, Ending::Unreadable, "it made nothing");
    Ok(())
}

#[laravel::test]
async fn without_the_engine_or_the_image_the_file_waits(_app: Application) -> laravel::Result<()> {
    let mut none = settings(5);
    none.engine = "/nonexistent/docker".to_owned();
    assert!(script(&none, "true").await.is_err(), "no engine");
    if tools_ready() {
        let mut none = settings(5);
        none.image = "recordant-tools:nonexistent".to_owned();
        let error = script(&none, "true").await.expect_err("no image");
        assert!(
            error.to_string().contains("could not be started"),
            "{error}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn pages_of_a_pdf_become_pictures(_app: Application) -> laravel::Result<()> {
    if !tools_ready() {
        return Ok(());
    }
    let (ending, folder) = done(Task::CountPages, "unsigned.pdf").await?;
    assert_eq!(
        (ending, part(&folder, 1)),
        (Ending::Made(1), b"1\n".to_vec())
    );

    let pages = Task::PdfPages {
        first: 1,
        last: 5,
        width: 300,
    };
    let (ending, folder) = done(pages, "unsigned.pdf").await?;
    assert_eq!(ending, Ending::Made(1), "it has one page");
    let page = part(&folder, 1);
    assert!(page.starts_with(&[0xFF, 0xD8, 0xFF]), "a JPEG");

    let (ending, _) = done(pages, "formats/note.txt").await?;
    assert_eq!(ending, Ending::Unreadable);
    let (ending, _) = done(pages, "formats/locked.pdf").await?;
    assert_eq!(ending, Ending::NeedsPassword);
    Ok(())
}

#[laravel::test]
async fn office_files_become_pdfs(_app: Application) -> laravel::Result<()> {
    if !tools_ready() {
        return Ok(());
    }
    for (file, ending) in [
        ("letter.docx", "docx"),
        ("letter.doc", "doc"),
        ("letter.rtf", "rtf"),
        ("sheet.xlsx", "xlsx"),
        ("sheet.xls", "xls"),
        ("slide.pptx", "pptx"),
        ("slide.ppt", "ppt"),
    ] {
        let (made, folder) = done(Task::OfficeToPdf { ending }, &format!("formats/{file}")).await?;
        assert_eq!(made, Ending::Made(1), "{file}");
        assert!(part(&folder, 1).starts_with(b"%PDF-"), "{file}");
    }
    Ok(())
}

#[laravel::test]
async fn photos_become_small_pictures_without_their_place(
    _app: Application,
) -> laravel::Result<()> {
    if !tools_ready() {
        return Ok(());
    }
    let photo = Task::Photo { page: 0, size: 60 };
    for file in [
        "photo.jpg",
        "photo.png",
        "photo.webp",
        "photo.heic",
        "two-pages.tiff",
    ] {
        let (ending, folder) = done(photo, &format!("formats/{file}")).await?;
        assert_eq!(ending, Ending::Made(1), "{file}");
        assert!(part(&folder, 1).starts_with(&[0xFF, 0xD8, 0xFF]), "{file}");
    }

    // The second page of the TIFF is another picture, and there is no third.
    let (_, first) = done(photo, "formats/two-pages.tiff").await?;
    let second = Task::Photo { page: 1, size: 60 };
    let (_, second) = done(second, "formats/two-pages.tiff").await?;
    assert_ne!(part(&first, 1), part(&second, 1));
    let third = Task::Photo { page: 2, size: 60 };
    let (ending, _) = done(third, "formats/two-pages.tiff").await?;
    assert_eq!(ending, Ending::Unreadable);

    // Where it was taken stays in the Original alone.
    let has_place = |file: &[u8]| file.windows(9).any(|word| word == b"SampleCam");
    let original = std::fs::read("tests/files/formats/photo-with-place.jpg")?;
    assert!(has_place(&original), "the sample has one");
    let (_, folder) = done(photo, "formats/photo-with-place.jpg").await?;
    let made = part(&folder, 1);
    assert!(!has_place(&made) && !made.windows(4).any(|word| word == b"Exif"));
    Ok(())
}

#[laravel::test]
async fn a_drawing_becomes_a_picture_and_none_of_its_code(
    _app: Application,
) -> laravel::Result<()> {
    if !tools_ready() {
        return Ok(());
    }
    let (ending, folder) = done(Task::Drawing { width: 200 }, "formats/drawing.svg").await?;
    assert_eq!(ending, Ending::Made(1));
    let picture = part(&folder, 1);
    assert!(picture.starts_with(b"\x89PNG\r\n\x1A\n"), "a PNG");
    // 200 dots wide, and 100 high, as it was drawn.
    assert_eq!(picture[16..24], [0, 0, 0, 200, 0, 0, 0, 100]);
    for code in ["script", "alert", "example.com", "root:"] {
        assert!(
            !picture
                .windows(code.len())
                .any(|word| word == code.as_bytes()),
            "{code}"
        );
    }
    Ok(())
}
