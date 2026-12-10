use super::*;

pub(crate) async fn parse_form_until(
    form: &mut Multipart,
    output_root: &FsPath,
    limits: RequestLimits,
    slot: OwnedSemaphorePermit,
    deadline: Instant,
) -> Result<JobInput, (StatusCode, &'static str)> {
    tokio::time::timeout_at(
        tokio::time::Instant::from_std(deadline),
        parse_form(form, output_root, limits, slot, deadline),
    )
    .await
    .map_err(|_| (StatusCode::REQUEST_TIMEOUT, REQUEST_DEADLINE_EXPIRED))?
}
async fn parse_form(
    form: &mut Multipart,
    output_root: &FsPath,
    limits: RequestLimits,
    slot: OwnedSemaphorePermit,
    deadline: Instant,
) -> Result<JobInput, (StatusCode, &'static str)> {
    let root = TempDir::new_in(output_root).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "temporary storage failed",
        )
    })?;
    let mut out = Submit::default();
    let mut known = HashSet::new();
    let mut fields = 0;
    let mut text_total = 0usize;
    let mut file = false;
    let mut stem = None;
    while let Some(field) = form.next_field().await.map_err(multipart_error)? {
        fields += 1;
        if fields > limits.fields {
            return Err((StatusCode::BAD_REQUEST, "too many fields"));
        };
        let name = field.name().unwrap_or("").to_owned();
        if name == "files" {
            if file {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "exactly one document is required",
                ));
            };
            let filename = field.file_name().unwrap_or("").to_owned();
            let kind = FsPath::new(&filename)
                .extension()
                .and_then(|s| s.to_str())
                .and_then(DocumentKind::from_suffix)
                .ok_or((StatusCode::UNPROCESSABLE_ENTITY, "unsupported file type"))?;
            if kind.is_legacy_office() {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "legacy office formats are not supported by the API",
                ));
            }
            let upload = root.path().join(format!("upload.{}", kind.suffix()));
            let mut f = tokio::fs::File::create(&upload).await.map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "temporary storage failed",
                )
            })?;
            let mut n = 0u64;
            let mut field = field;
            while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
                n = n
                    .checked_add(
                        u64::try_from(chunk.len())
                            .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "input too large"))?,
                    )
                    .ok_or((StatusCode::PAYLOAD_TOO_LARGE, "input too large"))?;
                if n > limits.file {
                    return Err((StatusCode::PAYLOAD_TOO_LARGE, "input too large"));
                };
                tokio::io::AsyncWriteExt::write_all(&mut f, &chunk)
                    .await
                    .map_err(|_| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "temporary storage failed",
                        )
                    })?;
            }
            tokio::io::AsyncWriteExt::flush(&mut f).await.map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "temporary storage failed",
                )
            })?;
            stem = Some(
                crate::canonical_stem(
                    FsPath::new(&filename)
                        .file_stem()
                        .and_then(|x| x.to_str())
                        .ok_or((StatusCode::UNPROCESSABLE_ENTITY, "invalid filename"))?,
                )
                .map_err(|_| (StatusCode::UNPROCESSABLE_ENTITY, "invalid filename"))?,
            );
            file = true;
            out.kind = Some(kind);
            out.original_filename = Some(filename);
            continue;
        }
        let known_name = matches!(
            name.as_str(),
            "lang_list"
                | "backend"
                | "effort"
                | "parse_method"
                | "formula_enable"
                | "table_enable"
                | "image_analysis"
                | "return_md"
                | "return_middle_json"
                | "return_model_output"
                | "return_content_list"
                | "return_images"
                | "response_format_zip"
                | "return_original_file"
                | "client_side_output_generation"
                | "start_page_id"
                | "end_page_id"
                | "server_url"
        );
        let mut data = Vec::new();
        let mut field = field;
        while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
            let field_len = data
                .len()
                .checked_add(chunk.len())
                .ok_or((StatusCode::PAYLOAD_TOO_LARGE, "text field too large"))?;
            if field_len > limits.text {
                return Err((StatusCode::PAYLOAD_TOO_LARGE, "text field too large"));
            }
            text_total = text_total
                .checked_add(chunk.len())
                .ok_or((StatusCode::PAYLOAD_TOO_LARGE, "text too large"))?;
            if text_total > limits.text_total {
                return Err((StatusCode::PAYLOAD_TOO_LARGE, "text too large"));
            }
            data.extend_from_slice(&chunk);
        }
        if !known_name {
            continue;
        };
        if !known.insert(name.clone()) {
            return Err((StatusCode::BAD_REQUEST, "duplicate form field"));
        };
        let value =
            std::str::from_utf8(&data).map_err(|_| (StatusCode::BAD_REQUEST, "invalid text"))?;
        match name.as_str() {
            "backend" => out.backend = Some(value.into()),
            "effort" if !matches!(value, "medium" | "high") => {
                return Err((StatusCode::BAD_REQUEST, "unsupported effort"));
            }
            "parse_method" if !matches!(value, "auto" | "txt" | "ocr") => {
                return Err((StatusCode::BAD_REQUEST, "unsupported parse method"));
            }
            "lang_list"
                if !matches!(
                    value,
                    "ch" | "ch_server"
                        | "korean"
                        | "ta"
                        | "te"
                        | "ka"
                        | "th"
                        | "el"
                        | "arabic"
                        | "east_slavic"
                        | "cyrillic"
                        | "devanagari"
                        | "en"
                        | "japan"
                        | "chinese_cht"
                        | "latin"
                ) =>
            {
                return Err((StatusCode::BAD_REQUEST, "invalid language"));
            }
            "lang_list" => out.language = Some(value.into()),
            "effort" => out.effort = Some(value.into()),
            "parse_method" => out.parse_method = Some(value.into()),
            "formula_enable" => out.formula = boolean(value)?,
            "table_enable" => out.table = boolean(value)?,
            "image_analysis" => out.image = boolean(value)?,
            "start_page_id" => out.start = number(value)?,
            "end_page_id" => out.end = number(value)?,
            "server_url" if !value.is_empty() => out.server_url = Some(value.into()),
            "return_md" => out.md = boolean(value)?,
            "return_middle_json" => out.middle = boolean(value)?,
            "return_model_output" => out.model = boolean(value)?,
            "return_content_list" => out.content = boolean(value)?,
            "return_images" => out.images = boolean(value)?,
            "response_format_zip" => out.zip = boolean(value)?,
            "return_original_file" => out.origin = boolean(value)?,
            "client_side_output_generation" => out.client_side = boolean(value)?,
            _ => {}
        }
    }
    match out.backend.as_deref() {
        Some("vlm-http-client") => {}
        Some("hybrid-http-client") => {
            return Err((
                StatusCode::NOT_IMPLEMENTED,
                crate::command::HYBRID_HTTP_CLIENT_UNSUPPORTED,
            ));
        }
        _ => return Err((StatusCode::BAD_REQUEST, "unsupported backend")),
    }
    apply_client_side(&mut out);
    if !file {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "exactly one document is required",
        ));
    };
    let kind = out.kind.expect("validated form has a document kind");
    let upload = root.path().join(format!("upload.{}", kind.suffix()));
    let stem = stem.expect("validated form has a filename stem");
    Ok(JobInput {
        root,
        _slot: slot,
        deadline,
        canonical_filename: format!("{}.{}", stem, kind.suffix()),
        stem,
        kind,
        upload,
        options: out,
    })
}
pub(crate) fn worker_context(app: &App) -> WorkerContext {
    WorkerContext {
        gate: app.gate.clone(),
        route: app.route.clone(),
        env_formula: app.env_formula,
        env_table: app.env_table,
        env_image_analysis: app.env_image_analysis,
        official_page_concurrency: app.official_page_concurrency,
        concurrency_model: app.concurrency_model,
        office_workers: app.office_workers.clone(),
        raster_workers: app.raster_workers.clone(),
        events: app.events.clone(),
        server_zip_cap: app.server_zip_cap,
        totals: app.totals,
        ooxml: app.ooxml,
        vlm_text_before_image: app.vlm_text_before_image,
        vlm_allow_truncated_content: app.vlm_allow_truncated_content,
        vlm_allow_remote_images: app.vlm_allow_remote_images,
        vlm_allow_private_remote_images: app.vlm_allow_private_remote_images,
        http_config: app.http_config.clone(),
        temperature_retry: app.temperature_retry,
        #[cfg(test)]
        test_http: app.test_http.clone(),
    }
}
/// Applies the operator-resolved formula/table/image-analysis pins over the per-request form
/// fields. A `Some` pin wins; `None` leaves the request field in control.
pub(crate) fn apply_operator_pins(
    options: &mut OfficialPdfOptions,
    formula: Option<bool>,
    table: Option<bool>,
    image_analysis: Option<bool>,
) {
    if let Some(value) = formula {
        options.formula_enable = value;
    }
    if let Some(value) = table {
        options.table_enable = value;
    }
    if let Some(value) = image_analysis {
        options.image_analysis = value;
    }
}
pub(crate) fn apply_client_side(out: &mut Submit) {
    if out.client_side {
        out.md = false;
        out.middle = true;
        out.model = true;
        out.content = false;
        out.images = true;
    }
}
fn multipart_error(error: MultipartError) -> (StatusCode, &'static str) {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        (StatusCode::PAYLOAD_TOO_LARGE, "request payload too large")
    } else {
        (StatusCode::BAD_REQUEST, "invalid multipart")
    }
}
fn boolean(s: &str) -> Result<bool, (StatusCode, &'static str)> {
    match s {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err((
            StatusCode::BAD_REQUEST,
            "boolean fields must be true or false",
        )),
    }
}
pub(crate) fn number(s: &str) -> Result<u64, (StatusCode, &'static str)> {
    if s.is_empty()
        || (s.len() > 1 && s.starts_with('0'))
        || !s.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err((StatusCode::BAD_REQUEST, "invalid page number"));
    }
    s.parse()
        .map_err(|_| (StatusCode::BAD_REQUEST, "invalid page number"))
}
