use super::*;

pub(crate) fn compact_pdf(
    input: &FsPath,
    output: &FsPath,
    start: u64,
    end: u64,
    cap: usize,
    deadline: Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    struct Capped(std::fs::File, usize, usize, Instant);
    impl Write for Capped {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            check_deadline(self.3)?;
            let next = self
                .1
                .checked_add(data.len())
                .ok_or_else(|| std::io::Error::other("PDF exceeds size limit"))?;
            if next > self.2 {
                return Err(std::io::Error::other("PDF exceeds size limit"));
            }
            let n = self.0.write(data)?;
            self.1 += n;
            check_deadline(self.3)?;
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            check_deadline(self.3)?;
            self.0.flush()?;
            check_deadline(self.3)
        }
    }
    let partial = output.with_extension("pdf.partial");
    let mut renamed = false;
    let mut work = || -> Result<(), Box<dyn std::error::Error>> {
        check_deadline(deadline)?;
        let input = std::fs::File::open(input)?;
        let metadata = input.metadata()?;
        if !metadata.is_file() {
            return Err("input is not a regular file".into());
        }
        if metadata.len() > u64::try_from(cap)? {
            return Err("PDF exceeds size limit".into());
        }
        let mut bytes = Vec::with_capacity(usize::try_from(metadata.len())?);
        input
            .take(u64::try_from(cap)?.saturating_add(1))
            .read_to_end(&mut bytes)?;
        if bytes.len() > cap {
            return Err("PDF exceeds size limit".into());
        }
        let mut doc = crate::pdf_load::load_bounded(&bytes, cap)?;
        drop(bytes);
        check_deadline(deadline)?;
        if doc.is_encrypted() {
            return Err("encrypted PDF".into());
        };
        let pages = doc.get_pages();
        if pages.is_empty() {
            return Err("empty PDF".into());
        };
        let start = usize::try_from(start)?;
        if start >= pages.len() {
            return Err("page range".into());
        };
        let end = selected_end(end, pages.len() - 1);
        if end < start {
            return Err("page range".into());
        };
        let remove: Vec<u32> = pages
            .keys()
            .copied()
            .enumerate()
            .filter_map(|(i, p)| (i < start || i > end).then_some(p))
            .collect();
        // lopdf's page deletion rebuilds the tree; preserve inherited rendering inputs on leaves.
        for page in pages.values().copied() {
            check_deadline(deadline)?;
            for key in [b"Resources".as_slice(), b"MediaBox", b"CropBox", b"Rotate"] {
                if let Some(value) = inherited_page_value(&doc, page, key)? {
                    doc.get_object_mut(page)?.as_dict_mut()?.set(key, value);
                }
                check_deadline(deadline)?;
            }
        }
        check_deadline(deadline)?;
        doc.delete_pages(&remove);
        check_deadline(deadline)?;
        check_deadline(deadline)?;
        doc.prune_objects();
        check_deadline(deadline)?;
        check_deadline(deadline)?;
        doc.renumber_objects();
        check_deadline(deadline)?;
        let mut writer = Capped(std::fs::File::create(&partial)?, 0, cap, deadline);
        check_deadline(deadline)?;
        doc.save_to(&mut writer)?;
        drop(doc);
        check_deadline(deadline)?;
        check_deadline(deadline)?;
        writer.flush()?;
        check_deadline(deadline)?;
        check_deadline(deadline)?;
        writer.0.sync_all()?;
        check_deadline(deadline)?;
        check_deadline(deadline)?;
        let check_bytes = std::fs::read(&partial)?;
        let check = crate::pdf_load::load_bounded(&check_bytes, cap)?;
        drop(check_bytes);
        check_deadline(deadline)?;
        if check.get_pages().len() != end - start + 1 {
            return Err("PDF selection validation".into());
        };
        check_deadline(deadline)?;
        std::fs::rename(&partial, output)?;
        renamed = true;
        check_deadline(deadline)?;
        Ok(())
    };
    let result = work();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
        if renamed {
            let _ = std::fs::remove_file(output);
        }
    }
    result
}
pub(crate) fn selected_end(end: u64, last: usize) -> usize {
    if end == 99_999 {
        last
    } else {
        usize::try_from(end).unwrap_or(usize::MAX).min(last)
    }
}
pub(crate) fn inherited_page_value(
    doc: &lopdf::Document,
    page: lopdf::ObjectId,
    key: &[u8],
) -> Result<Option<lopdf::Object>, Box<dyn std::error::Error>> {
    let mut current = page;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current) {
            return Err("cyclic PDF parent reference".into());
        }
        let dict = match doc.get_object(current).and_then(lopdf::Object::as_dict) {
            Ok(dict) => dict,
            Err(_) => return Ok(None),
        };
        if let Ok(value) = dict.get(key) {
            return Ok(Some(value.clone()));
        }
        current = match dict.get(b"Parent").and_then(lopdf::Object::as_reference) {
            Ok(parent) => parent,
            Err(_) => return Ok(None),
        };
    }
}
