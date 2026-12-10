use image::{DynamicImage, ImageBuffer, ImageFormat, Rgba};
use std::process::{Command, Output};

pub(crate) fn mineru() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mineru"));
    command.env("MINERU_VL_MODEL_NAME", "mock");
    for name in [
        "MINERU_VL_SERVER",
        "MINERU_VL_API_KEY",
        "MINERU_MODEL_STACK",
        "MINERU_OFFICIAL_WORKER_MODE",
        "MINERU_OFFICIAL_PYTHON",
        "MINERU_MODEL_BASE_DIR",
        "MINERU_CONFIG",
        "MINERU_VLM_END_TOKEN",
        "MINERU_VLM_TEXT_BEFORE_IMAGE",
        "MINERU_VLM_ALLOW_TRUNCATED_CONTENT",
        "MINERU_VLM_ALLOW_REMOTE_IMAGES",
        "MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES",
        "MINERU_OFFICE_INPUT_BYTES",
        "MINERU_OFFICE_OUTPUT_BYTES",
        "MINERU_OFFICE_STDERR_BYTES",
        "MINERU_OFFICE_WALL_SECONDS",
        "MINERU_OFFICE_CPU_SECONDS",
        "MINERU_OFFICE_NOFILE",
        "MINERU_OFFICE_ADDRESS_SPACE_BYTES",
        "MINERU_OFFICE_ACTIVE_PROCESS_LIMIT",
        "MINERU_OFFICE_PROCESS_MEMORY_BYTES",
        "MINERU_OFFICE_JOB_MEMORY_BYTES",
        "MINERU_OFFICE_PROCESS_TIME_SECONDS",
        "MINERU_OFFICE_JOB_TIME_SECONDS",
    ] {
        command.env_remove(name);
    }
    command.env_remove("MINERU_LOG_LEVEL");
    command.env_remove("MINERU_PROCESSING_WINDOW_SIZE");
    command.env_remove("MINERU_API_MAX_CONCURRENT_REQUESTS");
    command.env_remove("MINERU_TASK_RESULT_TIMEOUT_SECONDS");
    command.env_remove("MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS");
    command.env_remove("MINERU_PDF_RENDER_THREADS");
    command.env_remove("MINERU_PDF_RENDER_TIMEOUT");
    command.env_remove("MINERU_FORMULA_ENABLE");
    command.env_remove("MINERU_TABLE_ENABLE");
    command.env_remove("MINERU_IMAGE_ANALYSIS_ENABLE");
    command.env_remove("MINERU_OFFICIAL_PAGE_CONCURRENCY");
    command.env_remove("MINERU_BATCH_SIZE");
    command.env_remove("MINERU_VLM_HTTP_CONCURRENCY");
    command.env_remove("MINERU_VLM_HTTP_TIMEOUT");
    command.env_remove("MINERU_VLM_CONNECT_TIMEOUT");
    command.env_remove("MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS");
    command.env_remove("MINERU_VLM_HTTP_KEEPALIVE_EXPIRY");
    command.env_remove("MINERU_VLM_HTTP_MAX_RETRIES");
    command.env_remove("MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR");
    command.env_remove("MINERU_VLM_MAX_IMAGE_BYTES");
    command.env_remove("MINERU_VLM_MAX_DECODED_PIXELS");
    command.env_remove("MINERU_VLM_MAX_IMAGES_PER_REQUEST");
    command.env_remove("MINERU_VLM_MAX_REDIRECTS");
    command.env_remove("MINERU_VLM_HTTP_MAX_RESPONSE_BYTES");
    command.env_remove("MINERU_VLM_TEMPERATURE_RETRY");
    command.env_remove("MINERU_VL_DEBUG_ENABLE");
    command.env_remove("MINERU_OFFICE_FAKE_CHILD");
    command.env_remove("MINERU_OFFICE_FAKE_MODE");
    command.env_remove("MINERU_OFFICE_FAKE_READY");
    command
}

