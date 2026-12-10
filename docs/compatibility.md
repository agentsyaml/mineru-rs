# Compatibility

## Route and format matrix

| Surface | Upstream/runtime | Inputs and behavior | Outputs |
| --- | --- | --- | --- |
| CLI `vlm-http-client` (default) | MinerU 3.4.5 VLM protocol; external OpenAI-compatible service | PDF and eight image formats; raw local layout API is separate and not integrated | Existing MinerU-style result tree |
| CLI `hybrid-http-client` | Official MinerU 4.4.3 worker; external Python 3.11–3.14 environment | Direct mode only; PDF and eight image formats | `{stem}/hybrid-v4/` official bundle |
| CLI `--backend local` | Rust text extraction; requires the `legacy-office` build feature | Legacy Office formats and clean text PDFs | Markdown only |
| Rich Rust/Python/Node SDK | Rust-native CSV/TSV; checked-in worker contract MinerU 4.4.3 / DocVortex 0.8.6 | 28 extensions; native formats require `flash` | Owned results; CSV/TSV render to Markdown or structured content only |
| Official-v1 HTTP API | Rust-native CSV/TSV; checked-in worker contract MinerU 4.4.3 / DocVortex 0.8.6 | Task API; PDF, images, and native formats; native requires `flash` | One artifact per file: `default` archive, DOCX, HTML, or LaTeX |
| Existing legacy bindings/API | MinerU 3.4.5 VLM behavior | Existing input and option contract | Existing output tree or Markdown/warnings |

The 3.4.5 VLM and 4.4.3 official worker are separate routes. The latter's
format support does not widen the former. See the [SDK guide](official-sdk.md)
and [HTTP guide](official-http.md) for their own option and result contracts.

## MinerU 3.4.5 VLM baseline

- MinerU: `mineru==3.4.5`, `mineru-3.4.5-py3-none-any.whl`, release tag
  `mineru-3.4.5-released`, commit
  `fbb1257a555a3fde78ae5aaaa931e3b3f8fb2883`, SHA256
  `4a73b865920bb9109c1b8b1bc46567e296bf0133a67106a04effd219536ae72d`.
- Companion protocol wheel: `mineru-vl-utils==1.0.5`,
  `mineru_vl_utils-1.0.5-py3-none-any.whl`, SHA256
  `cf910e68f0607634e61b613b7f5992daf604bf80b400d81e7b9f0f117b7c3c15`.

MinerU 3.4.5 metadata specifies only `mineru-vl-utils>=1.0.5,<2`. Pinning
`1.0.5` is this project's reproducibility choice; it does not claim that the
MinerU wheel itself was lockfile-pinned.

The bundled Compose image `alexsuntop/mineru:3.4.2` is a separate provider-image
baseline. The MinerU 3.4.5 version above is the VLM protocol baseline for this
compatibility contract, not a Compose image-tag requirement.

### MinerU 4.4.3 direct Hybrid

Direct `hybrid-http-client` is a separate, pinned boundary for the MinerU 4.4.3
release (tag `mineru-4.4.3-released`, commit
`364d82da29bd667b0f6020d13357bf868c7f68fb`). Install with
`python -m pip install mineru==4.4.3`. Upstream requires Python >=3.11,<3.15 and declares
`docvortex>=0.8.6,<0.9` and `mineru-vl-utils>=2.0.9,<3`. The confirmed wheel
`mineru-4.4.3-py3-none-any.whl` has SHA256
`9f6af9eed01244585758aa3164b6151240e5f56a6b3499161ca87ba008a83a5c`. Python, MinerU,
and model assets are not bundled. When no worker mode is specified, selection is
automatic after input preflight: one runnable document invokes the official
`mineru.parser.parse_async` entrypoint in one fresh subprocess, while multiple runnable
documents use a persistent worker. The explicit `per-document` mode invokes one fresh
subprocess per document; the explicit `persistent` mode reuses one worker and loaded model
per direct CLI run, with one active request, sequential documents, and new session creation
after cancellation or crash.
Committed requests are not automatically retried; there is no hard RSS/GPU isolation.
On Windows, worker assignment to a `KILL_ON_JOB_CLOSE` Job Object is fail-closed,
but Tokio spawns the worker before `WindowsJob::attach` runs. A very fast
descendant created in that interval can escape the job, so cleanup is best effort
for that race. The official worker has no hard RSS or GPU quota.
Select either mode explicitly with `--official-worker-mode per-document` or
`--official-worker-mode persistent`. The project-owned JSON envelopes are
`mineru-rs-official-worker/1` and internal `/2`, not official MinerU stdin/stdout
protocols.

