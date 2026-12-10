use super::*;
use crate::Asset;
use crate::AssetKind;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use bytes::Bytes;
use image::{DynamicImage, GenericImageView, ImageFormat, RgbImage};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::PathBuf;

#[test]
fn accepts_increasing_source_page_indexes_and_rejects_non_increasing_indexes() {
    let source_indexes = vec![
        page_at(3, vec![block("text", [0.1, 0.1, 0.9, 0.9], Some("three"))]),
        page_at(5, vec![block("text", [0.1, 0.1, 0.9, 0.9], Some("five"))]),
    ];
    let built = build_all(source_indexes, true, true).unwrap();
    assert_eq!(built.middle_json["pdf_info"][0]["page_idx"], 3);
    assert_eq!(built.middle_json["pdf_info"][1]["page_idx"], 5);

    for indexes in [[3, 3], [5, 3]] {
        let pages = indexes
            .into_iter()
            .map(|index| page_at(index, vec![]))
            .collect();
        assert!(build_all(pages, true, true).is_err());
    }
}

#[test]
fn synthetic_crop_uses_point_coordinates_and_is_write_idempotent() {
    let visual = block("image", [0.25, 0.25, 0.75, 0.75], None);
    let duplicate = visual.clone();
    let built = build_all(
        vec![OfficialBuildPage {
            slice_page_idx: 0,
            page_size_points: [4.0, 4.0],
            render_scale: 2.0,
            rgb: RgbImage::from_fn(8, 8, |x, y| image::Rgb([x as u8, y as u8, 7])),
            snapshot: vec![visual, duplicate],
        }],
        true,
        true,
    )
    .unwrap();
    assert_eq!(built.assets.len(), 1);
    let asset = &built.assets[0];
    let seed = format!(
        "image/{:X}_0_1_1_3_3",
        md5::compute(RgbImage::from_fn(8, 8, |x, y| image::Rgb([x as u8, y as u8, 7])).as_raw())
    );
    assert_eq!(
        asset.relative_path,
        PathBuf::from(format!("images/{}.jpg", sha(seed.as_bytes())))
    );
    assert_eq!(asset.kind, AssetKind::Image);
    assert_eq!(asset.media_type, "image/jpeg");
    assert_eq!(asset.md5, format!("{:x}", md5::compute(&asset.data)));
    assert_eq!(
        image::load_from_memory(&asset.data).unwrap().dimensions(),
        (4, 4)
    );
}

#[test]
fn multiple_visual_crops_keep_deterministic_paths_for_every_kind() {
    let image = RgbImage::from_pixel(100, 100, image::Rgb([3, 4, 5]));
    let built = build_all(
        vec![OfficialBuildPage {
            snapshot: vec![
                block("image", [0.1, 0.1, 0.2, 0.2], None),
                block(
                    "table",
                    [0.3, 0.1, 0.4, 0.2],
                    Some("<table><tr><td>x</td></tr></table>"),
                ),
                block("chart", [0.5, 0.1, 0.6, 0.2], None),
                block("equation", [0.7, 0.1, 0.8, 0.2], Some("x")),
            ],
            rgb: image.clone(),
            ..page(Vec::new())
        }],
        true,
        true,
    )
    .unwrap();
    assert_eq!(
        built
            .assets
            .iter()
            .map(|asset| asset.relative_path.to_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "images/0ca5e31131400f1e4425edfec914535f4c2d3311a836541ba90edc2eca5dc596.jpg",
            "images/16e03126a13d642b4105251f738c6166f7816ff4ad04b351fadd3db96092ec9e.jpg",
            "images/32490c689287b942bd7b439c0aae5943d94461adc294fdc7f6c8b6616077369c.jpg",
            "images/670f4a507f6a391856b75f7ef99759233776301558d86e089fd8e6617864e3b3.jpg",
        ]
    );
    for (tag, bbox) in [
        ("image", [10, 10, 20, 20]),
        ("table", [30, 10, 40, 20]),
        ("chart", [50, 10, 60, 20]),
        ("interline_equation", [70, 10, 80, 20]),
    ] {
        let seed = format!(
            "{tag}/{:X}_0_{}_{}_{}_{}",
            md5::compute(image.as_raw()),
            bbox[0],
            bbox[1],
            bbox[2],
            bbox[3]
        );
        assert!(built.assets.iter().any(|asset| asset.relative_path
            == PathBuf::from(format!("images/{}.jpg", sha(seed.as_bytes())))));
    }
}

