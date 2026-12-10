#[cfg(unix)]
pub(crate) fn fake_official_python(root: &std::path::Path) -> std::path::PathBuf {
    fake_official_python_with_background(root, false)
}

#[cfg(unix)]
pub(crate) fn fake_official_python_with_background(
    root: &std::path::Path,
    background: bool,
) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = root.join("fake-official-python");
    let background = if background {
        format!(
            "sleep 30 &\nbackground_pid=$!\nprintf '%s' \"$background_pid\" > \"{}\"",
            root.join("background-pid").display()
        )
    } else {
        String::new()
    };
    std::fs::write(
        &script,
        format!(r##"#!/bin/sh
request=$(cat)
id=$(printf '%s' "$request" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
bundle=$(printf '%s' "$request" | sed -n 's/.*"bundle_path":"\([^"]*\)".*/\1/p')
tier=$(printf '%s' "$request" | sed -n 's/.*"tier":"\([^"]*\)".*/\1/p')
page=$(printf '%s' "$request" | sed -n 's/.*"page_range":"\([^"]*\)".*/\1/p')
{background}
printf '%s\n' "$$" >> "{pid_file}"
mkdir -p "$bundle"
printf 'tier=%s page=%s\n' "$tier" "$page" > "$bundle/markdown.md"
printf '%s' '{{"schema":"docvortex.middle","schema_version":"2.0","pages":[{{}}],"is_full_document":true}}' > "$bundle/middle_json.json"
printf '%s' '{{}}' > "$bundle/structured_content.json"
printf '{{"protocol":"mineru-rs-official-worker/1","request_id":"%s","status":"ok","package_version":"4.4.3","schema_version":"2.0","bundle_name":"hybrid-v4"}}\n' "$id"
"##,
            background = background,
            pid_file = root.join("official-worker-pids").display()
        ),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(&script).unwrap().permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&script, permissions).unwrap();
    script
}

#[cfg(unix)]
pub(crate) fn fake_official_failure(root: &std::path::Path, mode: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = root.join(format!("fake-official-{mode}"));
    let (protocol, request_id, package, schema) = match mode {
        "protocol" => ("wrong", "$id", "4.4.3", "2.0"),
        "request" => ("mineru-rs-official-worker/1", "wrong", "4.4.3", "2.0"),
        "package" => ("mineru-rs-official-worker/1", "$id", "3.4.5", "2.0"),
        "schema" => ("mineru-rs-official-worker/1", "$id", "4.4.3", "1.0"),
        _ => ("mineru-rs-official-worker/1", "$id", "4.4.3", "2.0"),
    };
    let body = if mode == "stdout" {
        "dd if=/dev/zero bs=65536 count=2 2>/dev/null".to_owned()
    } else if mode == "stderr" {
        "dd if=/dev/zero bs=65536 count=2 1>&2 2>/dev/null".to_owned()
    } else if mode == "timeout" {
        "sleep 5".to_owned()
    } else if mode == "crash" {
        "exit 7".to_owned()
    } else {
        let response_id = if request_id == "$id" {
            "%s"
        } else {
            request_id
        };
        format!(
            "printf '{{\"protocol\":\"{protocol}\",\"request_id\":\"{response_id}\",\"status\":\"ok\",\"package_version\":\"{package}\",\"schema_version\":\"{schema}\",\"bundle_name\":\"hybrid-v4\"}}\\n' \"$id\""
        )
    };
    let script_body = format!(
        r##"#!/bin/sh
request=$(cat)
id=$(printf '%s' "$request" | sed -n 's/.*"request_id":"\([^" ]*\)".*/\1/p')
{body}
"##
    );
    std::fs::write(&script, script_body).unwrap();
    let mut permissions = std::fs::metadata(&script).unwrap().permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&script, permissions).unwrap();
    script
}

#[cfg(unix)]
pub(crate) fn fake_official_shim_python(
    root: &std::path::Path,
    version: &str,
    oversize: bool,
) -> std::path::PathBuf {
    fake_official_shim_python_with_asset(root, version, oversize, None)
}

#[cfg(unix)]
pub(crate) fn fake_official_asset_shim_python(
    root: &std::path::Path,
    asset_path: &str,
) -> std::path::PathBuf {
    fake_official_shim_python_with_asset(root, "4.4.3", false, Some(asset_path))
}