Direct Hybrid accepts PDF and official image inputs only. The worker calls the
official `mineru.parser.parse_async` entrypoint with the arguments used by this
project: `path`, `tier`, `ocr_mode`, `image_analysis`, `page_range`, and
`vlm_config`. This is not the complete upstream signature; the optional upstream
`source_context` argument is not supplied by this project. `--tier
flash|basic|standard|advanced` maps 1:1 to the upstream tier; `--effort medium`
maps to tier `standard`, and
`high`/`xhigh` are compatibility aliases for tier `advanced` (`--tier` wins
when both are given, and is rejected on other backends and in API mode). `--url` / `MINERU_VL_SERVER` are accepted at every
tier/effort and feed `VlmConfig.server_url` (`--api-key` and the model name
feed `VlmConfig`); without a URL, upstream uses its local VLM engine. Page
ranges apply to PDF input only and are sent in upstream grammar (`3-r1` for an
open-ended range, where `r1` is the last page, and `3-5` style bounds);
supplying `--start`/`--end` for an image fails fast. A malformed VLM URL
(embedded credentials, query, fragment, whitespace, or bad port) is rejected up
front. The worker mode does not change this input, tier, or output contract.
Model-root and config paths are user configuration; `model.stack`/
`MINERU_MODEL_STACK` was removed before 4.0.10, and the current version does not
support it. Configure `model.small_backend` + `model.vlm.engine` via
`MINERU_CONFIG`, so non-default
`--model-stack` is rejected. `--method auto|txt|ocr` maps directly to the
upstream `ocr_mode` parameter. The `--lang` guard compares the normalized
language, so `en`, `japan`, `chinese_cht`, and `latin` are accepted (they
normalize to `ch`) while other non-default values are rejected, and the legacy
env vars `MINERU_VL_API_KEY` / `MINERU_VL_MODEL_NAME` are no longer injected
into the worker environment — pass credentials through the existing mineru-rs
flags. `MINERU_HOME` is a MinerU home directory, not the model root;
`MINERU_CONFIG` remains supported, and `--official-model-dir` /
`MINERU_MODEL_BASE_DIR` supply the model root injected into the worker as
`MINERU_MODEL_BASE_DIR`.
The separate `{stem}/hybrid-v4/` bundle is validated against the shared DocVortex
protocol — schema `docvortex.middle`, schema_version `2.0` (the old
`_backend=hybrid` marker is gone) — plus safe files and bounded bytes before
atomic publication. It contains `markdown.md`, `middle_json.json`,
`structured_content.json`, optional `model_output.json`, and `images/`;
`content_list.json` is no longer produced.
It is never sent through the MinerU 3.4.5 builders, `official_route`, Office
conversion, or the project-private AnyDoc lane. API Hybrid remains fail-closed.

Upstream 4.4.3 enables long-page pagination by default
(`MINERU_LONG_PAGE_PAGINATION`, `MINERU_LONG_PAGE_MAX_HEIGHT_PX`). The worker
boundary inherits it: middle JSON then describes the paginated PDF, and a
non-paginated image input records `mineru_single_page_image_plan` in
`extensions`. `ParseResult.save` still writes only the three text files and
`images/`, so `pagination/source.pdf` and `pagination/plan.json` belong to the
upstream task API and CLI, not to this worker bundle.

### Latest upstream reference and rich SDK / official HTTP API

As of 2026-12-08, the latest upstream reference tuple is MinerU 4.4.3,
DocVortex 0.8.6, and mineru-vl-utils 2.0.10. Exact commits, wheel hashes,
platform wheel availability, and the scope of the model-free check are recorded
in [`upstream-baseline.json`](upstream-baseline.json). DocVortex 0.8.6 wheels
cover Linux x86-64/ARM64, Windows x86-64/ARM64, and macOS ARM64 (macOS 14+);
there is no macOS Intel wheel or source distribution. Its Python range is
3.11–3.14. These upstream wheel facts do not narrow this project's Rust or
binding host-platform support.

This synchronization was verified by wheel digests, a source diff, and a fresh
model-free run of `tools/compat/verify_latest_upstream.py` against the unpacked
4.4.3 tuple. `mineru.parser.parse` and `parse_async` keep their signature and
defaults, `ParseResult.save` writes the same three text files and assets as
before, and the `/file_parse` request and task wire models are unchanged.
Additions the worker boundary now tolerates: `ParseResult` carries optional
`derived_pdf_bytes`, `pagination_plan_json`, and `pagination_plan_sha256`;
non-paginated image inputs record `mineru_single_page_image_plan` in middle-JSON
`extensions`; and the default task output adds `pagination/source.pdf` plus
`pagination/plan.json` when long-page pagination applies. MinerU 4.4.3 pins
`docvortex<0.9,>=0.8.6` and `mineru-vl-utils<3,>=2.0.9`, so the three versions
move together.

