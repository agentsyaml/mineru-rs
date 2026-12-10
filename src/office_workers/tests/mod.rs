use super::probe::{MARKDOWN_FAKE_MARKER, OUTPUT_CAP, STDERR_CAP};
use super::{OfficeConvertError, OfficeWorkers};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use std::{
    io::{Read, Write},
    sync::{Arc, Barrier},
    time::Duration,
};

mod conversion;
mod lifecycle;

fn tiny_pdf() -> Vec<u8> {
    let mut document = Document::with_version("1.4");
    let pages = document.new_object_id();
    let page = document.new_object_id();
    let font = document.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    let resources = document.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
    let contents = document.add_object(Stream::new(
        Dictionary::new(),
        b"BT /F1 12 Tf 20 40 Td (office) Tj ET".to_vec(),
    ));
    document.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! {"Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1},
        ),
    );
    document.objects.insert(page, Object::Dictionary(dictionary! {"Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()], "Resources" => resources, "Contents" => contents}));
    let root = document.new_object_id();
    document.objects.insert(
        root,
        Object::Dictionary(dictionary! {"Type" => "Catalog", "Pages" => pages}),
    );
    document.trailer.set("Root", root);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}

// This is invoked by the current test executable via with_test_executable.
#[test]
fn fake_child() {
    if std::env::var_os("MINERU_OFFICE_FAKE_CHILD").is_none() {
        return;
    }
    let mode = std::env::var("MINERU_OFFICE_FAKE_MODE").unwrap_or_default();
    match mode.as_str() {
        "abort_activity" => {
            let barrier = Arc::new(Barrier::new(4));
            let stdin_barrier = barrier.clone();
            let _in = std::thread::spawn(move || {
                let mut byte = [0];
                assert_eq!(std::io::stdin().read(&mut byte).unwrap(), 1);
                stdin_barrier.wait();
                loop {
                    let _ = std::io::stdin().read(&mut [0; 8192]);
                }
            });
            let out_barrier = barrier.clone();
            let _out = std::thread::spawn(move || {
                std::io::stdout().write_all(b"activity\n").unwrap();
                std::io::stdout().flush().unwrap();
                out_barrier.wait();
                loop {
                    let _ = std::io::stdout().write_all(b"activity\n");
                    let _ = std::io::stdout().flush();
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            let err_barrier = barrier.clone();
            let _err = std::thread::spawn(move || {
                std::io::stderr().write_all(b"activity\n").unwrap();
                std::io::stderr().flush().unwrap();
                err_barrier.wait();
                loop {
                    let _ = std::io::stderr().write_all(b"activity\n");
                    let _ = std::io::stderr().flush();
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            barrier.wait();
            if let Some(path) = std::env::var_os("MINERU_OFFICE_FAKE_READY") {
                std::fs::write(path, b"ready").unwrap();
            }
            loop {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        "unicode_invalid_stderr" => {
            for _ in 0..(STDERR_CAP * 2) {
                let _ = std::io::stderr().write_all("€".as_bytes());
            }
            let _ = std::io::stderr().write_all(&[0xff, 0, 0x80]);
            std::process::exit(7);
        }
        "signature_only" => {
            let _ = std::io::stdout().write_all(b"%PDF-1.4\nok");
            std::process::exit(0);
        }
        "ok_markdown" => {
            let mut out = MARKDOWN_FAKE_MARKER.to_vec();
            out.extend_from_slice(b"hello markdown \xe4\xb8\xad\xe6\x96\x87");
            let _ = std::io::stdout().write_all(&out);
            std::process::exit(0);
        }
        "invalid_text" => {
            let mut out = MARKDOWN_FAKE_MARKER.to_vec();
            out.extend_from_slice(&[0xff, 0xfe, 0x80, 0x00]);
            let _ = std::io::stdout().write_all(&out);
            std::process::exit(0);
        }
        "empty_markdown" => {
            let _ = std::io::stdout().write_all(MARKDOWN_FAKE_MARKER);
            std::process::exit(0);
        }
        "hang" => {
            eprintln!("entered");
            std::thread::sleep(Duration::from_secs(30));
        }
        #[cfg(unix)]
        "group_hang" => {
            let grandchild = std::process::Command::new("sleep")
                .arg("30")
                .spawn()
                .unwrap();
            if let Some(path) = std::env::var_os("MINERU_OFFICE_FAKE_READY") {
                std::fs::write(path, grandchild.id().to_string()).unwrap();
            }
            loop {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        "pipe_failure" | "reap_timeout" | "reap_wait_error" => {
            std::thread::sleep(Duration::from_secs(30));
        }
        "child_exit_pipe_hang" | "normal_completion_delayed_pipe" => {
            let _ = std::io::stdout().write_all(&tiny_pdf());
            std::process::exit(0);
        }
        "crash" => {
            eprintln!("bad\x00diagnostic {}", "x".repeat(STDERR_CAP * 2));
            std::process::exit(7);
        }
        "child_failure_stderr_hang" => {
            eprintln!("bad diagnostic held by reader");
            std::process::exit(7);
        }
        "largeout" => {
            let _ = std::io::stdout().write_all(&vec![b'x'; OUTPUT_CAP + 1]);
            std::thread::sleep(Duration::from_secs(30));
        }
        "errlarge" => {
            let _ = std::io::stderr().write_all(&vec![b'e'; STDERR_CAP * 4]);
            let _ = std::io::stdout().write_all(&tiny_pdf());
            std::process::exit(0);
        }
        "warning" => {
            eprint!("Bearer secret https://example.test/a\nwarning\t\0");
            let _ = std::io::stdout().write_all(&tiny_pdf());
            std::process::exit(0);
        }
        _ => {
            let mut input = Vec::new();
            let _ = std::io::stdin().read_to_end(&mut input);
            eprintln!("simultaneous stderr");
            let _ = std::io::stdout().write_all(&tiny_pdf());
            std::process::exit(0);
        }
    }
}

fn workers() -> OfficeWorkers {
    OfficeWorkers::with_test_executable(std::env::current_exe().unwrap())
}
async fn convert(w: &OfficeWorkers, mode: &'static str) -> Result<Vec<u8>, OfficeConvertError> {
    w.convert(mode, b"input".to_vec(), Duration::from_secs(5))
        .await
}