#[cfg(unix)]
pub(crate) fn fake_official_shim_python_with_asset(
    root: &std::path::Path,
    version: &str,
    oversize: bool,
    asset_path: Option<&str>,
) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let package_root = root.join("fake-mineru-package");
    let package = package_root.join("mineru");
    let metadata = package_root.join(format!("mineru-{version}.dist-info"));
    std::fs::create_dir_all(&package).unwrap();
    std::fs::create_dir_all(&metadata).unwrap();
    std::fs::write(
        package.join("__init__.py"),
        "print('fake mineru import stdout')\nfrom . import parser\n",
    )
    .unwrap();
    // The real shim does `from mineru.config import VlmConfig, config as
    // mineru_config` and merges overrides into
    // `mineru_config.model.vlm.model_dump()`; provide minimal stand-ins with
    // the fields the fake parsers record.
    std::fs::write(
        package.join("config.py"),
        r##"class VlmConfig:
    def __init__(self, **kwargs):
        self.server_url = kwargs.get("server_url", "")
        self.api_key = kwargs.get("api_key", "")
        self.model = kwargs.get("model", "")


class _Vlm:
    def model_dump(self):
        return {"server_url": "", "api_key": "", "model": ""}


class _Model:
    vlm = _Vlm()


class _Config:
    model = _Model()


config = _Config()
"##,
    )
    .unwrap();
    let record = serde_json::to_string(
        &root
            .join("fake-mineru-record.json")
            .to_string_lossy()
            .to_string(),
    )
    .unwrap();
    let payload = if oversize { "200000" } else { "0" };
    let asset_save = asset_path
        .map(|path| {
            let path_literal = serde_json::to_string(path).unwrap();
            let markdown = serde_json::to_string(&format!("![figure]({path})\n")).unwrap();
            let middle = format!(
                r#"{{"schema":"docvortex.middle","schema_version":"2.0","pages":[{{"image_path":{path},{path}:"ordinary-key"}}],"is_full_document":true}}"#,
                path = path_literal
            );
            let middle = serde_json::to_string(&middle).unwrap();
            format!(
                "writer.write_string(\"markdown.md\", {markdown})\n        writer.write_string(\"middle_json.json\", {middle})\n        writer.write(\"structured_content.json\", b'{{}}')\n        writer.write({path}, b'\\xff\\xd8\\x00\\xff\\xd9')",
                markdown = markdown,
                middle = middle,
                path = path_literal,
            )
        })
        .unwrap_or_else(|| {
            "writer.write_string(\"markdown.md\", \"x\" * PAYLOAD if PAYLOAD else \"shim result\\n\")\n        writer.write(\"middle_json.json\", b'{\"schema\":\"docvortex.middle\",\"schema_version\":\"2.0\",\"pages\":[{}],\"is_full_document\":true}')\n        writer.write(\"structured_content.json\", b'{}')\n        writer.write(\"images/fake.png\", b\"png\")".to_owned()
        });
    let parser = r##"import asyncio
import json
import os

print("fake parser import stdout")
RECORD = __RECORD__
PAYLOAD = __PAYLOAD__

class Result:
    def save(self, writer):
        print("fake result.save stdout")
        __ASSET_SAVE__

async def parse_async(path, **kwargs):
    print("fake parse_async stdout")
    supported = {"tier", "ocr_mode", "image_analysis"}
    if kwargs.get("page_range") is not None:
        supported.add("page_range")
    if kwargs.get("vlm_config") is not None:
        supported.add("vlm_config")
    if set(kwargs) != supported:
        raise RuntimeError("unsupported parse_async kwargs: " + repr(sorted(kwargs)))
    vlm = kwargs.get("vlm_config")
    record_vlm = None if vlm is None else {
        "server_url": getattr(vlm, "server_url", None),
        "api_key": getattr(vlm, "api_key", None),
        "model": getattr(vlm, "model", None),
    }
    with open(RECORD, "w", encoding="utf-8") as output:
        json.dump({"kwargs": {key: value for key, value in kwargs.items() if key != "vlm_config"}, "vlm_config": record_vlm, "env": {name: os.environ.get(name) for name in (
            "MINERU_MODEL_BASE_DIR", "MINERU_CONFIG")}}, output, sort_keys=True)
    return Result()
"##
    .replace("__RECORD__", &record)
    .replace("__PAYLOAD__", payload)
    .replace("__ASSET_SAVE__", &asset_save);
    std::fs::write(package.join("parser.py"), parser).unwrap();
    std::fs::write(
        metadata.join("METADATA"),
        format!("Metadata-Version: 2.1\nName: mineru\nVersion: {version}\n"),
    )
    .unwrap();

    let script = root.join("fake-official-shim-python");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$$\" >> \"{}\"\nexport PYTHONPATH=\"{}\"\nexec python3 \"$@\"\n",
            root.join("persistent-pids").display(),
            package_root.display()
        ),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(&script).unwrap().permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&script, permissions).unwrap();
    script
}