The checked-in rich worker compatibility contract is MinerU 4.4.3 /
DocVortex 0.8.6. The official worker refuses to start when the installed
`mineru` distribution reports a different version, so an environment holding
4.0.12 or 4.1.x fails closed instead of running untested code.

The Rust `official` module and Python/Node rich binding surfaces accept the 28
extensions listed in the [official SDK guide](official-sdk.md); 19 native
formats require tier `flash`, while PDF and eight image formats support all
four tiers. CSV and TSV currently parse natively in Rust; all other formats use
the external MinerU 4.4.3 / DocVortex 0.8.6 worker (Python 3.11–3.14). CSV/TSV
support UTF-8 with an optional BOM, Markdown and structured-content rendering,
and restoration of their own middle JSON; other render targets are unsupported.
This is a phased migration, not a fully native implementation. The Python
facade itself supports Python 3.9+.

The separate optional `local-inference` Cargo feature exposes a Rust CPU
PP-DocLayoutV2 `LayoutSession` for raw model rows, using an operator-provided
ONNX Runtime shared library and the pinned model cache. It does not replace the
official worker, integrate with the parser/CLI/API routes, or provide official
postprocessing, OCR, tier selection, or full-document inference. Without the
feature, the optional ONNX Runtime dependencies and inference API are not
enabled. Preprocessing follows the MinerU 4.2.x layout path: fixed 800x800
cubic resize (kernel a = -0.75, uint8 fixed-point weights), RGB, and division
by 255 with no mean/std subtraction. Resize output is verified byte-exact
against the recorded docvortex golden fixtures
(tests/fixtures/layout/resize-golden.json). ONNX input
metadata is validated fail-closed before tensor construction: inputs must
declare float32, the expected rank, and compatible shapes, with no casting.
Postprocessing remains unimplemented, so output parity is not claimed.