#[cfg(feature = "legacy-office")]
pub(crate) fn bundled_office_helper() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_mineru-office-convert"))
}
/// Strip the `[+HH:MM:SS] ` run-elapsed stamp that the CLI plain renderer
/// prepends, so e2e snapshots stay exact without pinning wall-clock timing.
pub(crate) fn unstamped(stderr: &[u8]) -> Vec<String> {
    std::str::from_utf8(stderr)
        .unwrap()
        .lines()
        .map(|line| {
            line.strip_prefix("[+")
                .and_then(|rest| rest.split_once("] "))
                .map(|(_, body)| body.to_owned())
                .unwrap_or_else(|| line.to_owned())
        })
        .collect()
}
pub(crate) async fn command(mut command: Command) -> Output {
    tokio::task::spawn_blocking(move || command.output().unwrap())
        .await
        .unwrap()
}
pub(crate) fn input(dir: &tempfile::TempDir) -> std::path::PathBuf {
    let path = dir.path().join("document.pdf");
    std::fs::copy("tests/fixtures/pdf/minimal.pdf", &path).unwrap();
    path
}

pub(crate) fn multipage_pdf(path: &std::path::Path, page_count: usize) {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut pdf = Document::with_version("1.5");
    let pages = pdf.new_object_id();
    let page_ids: Vec<_> = (0..page_count).map(|_| pdf.new_object_id()).collect();
    for id in &page_ids {
        let contents = pdf.add_object(Stream::new(
            dictionary! {},
            b"BT /F1 12 Tf 72 720 Td (x) Tj ET".to_vec(),
        ));
        pdf.objects.insert(*id, Object::Dictionary(dictionary! {
            "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()], "Contents" => contents,
        }));
    }
    pdf.objects.insert(pages, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => page_ids.iter().copied().map(Object::Reference).collect::<Vec<_>>(), "Count" => page_count as i64 }));
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", catalog);
    pdf.compress();
    pdf.save(path).unwrap();
}

#[cfg(feature = "legacy-office")]
pub(crate) fn native_text_pdf(path: &std::path::Path) {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut pdf = Document::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let contents = pdf.add_object(Stream::new(
        dictionary! {},
        b"BT /F1 12 Tf 72 720 Td (Native PDF text contains enough clean words for the conservative native assessment.) Tj 0 -20 Td (second line keeps the document readable and long enough for sparse extraction checks.) Tj 0 -20 Td (third line confirms ordinary text operators and stable extraction.) Tj ET".to_vec(),
    ));
    let page = pdf.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } }, "Contents" => contents,
    });
    pdf.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
        }),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}

#[cfg(feature = "legacy-office")]
pub(crate) fn low_quality_text_pdf(path: &std::path::Path) {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut pdf = Document::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let contents = pdf.add_object(Stream::new(
        dictionary! {},
        b"BT /F1 12 Tf 72 720 Td (x) Tj 0 -20 Td (x) Tj 0 -20 Td (x) Tj ET".to_vec(),
    ));
    let page = pdf.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } }, "Contents" => contents,
    });
    pdf.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
        }),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}

#[cfg(feature = "legacy-office")]
pub(crate) fn mixed_text_image_pdf(path: &std::path::Path, image_page: usize) {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut pdf = Document::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let image = pdf.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 100, "Height" => 100,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
        },
        [220, 40, 40].repeat(100 * 100),
    ));
    let mut page_ids = Vec::new();
    for index in 0..10 {
        let contents = if index == image_page {
            "q 612 0 0 792 0 0 cm /Im1 Do Q".to_owned()
        } else {
            format!(
                "BT /F1 12 Tf 72 720 Td (Page {index} contains enough native text for conservative checks.) Tj 0 -20 Td (Second line keeps its text layer reliable for assessment.) Tj 0 -20 Td (Third line is ordinary text.) Tj ET"
            )
        };
        let contents = pdf.add_object(Stream::new(dictionary! {}, contents.into_bytes()));
        let resources = if index == image_page {
            dictionary! {
                "Font" => dictionary! { "F1" => font },
                "XObject" => dictionary! { "Im1" => image },
            }
        } else {
            dictionary! { "Font" => dictionary! { "F1" => font } }
        };
        page_ids.push(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => resources, "Contents" => contents,
        }));
    }
    pdf.objects.insert(pages, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Kids" => page_ids.into_iter().map(Object::Reference).collect::<Vec<_>>(), "Count" => 10,
    }));
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
pub(crate) fn encoded_image(format: ImageFormat) -> Vec<u8> {
    let mut out = Vec::new();
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(2, 2, Rgba([1, 2, 3, 255])))
        .write_to(&mut std::io::Cursor::new(&mut out), format)
        .unwrap();
    out
}
