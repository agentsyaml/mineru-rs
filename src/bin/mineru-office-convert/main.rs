mod containment;
mod convert;
#[cfg(test)]
mod tests;

use containment::containment;
use convert::{convert, convert_native_pdf};
use mineru::command::service::OfficeLimits;
use std::io::Read;

fn main() {
    // The parent CLI resolves the office policy at startup and writes it into this child's
    // explicit environment; the helper reads it exactly once here and never re-reads it.
    let limits = OfficeLimits::from_child_env();
    let _containment = containment(&limits).unwrap_or_else(|_| fail("containment setup failed"));
    let mut args = std::env::args_os();
    let _ = args.next();
    let first = args.next();
    let mode = std::env::var("MINERU_OFFICE_CONVERT_MODE").unwrap_or_default();
    let native_request = if mode == "native-pdf" {
        let max_pages = native_request_arg(args.next());
        let max_output_bytes = native_request_arg(args.next());
        if args.next().is_some() {
            fail("invalid native PDF request");
        }
        Some((max_pages, max_output_bytes))
    } else {
        if args.next().is_some() {
            fail(
                "usage: mineru-office-convert <docx|pptx|xlsx|doc|ppt|xls|odt|rtf|epub|ods|odp|csv>",
            );
        }
        None
    };
    let value = first.unwrap_or_else(|| {
        fail("usage: mineru-office-convert <docx|pptx|xlsx|doc|ppt|xls|odt|rtf|epub|ods|odp|csv>")
    });
    let requested = match value.to_str() {
        Some(value) => value,
        None => fail("invalid format"),
    };
    let mut input = Vec::new();
    if std::io::stdin()
        .take((limits.input_bytes as u64) + 1)
        .read_to_end(&mut input)
        .is_err()
        || input.len() > limits.input_bytes
    {
        fail("input too large");
    }
    if let Some((max_pages, max_output_bytes)) = native_request {
        if requested != "pdf"
            || max_pages.is_none()
            || max_output_bytes.is_none()
            || max_output_bytes.is_some_and(|cap| cap > limits.output_bytes)
        {
            fail("invalid native PDF request");
        }
        convert_native_pdf(
            limits,
            &input,
            max_pages.unwrap_or_default(),
            max_output_bytes.unwrap_or_default(),
        );
    } else {
        convert(requested, &input, limits, mode == "legacy-pdf");
    }
    #[cfg(windows)]
    _containment.finish();
}

fn native_request_arg(value: Option<std::ffi::OsString>) -> Option<usize> {
    value
        .as_deref()
        .and_then(|value| value.to_str())
        .and_then(|value| value.parse().ok())
        .filter(|value| *value > 0)
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1)
}