The legacy `run`/`parse` APIs remain unchanged; rich result types are additive.
See the [SDK guide](official-sdk.md) for binding build instructions and the
[release guide](releasing.md#current-release-boundary) for registry availability
and publication constraints.

The official-v1 task service is a separate opt-in interface alongside
the existing server routes. Its accepted input, upload and cancel flow, limits,
and four output formats are documented in the [HTTP API guide](official-http.md).

Rust library consumers of the 3.4.5 VLM lane should note one public-API break
shipping with this release: `VlmBatchPriority::PerItem` was removed in favor of
`All(Option<i32>)` with `incremental_priority`; batch clients needing per-item
priorities should construct them per request instead.

## Scope

The source-audited MinerU 3.4.5 CLI baseline is recorded in
`tests/fixtures/official/mineru_3.4.5_cli_contract.json` and
`tests/official_cli_contract/`. The current Rust CLI is not a full drop-in
replacement for MinerU 3.4.5.

This compatibility declaration covers OpenAI-compatible VLM HTTP transport for
PDF pages, layout and block extraction, postprocessing, outputs, and layout
preview. It excludes integrating local inference, `mineru-api`, non-PDF input,
and any general or full MinerU 3.4.5 compatibility claim.

The `hybrid-http-client` token is not an alias for `vlm-http-client`, and it
does not invoke the project-private AnyDoc native lane. Direct mode uses the
official 4.4.3 worker; API mode remains explicitly unsupported. The default
`vlm-http-client` remains the existing 3.4.5 VLM-only path.

Validation is semantic and structural only. It never promises byte-identical
PDFs, images, or JSON. In particular, a layout preview intentionally changes
its PDF serialization. Processing 5,000+ pages is high-memory best effort,
not a general safety guarantee.

The semantic projection compares page and block ordinal/type; block bounding
boxes normalized to displayed page coordinates (within `0.02`); Markdown with
whitespace normalized; ordered content-list type plus normalized text/content;
and existence of every referenced asset. Preview PDFs must retain page count
and CropBox geometry. It intentionally ignores PDF, image, and JSON bytes,
JSON key order, filenames, and private metadata.

## Published crate dependency advisories

The crates.io package resolves its Office dependencies from the registry. The
workspace's `[patch.crates-io]` repairs are local build inputs and never reach
consumers, so enabling `office` or `legacy-office` pulls dependency versions
with open advisories. Default features and `local-inference` are clean.

`office` (2 findings): `citationberg` 0.7.0 pulls `quick-xml` 0.38.4, which
carries RUSTSEC-2026-0194 and RUSTSEC-2026-0195.
`legacy-office` (8 findings): `anydoc` 0.2.4 pulls `zip` 8.6.0, which carries
RUSTSEC-2026-0367, RUSTSEC-2026-0368, RUSTSEC-2026-0369, RUSTSEC-2026-0429,
RUSTSEC-2026-0545, RUSTSEC-2026-0546, RUSTSEC-2026-0547, and
RUSTSEC-2026-0548. Every `zip` advisory is fixed in 9.0.0 except
RUSTSEC-2026-0548, fixed in 9.0.5.

Reachability, audited against the resolved sources:

- The eight `zip` findings concern `ZipArchive::extract` and
  `ZipStreamReader::extract` (path traversal, symlink-target allocation, and
  local-header name mismatch), an unchecked AES HMAC in `by_name_decrypt` under
  the `aes-crypto` feature, and `legacy-zip` decoders preallocating a declared
  uncompressed size. None of the Office dependencies enables `aes-crypto` or
  `legacy-zip` and none calls `extract`, `by_name_decrypt`, or
  `ZipStreamReader`; this crate extracts archives with `zip` 9.7.0 through its
  own bounded reader. Those findings are not reachable through this crate.
- The two `quick-xml` findings are parsing denial of service: quadratic
  duplicate-attribute checking and unbounded namespace-declaration allocation.
  They enter the `office` feature through `typst` -> `hayagriva` ->
  `citationberg`, which parses CSL styles. Office conversion runs in a separate
  helper process bounded by input, output, wall-clock, CPU, and address-space
  limits, which caps the impact but does not remove the advisory.

Upstream is unresolved on both paths. `citationberg` released 0.7.0 but still
declares `quick-xml` 0.38.1, and it reaches this crate through `typst` ->
`hayagriva`. `anydoc` 0.2.4 still declares `zip` 8.6.0. Both need a released
dependency bump before this section can be removed.

## Rust API container image

The GHCR image is `ghcr.io/agentsyaml/mineru-cli`. Verify tag availability
before pulling; see the [release guide](releasing.md#current-release-boundary).
It runs the Rust `mineru-api` default command as a non-root user on container port `8000`, serves
`GET /health`, and uses `/app/output` for task output. Configure its external
VLM with `MINERU_VL_SERVER`, `MINERU_VL_MODEL_NAME`, and
`MINERU_VL_API_KEY`; the image performs no local inference. Publish it to
loopback first with `127.0.0.1:8000:8000`; broader exposure requires a private
network or an authenticated reverse proxy because the API has no built-in
authentication or task ownership isolation.

The release workflow builds binaries with `office,legacy-office`, but the stock image
contains Rust binaries only: no Python, `mineru==4.4.3`, or model assets.
Direct official Hybrid therefore needs a separately prepared environment
explicitly supplied to the image, and API Hybrid remains fail-closed. This
container boundary adds no compatibility claim beyond the protocol scope above.

## Native PDF Markdown and legacy office formats

With the optional `legacy-office` feature, the project-private `backend=local`
lane uses the bundled Rust `mineru-office-convert` helper to run the public
AnyDoc `Format::Pdf` / `to_markdown_bytes` PDF route in an isolated child for
conservative clean text PDFs. The helper invokes no Python, Microsoft
Office/LibreOffice, VLM/model, or network request. The internal assessment is
schema-versioned and records page count,
stable acceptance/reason codes, and provenance (`anydoc::Format::Pdf via
pdf-inspector`). It rejects scanned, mixed, OCR-needed, encoding-problem,
complex-layout, low-confidence, empty, and low-quality inputs rather than
fabricating official output. Accepted output is only
`{stem}/native/{stem}.md`; it contains no `document.json`, `middle.json`,
`content-list`, preview, or assets. Native local PDF page selection is not
supported. This lane is not the official MinerU `hybrid-engine` or the 4.4.3
local-model worker.

## Legacy office formats (`.doc`/`.ppt`/`.xls`/`.odt`/`.rtf`/`.epub`/`.ods`/`.odp`/`.csv`)

The optional `legacy-office` feature provides two direct-CLI lanes. Explicit
`backend=local` uses the bundled Rust `mineru-office-convert` helper to run the
pure-Rust `anydoc` crate in an isolated child, with no Python, Office
application, VLM/model, or network service; it is **outside** the MinerU 3.4.5
VLM scope and writes a `{stem}.md` text file only, with no layout JSON or
cropped assets. Non-local direct mode uses the same isolated helper to turn the
AnyDoc Markdown into a bounded text-only PDF, emits a per-document conversion warning, and
sends that PDF through the existing PDF/VLM route. The source-to-PDF step may
lose original layout, images, tables, formulas, or macros, and may replace
non-ASCII characters with `?`, so it makes no Office-layout compatibility claim;
conversion failures recommend saving as DOCX/XLSX/PPTX with Microsoft Office or
LibreOffice. The `mineru-api` server does not accept these formats.
