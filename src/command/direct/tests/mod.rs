use super::*;

use super::input::Snapshot;
use std::collections::HashMap;
use std::ffi::OsString;

mod batch;
mod callbacks;
mod filesystem;
mod official;
mod resolution;
mod snapshot;

fn snapshot_pdf(path: &Path, cap: usize, max: u64) -> Result<Snapshot, DirectError> {
    snapshot(path, cap, max)
}

fn test_options() -> DirectOptions {
    DirectOptions {
        input: PathBuf::new(),
        output: PathBuf::new(),
        local_backend: false,
        base_url: None,
        server_option_label: "--url",
        model: None,
        api_key: None,
        official_hybrid: false,
        official_worker_mode: None,
        tier: None,
        effort: "medium".into(),
        method: "auto".into(),
        model_stack: "auto".into(),
        model_stack_explicit: false,
        official_python: None,
        official_model_dir: None,
        official_config: None,
        page_start: None,
        page_end: None,
        no_formula: None,
        no_table: None,
        no_image_analysis: None,
        document_limits: crate::DocumentLimitPolicy::defaults(),
    }
}

fn pdf_with_pages(count: usize) -> Vec<u8> {
    use lopdf::{Document, Object, dictionary};

    let mut document = Document::with_version("1.5");
    let pages = document.new_object_id();
    let page_ids: Vec<_> = (0..count)
        .map(|_| {
            let page = document.new_object_id();
            document.objects.insert(
                page,
                Object::Dictionary(dictionary! {
                    "Type" => "Page",
                    "Parent" => pages,
                    "MediaBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
                }),
            );
            page
        })
        .collect();
    document.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids.iter().copied().map(Object::Reference).collect::<Vec<_>>(),
            "Count" => count as i64,
        }),
    );
    let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    document.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}