#[cfg(unix)]
pub(crate) fn fake_persistent_python(
    root: &std::path::Path,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let python = fake_official_shim_python(root, "4.4.3", false);
    let package = root.join("fake-mineru-package/mineru");
    let record = root.join("persistent-record.json");
    let record_literal = serde_json::to_string(&record.to_string_lossy().to_string()).unwrap();
    let init = r##"from pathlib import Path
import json
import sys

print("persistent mineru import stdout")
print("persistent mineru import stderr", file=sys.stderr)
RECORD = __RECORD__
marker = Path(RECORD + ".init")
count = int(marker.read_text() or "0") if marker.exists() else 0
marker.write_text(str(count + 1))
from . import parser
"##
    .replace("__RECORD__", &record_literal);
    std::fs::write(package.join("__init__.py"), init).unwrap();
    // The shim's _document_parse_kwargs merges overrides into
    // mineru.config.config.model.vlm; provide the minimal stand-in.
    let config = r##"
class VlmConfig:
    def __init__(self, **kwargs):
        for name in ("server_url", "api_key", "model"):
            setattr(self, name, kwargs.get(name, ""))

class _Vlm:
    def model_dump(self):
        return {"server_url": "", "api_key": "", "model": ""}

class _Model:
    vlm = _Vlm()

class _Config:
    model = _Model()

config = _Config()
"##;
    std::fs::write(package.join("config.py"), config).unwrap();
    let parser = r##"import json
import os
import sys
from pathlib import Path

print("persistent parser import stdout")
print("persistent parser import stderr", file=sys.stderr)
RECORD = __RECORD__
PARSE_MARKER = Path(RECORD + ".parse")
OVERSIZED_FAILURE = Path(RECORD + ".oversized-failure")

class Result:
    def __init__(self, number):
        self.number = number

    def save(self, writer):
        print("persistent result.save stdout")
        print("persistent result.save stderr", file=sys.stderr)
        writer.write_string("markdown.md", "request-%d\\n" % self.number + "x" * 200)
        writer.write("middle_json.json", b'{"schema":"docvortex.middle","schema_version":"2.0","pages":[{}],"is_full_document":true}')
        writer.write("structured_content.json", b'{}')

async def parse_async(path, **kwargs):
    print("persistent parse_async stdout")
    print("persistent parse_async stderr", file=sys.stderr)
    supported = {"tier", "ocr_mode", "image_analysis"}
    if kwargs.get("page_range") is not None:
        supported.add("page_range")
    if kwargs.get("vlm_config") is not None:
        supported.add("vlm_config")
    if set(kwargs) != supported:
        raise RuntimeError("unsupported parse_async kwargs")
    number = int(PARSE_MARKER.read_text() or "0") + 1 if PARSE_MARKER.exists() else 1
    PARSE_MARKER.write_text(str(number))
    if OVERSIZED_FAILURE.exists() and number == 1:
        print("captured parser diagnostic " + "d" * 100000, file=sys.stderr)
        raise RuntimeError("parser error " + "e" * 100000)
    entries = []
    record_path = Path(RECORD)
    if record_path.exists():
        entries = json.loads(record_path.read_text())
    vlm = kwargs.get("vlm_config")
    record_vlm = None if vlm is None else {
        "server_url": getattr(vlm, "server_url", None),
        "api_key": getattr(vlm, "api_key", None),
        "model": getattr(vlm, "model", None),
    }
    entries.append({"path": path, "kwargs": {key: value for key, value in kwargs.items() if key != "vlm_config"}, "vlm_config": record_vlm, "env": {name: os.environ.get(name) for name in (
        "MINERU_MODEL_BASE_DIR", "MINERU_CONFIG")}})
    record_path.write_text(json.dumps(entries, sort_keys=True))
    return Result(number)
"##
        .replace("__RECORD__", &record_literal);
    std::fs::write(package.join("parser.py"), parser).unwrap();
    (python, record)
}

#[cfg(unix)]
pub(crate) fn fake_persistent_oversized_error_python(
    root: &std::path::Path,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let (python, record) = fake_persistent_python(root);
    std::fs::write(format!("{}.oversized-failure", record.display()), b"").unwrap();
    (python, record)
}

#[cfg(unix)]
pub(crate) fn fake_persistent_bad_handshake(root: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let script = root.join("fake-persistent-bad-handshake");
    let pids = root.join("persistent-pids");
    std::fs::write(
        &script,
        format!(
            r##"#!/bin/sh
read -r startup || exit 3
printf '%s\n' "$$" >> "{}"
printf '%s\n' '{{"type":"handshake","protocol":"wrong","status":"ready","package_version":"4.4.3","schema_version":"2.0","max_in_flight":1,"capabilities":{{"tiers":["standard","advanced"],"ocr_modes":["auto"],"input_formats":["pdf","png","jpeg","jpg","jp2","webp","gif","bmp","tiff"],"bundle_name":"hybrid-v4","cancellation":"process-terminate"}}}}'
"##,
            pids.display()
        ),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(&script).unwrap().permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&script, permissions).unwrap();
    script
}
