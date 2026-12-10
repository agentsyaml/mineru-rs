use super::generate::{generate_selected_inner, generate_until};
use super::objects::resolve_object;
use crate::{
    Asset, BlockKind, ContentBlock, Error, Limits, NormalizedBbox, PageResult, Result, pdf,
};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use serde_json::Map;
use std::collections::HashSet;

mod local;
mod phase1;
mod phase1_render;
mod selected;

fn generate(
    source: &[u8],
    pages: &[PageResult],
    stem: &str,
    limits: &Limits,
    remaining: usize,
) -> Result<Asset> {
    generate_until(
        source,
        pages,
        stem,
        limits,
        remaining,
        std::time::Instant::now() + std::time::Duration::from_secs(60),
    )
}

fn source(rotation: i64, user_unit: Option<f32>) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let page = doc.new_object_id();
    let mut resources = dictionary! {
        "ExtGState" => dictionary! { "MinerUPreviewAlpha" => dictionary! {} },
        "Font" => dictionary! { "MinerUPreviewHelvetica" => dictionary! {} },
    };
    resources.set("ProcSet", vec![Object::Name(b"PDF".to_vec())]);
    let mut page_dict = dictionary! {
        "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()],
        "CropBox" => vec![10.into(), 20.into(), 110.into(), 220.into()], "Rotate" => rotation,
        "Resources" => resources,
    };
    if let Some(unit) = user_unit {
        page_dict.set("UserUnit", unit);
    }
    doc.objects.insert(page, page_dict.into());
    doc.objects.insert(
        pages,
        dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

fn two_page_source() -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let first = doc.new_object_id();
    let second = doc.new_object_id();
    for (id, marker) in [
        (first, b"SELECTED".as_slice()),
        (second, b"UNSELECTED".as_slice()),
    ] {
        let contents = doc.add_object(Stream::new(Dictionary::new(), marker.to_vec()));
        doc.objects.insert(
            id,
            dictionary! {
                "Type" => "Page", "Parent" => pages,
                "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()],
                "Contents" => contents,
            }
            .into(),
        );
    }
    doc.objects.insert(
            pages,
            dictionary! { "Type" => "Pages", "Kids" => vec![first.into(), second.into()], "Count" => 2 }.into(),
        );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

#[derive(Clone, Copy)]
enum ProofGroup {
    None,
    Direct,
    IndirectColorSpace,
}

fn hayro_write_source(
    rotations: &[i64],
    group: ProofGroup,
    user_unit: Option<(f32, bool)>,
) -> Vec<u8> {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let page_ids = rotations
        .iter()
        .map(|_| doc.new_object_id())
        .collect::<Vec<_>>();
    let resources = dictionary! {
        "Font" => dictionary! {
            "F1" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
        },
        "ExtGState" => dictionary! {
            "SourceVectorGS" => dictionary! { "Type" => "ExtGState", "LW" => 2 },
        },
    };
    let markers = [
        "PAGE_ZERO_TEXT",
        "PAGE_ONE_TEXT",
        "PAGE_OMITTED_TEXT",
        "PAGE_THREE_TEXT",
    ];
    if matches!(group, ProofGroup::IndirectColorSpace) {
        doc.objects
            .insert((90, 0), Object::Name(b"DeviceGray".to_vec()));
    }
    for (index, (&id, &rotation)) in page_ids.iter().zip(rotations).enumerate() {
        let marker = markers[index];
        let content = format!(
            "BT /F1 12 Tf 25 50 Td ({marker}) Tj ET\n/SourceVectorGS gs 30 70 m 120 70 l 120 140 l h S\n"
        );
        let contents = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        let mut page = dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => contents, "Rotate" => rotation,
        };
        match group {
            ProofGroup::None => {}
            ProofGroup::Direct => page.set(
                "Group",
                dictionary! {
                    "Type" => "Group", "S" => "Transparency", "CS" => "DeviceCMYK",
                    "I" => false, "K" => true,
                },
            ),
            ProofGroup::IndirectColorSpace => page.set(
                "Group",
                dictionary! {
                    "Type" => "Group", "S" => "Transparency", "CS" => (90, 0),
                    "I" => true, "K" => false,
                },
            ),
        }
        doc.objects.insert(id, page.into());
    }
    let mut pages_dict = dictionary! {
        "Type" => "Pages", "Kids" => page_ids.iter().copied().map(Object::from).collect::<Vec<_>>(),
        "Count" => page_ids.len() as i64,
        "MediaBox" => vec![5.into(), 10.into(), 205.into(), 310.into()],
        "CropBox" => vec![15.into(), 20.into(), 195.into(), 290.into()],
        "Resources" => resources,
    };
    if let Some((unit, indirect)) = user_unit {
        if indirect {
            let unit = doc.add_object(unit);
            pages_dict.set("UserUnit", unit);
        } else {
            pages_dict.set("UserUnit", unit);
        }
    }
    doc.objects.insert(pages, pages_dict.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

struct SelectedPageProof {
    extracted_pdf: Vec<u8>,
    selected_document: Document,
    asset: Asset,
}

fn validate_indirect_reference_closure(bytes: &[u8]) -> std::result::Result<(), String> {
    fn walk(
        doc: &Document,
        object: &Object,
        path: &str,
        visited: &mut HashSet<lopdf::ObjectId>,
    ) -> std::result::Result<(), String> {
        match object {
            Object::Reference(id) => {
                let referenced = doc.objects.get(id).ok_or_else(|| {
                    format!("{path}: dangling indirect reference {} {} R", id.0, id.1)
                })?;
                if visited.insert(*id) {
                    walk(doc, referenced, path, visited)?;
                }
            }
            Object::Array(values) => {
                for (index, value) in values.iter().enumerate() {
                    walk(doc, value, &format!("{path}[{index}]"), visited)?;
                }
            }
            Object::Dictionary(dict) => {
                for (key, value) in dict.iter() {
                    walk(
                        doc,
                        value,
                        &format!("{path}/{}", String::from_utf8_lossy(key)),
                        visited,
                    )?;
                }
            }
            Object::Stream(stream) => {
                for (key, value) in stream.dict.iter() {
                    walk(
                        doc,
                        value,
                        &format!("{path}/{}", String::from_utf8_lossy(key)),
                        visited,
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    let doc = Document::load_mem(bytes).map_err(|error| error.to_string())?;
    walk(
        &doc,
        &Object::Dictionary(doc.trailer.clone()),
        "",
        &mut HashSet::new(),
    )
}

fn selected_page_preview(
    document: &pdf::ParsedPdf,
    page_indices: &[usize],
    overlay_pages: Option<&[PageResult]>,
) -> Result<SelectedPageProof> {
    if overlay_pages.is_some_and(|pages| pages.len() != page_indices.len()) {
        return Err(Error::InvalidInput(
            "preview page/result count mismatch".into(),
        ));
    }
    let selected = pdf::extract_selected_pages_for_preview(document, page_indices)?;
    let extracted_pdf = selected.bytes.clone();

    validate_indirect_reference_closure(&extracted_pdf)
        .map_err(|error| Error::Pdf(format!("invalid extracted PDF xref: {error}")))?;
    let asset = generate_selected_inner(
        selected,
        overlay_pages,
        "phase1",
        &Limits::default(),
        usize::MAX,
        std::time::Instant::now() + std::time::Duration::from_secs(30),
    )?;
    validate_indirect_reference_closure(&asset.data)
        .map_err(|error| Error::Pdf(format!("invalid final PDF xref: {error}")))?;
    let selected_document = Document::load_mem(&asset.data)
        .map_err(|error| Error::Pdf(format!("cannot parse selected PDF: {error}")))?;
    Ok(SelectedPageProof {
        extracted_pdf,
        selected_document,
        asset,
    })
}

fn inherited_indirect_source() -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let page = doc.new_object_id();
    let media = doc.add_object(vec![0.into(), 0.into(), 200.into(), 300.into()]);
    let crop = doc.add_object(vec![10.into(), 20.into(), 110.into(), 220.into()]);
    let rotate = doc.add_object(90i64);
    let unit = doc.add_object(1.0f32);
    let source = doc.add_object(Stream::new(Dictionary::new(), b"q\nQ\n".to_vec()));
    let contents = doc.add_object(vec![source.into()]);
    doc.objects.insert(
        page,
        dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => contents }.into(),
    );
    doc.objects.insert(
        pages,
        dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            "MediaBox" => media, "CropBox" => crop, "Rotate" => rotate, "UserUnit" => unit,
        }
        .into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

fn ancestor_contents_source() -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let page = doc.new_object_id();
    let contents = doc.add_object(Stream::new(Dictionary::new(), b"ANCESTOR".to_vec()));
    doc.objects.insert(
        page,
        dictionary! { "Type" => "Page", "Parent" => pages }.into(),
    );
    doc.objects.insert(
        pages,
        dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()], "Contents" => contents,
        }
        .into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

fn page() -> PageResult {
    PageResult {
        page_index: 0,
        page_size: [100.0, 200.0],
        blocks: vec![ContentBlock {
            kind: BlockKind::new(BlockKind::TEXT),
            bbox: NormalizedBbox::new(0.0, 0.0, 0.5, 0.5).unwrap(),
            angle: None,
            content: None,
            merge_previous: false,
            metadata: Map::new(),
        }],
    }
}

fn parsed_pdf(bytes: Vec<u8>) -> std::sync::Arc<pdf::ParsedPdf> {
    pdf::parse_document(bytes, &Limits::default()).unwrap()
}

fn rendered_page(document: &pdf::ParsedPdf, index: usize) -> ([f32; 2], Vec<u8>) {
    let page = pdf::render_page(document, index, &Limits::default()).unwrap();
    (page.size, page.image.as_raw().clone())
}

fn first_page_stream(doc: &Document, page_number: u32) -> Vec<u8> {
    let id = *doc.get_pages().get(&page_number).unwrap();
    let page = doc.get_object(id).unwrap().as_dict().unwrap();
    let contents = page.get(b"Contents").unwrap();
    let stream = match contents {
        Object::Array(streams) => resolve_object(doc, &streams[0]).unwrap(),
        stream => resolve_object(doc, stream).unwrap(),
    };
    stream.as_stream().unwrap().decompressed_content().unwrap()
}
