use super::*;

#[test]
fn labels_are_exact() {
    let documents = vec![
        InputDocument {
            path: PathBuf::from("a"),
            suffix: "png".into(),
            stem: "one".into(),
            effective_pages: 1,
            order: 0,
        },
        InputDocument {
            path: PathBuf::from("b"),
            suffix: "png".into(),
            stem: "two".into(),
            effective_pages: 1,
            order: 1,
        },
    ];
    assert_eq!(
        task_label(&crate::mineru_api::PlannedTask {
            index: 4,
            documents,
            total_pages: 2
        }),
        "task#4 [one, two]"
    );
}
