use super::*;

pub(crate) fn zip_result_capped(
    task_root: &FsPath,
    stem: &str,
    kind: DocumentKind,
    origin: &FsPath,
    destination: &FsPath,
    selectors: &Selectors,
    _route: &OfficialPdfOptions,
    cap: u64,
    deadline: Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let temporary = destination.with_extension("zip.partial");
    let mut renamed = false;
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        check_deadline(deadline)?;
        let mut zip = zip::ZipWriter::new(CappedFile::new(&temporary, cap, deadline)?);
        for Artifact {
            name,
            file,
            image_source,
            len,
        } in package_files(task_root, stem, kind, selectors, deadline)?
        {
            check_deadline(deadline)?;
            zip.start_file(
                format!("{stem}/{}/{name}", artifact_target(kind)),
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated),
            )?;
            check_deadline(deadline)?;
            let mut file = match (file, image_source) {
                (Some(file), None) => file,
                (None, Some((dir, name))) => open_regular(&dir, &name)?,
                _ => return Err("invalid artifact source".into()),
            };
            copy_snapshot(&mut file, len, &mut zip, deadline)?;
            check_deadline(deadline)?;
        }
        if selectors.origin {
            check_deadline(deadline)?;
            let mut source = open_origin(task_root, origin)?;
            let len = source.metadata()?.len();
            zip.start_file(
                format!(
                    "{stem}/{}/{stem}_origin.{}",
                    artifact_target(kind),
                    kind.suffix()
                ),
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated),
            )?;
            copy_snapshot(&mut source, len, &mut zip, deadline)?;
            check_deadline(deadline)?;
        }
        check_deadline(deadline)?;
        zip.finish()?.finish()?;
        check_deadline(deadline)?;
        check_deadline(deadline)?;
        std::fs::rename(&temporary, destination)?;
        renamed = true;
        check_deadline(deadline)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
        if renamed {
            let _ = std::fs::remove_file(destination);
        }
    }
    result
}
#[cfg(test)]
pub(crate) fn zip_result(
    task_root: &FsPath,
    stem: &str,
    kind: DocumentKind,
    origin: &FsPath,
    destination: &FsPath,
    selectors: &Selectors,
    route: &OfficialPdfOptions,
    deadline: Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let cap = u64::try_from(route.max_pdf_bytes)
        .map_err(|_| "ZIP size limit overflow")?
        .checked_add(route.max_total_asset_bytes as u64)
        .and_then(|n| n.checked_add(route.max_staged_text_bytes as u64))
        .and_then(|n| n.checked_add(1024 * 1024))
        .ok_or("ZIP size limit overflow")?;
    zip_result_capped(
        task_root,
        stem,
        kind,
        origin,
        destination,
        selectors,
        route,
        cap,
        deadline,
    )
}
pub(crate) fn json_result(
    task_root: &FsPath,
    stem: &str,
    kind: DocumentKind,
    destination: &FsPath,
    selectors: &Selectors,
    route: &OfficialPdfOptions,
    deadline: Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let partial = destination.with_extension("json.partial");
    let mut renamed = false;
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        check_deadline(deadline)?;
        let mut files = package_files(task_root, stem, kind, selectors, deadline)?;
        // JSON has one official content_list key; the v2 companion is ZIP-only.
        files.retain(|artifact| !artifact.name.ends_with("_content_list_v2.json"));
        let resident_cap = route.max_staged_text_bytes as u64;
        if files.iter().any(|artifact| artifact.len > resident_cap) {
            return Err("JSON artifact exceeds resident staged-text limit".into());
        }
        let mut remaining = route.max_staged_text_bytes as u64;
        for Artifact { name, len, .. } in &files {
            check_deadline(deadline)?;
            if !name.starts_with("images/") {
                let n = *len;
                remaining = remaining
                    .checked_sub(n)
                    .ok_or("JSON source exceeds size limit")?;
            } else {
                let n = *len;
                let encoded = n
                    .checked_add(2)
                    .and_then(|n| n.checked_div(3))
                    .and_then(|n| n.checked_mul(4))
                    .ok_or("JSON source size overflow")?;
                remaining = remaining
                    .checked_sub(
                        encoded
                            .checked_add(u64::try_from(name.len() + 64)?)
                            .ok_or("JSON source size overflow")?,
                    )
                    .ok_or("JSON source exceeds size limit")?;
            }
        }
        let mut out = CappedFile::new(&partial, route.max_staged_text_bytes as u64, deadline)?;
        write!(
            out,
            "{{\"backend\":\"vlm-http-client\",\"version\":{},\"results\":{{{}:{{",
            serde_json::to_string(env!("CARGO_PKG_VERSION"))?,
            serde_json::to_string(stem)?
        )?;
        let mut first = true;
        let mut images = Vec::new();
        for Artifact {
            name,
            mut file,
            image_source,
            len,
        } in files
        {
            check_deadline(deadline)?;
            if !name.starts_with("images/") {
                if !first {
                    write!(out, ",")?;
                }
                first = false;
                let key = match name.as_str() {
                    x if x == format!("{stem}.md") => "md_content",
                    x if x.ends_with("_middle.json") => "middle_json",
                    x if x.ends_with("_model.json") => "model_output",
                    _ => "content_list",
                };
                let text = String::from_utf8(read_snapshot(
                    file.as_mut().ok_or("missing artifact file")?,
                    usize::try_from(len)?,
                    deadline,
                )?)?;
                serde_json::to_writer(&mut out, key)?;
                write!(out, ":")?;
                serde_json::to_writer(&mut out, &text)?;
            } else {
                images.push((name, image_source.ok_or("missing image capability")?, len));
            }
        }
        if selectors.images {
            if !first {
                write!(out, ",")?;
            }
            serde_json::to_writer(&mut out, "images")?;
            write!(out, ":{{")?;
            for (i, (image, (dir, name), len)) in images.into_iter().enumerate() {
                check_deadline(deadline)?;
                if i != 0 {
                    write!(out, ",")?;
                }
                let mime = image_mime(&image).ok_or("unsupported image MIME")?;
                serde_json::to_writer(&mut out, image.trim_start_matches("images/"))?;
                write!(out, ":\"data:{mime};base64,")?;
                let mut input = open_regular(&dir, &name)?;
                {
                    let mut encoder = base64::write::EncoderWriter::new(
                        &mut out,
                        &base64::engine::general_purpose::STANDARD,
                    );
                    copy_snapshot(&mut input, len, &mut encoder, deadline)?;
                    encoder.finish()?;
                }
                write!(out, "\"")?;
                check_deadline(deadline)?;
            }
            write!(out, "}}")?;
        }
        write!(out, "}}}}}}")?;
        check_deadline(deadline)?;
        out.finish()?;
        check_deadline(deadline)?;
        std::fs::rename(&partial, destination)?;
        renamed = true;
        check_deadline(deadline)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
        if renamed {
            let _ = std::fs::remove_file(destination);
        }
    }
    result
}