#[test]
fn merge_prev_is_page_local_and_orphan_footnotes_are_text() {
    let mut continuation = block("text", [0.1, 0.1, 0.9, 0.2], Some("continuation"));
    continuation.merge_prev = Some(true);
    let built = build_all(
        vec![
            page_at(
                0,
                vec![block("text", [0.1, 0.7, 0.9, 0.9], Some("previous"))],
            ),
            page_at(
                1,
                vec![
                    continuation,
                    block("footnote", [0.1, 0.3, 0.9, 0.4], Some("orphan footnote")),
                ],
            ),
        ],
        true,
        true,
    )
    .unwrap();
    assert_eq!(
        built.middle_json["pdf_info"][0]["para_blocks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        built.middle_json["pdf_info"][1]["para_blocks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        built.middle_json["pdf_info"][1]["para_blocks"][1]["type"],
        "text"
    );
}

#[test]
fn inline_table_images_are_strict_and_document_write_once() {
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(RgbImage::from_pixel(1, 1, image::Rgb([9, 8, 7])))
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    let uri = format!("data:image/png;base64,{}", STANDARD.encode(png.get_ref()));
    let html = format!("<table><img src=\"{uri}\"></table>");
    let mut assets = BTreeMap::new();
    let replaced = inline_images(&html, &mut assets, usize::MAX).unwrap();
    let basename = format!("{}.png", sha(uri.as_bytes()));
    assert_eq!(replaced, format!("<table><img src=\"{basename}\"></table>"));
    assert_eq!(assets.len(), 1);
    assert_eq!(assets.values().next().unwrap().kind, AssetKind::Image);
    assert_eq!(assets.values().next().unwrap().media_type, "image/png");
    assert_eq!(
        inline_images(&html, &mut assets, usize::MAX).unwrap(),
        replaced
    );
    let path = format!("images/{basename}");
    let mut collision = BTreeMap::new();
    collision.insert(
        path.clone(),
        Asset {
            kind: AssetKind::Image,
            relative_path: PathBuf::from(path),
            media_type: "image/png".into(),
            md5: "different".into(),
            data: Bytes::from_static(b"different"),
        },
    );
    assert!(inline_images(&html, &mut collision, usize::MAX).is_err());
    let garbage = "data:image/png;base64,%%%";
    let garbage_name = format!("{}.png", sha(garbage.as_bytes()));
    assert_eq!(
        inline_images(
            &format!("{html}<img src=\"{garbage}\">"),
            &mut assets,
            usize::MAX
        )
        .unwrap(),
        format!("{replaced}<img src=\"{garbage_name}\">")
    );
    assert!(assets.values().any(|asset| asset.data.is_empty()));
    let svg = "data:image/svg;base64,AAAA";
    assert_eq!(
        inline_images(&format!("<img src=\"{svg}\">"), &mut assets, usize::MAX).unwrap(),
        format!("<img src=\"{}.svg\">", sha(svg.as_bytes()))
    );
    let mismatched = "<img src=\"data:image/jpeg;base64,cG5nLWJ5dGVz\">";
    assert!(inline_images(mismatched, &mut BTreeMap::new(), usize::MAX).is_ok());
    let ordinary = "<p>Data: 42</p><img data-src=\"data:image/png;base64,%%%\" notsrc=\"data:image/png;base64,%%%\">";
    assert_eq!(
        inline_images(ordinary, &mut BTreeMap::new(), usize::MAX).unwrap(),
        format!("<p>Data: 42</p><img data-src=\"{garbage_name}\" notsrc=\"{garbage_name}\">")
    );
    let mut atomic = BTreeMap::new();
    assert!(
        inline_images(
            &format!("<img src=\"{uri}\"><img src=\"data:image/png;base64,%%%\">"),
            &mut atomic,
            usize::MAX
        )
        .is_ok()
    );
    assert_eq!(atomic.len(), 2);
}
