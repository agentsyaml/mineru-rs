use super::*;
use std::io;

#[cfg(unix)]
use std::os::unix::{
    fs::{FileTypeExt, symlink},
    net::UnixListener,
};

use tempfile::NamedTempFile;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

#[cfg(unix)]
#[test]
fn preflight_rejects_hostile_destinations_before_writing() {
    let hostile = |name: &str| {
        archive(&[
            ("sentinel", b"new", CompressionMethod::Stored),
            (name, b"hostile", CompressionMethod::Stored),
        ])
    };

    let output = sentinel_output();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("file"), "outside").unwrap();
    symlink(outside.path(), output.path().join("link")).unwrap();
    assert_sentinel_unchanged(&hostile("link/file"), &output);
    assert_eq!(
        std::fs::read(outside.path().join("file")).unwrap(),
        b"outside"
    );

    let output = sentinel_output();
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(outside.path(), "outside").unwrap();
    symlink(outside.path(), output.path().join("link")).unwrap();
    assert_sentinel_unchanged(&hostile("link"), &output);
    assert_eq!(std::fs::read(outside.path()).unwrap(), b"outside");

    let parent = tempfile::tempdir().unwrap();
    let output = parent.path().join("output");
    std::fs::create_dir(&output).unwrap();
    std::fs::write(output.join("sentinel"), "old").unwrap();
    let alias = parent.path().join("alias");
    symlink(&output, &alias).unwrap();
    assert!(hostile("hostile").extract(&alias, limits()).is_err());
    assert_eq!(std::fs::read(output.join("sentinel")).unwrap(), b"old");

    let output = sentinel_output();
    std::fs::write(output.path().join("parent"), "regular").unwrap();
    assert_sentinel_unchanged(&hostile("parent/child"), &output);

    for name in ["socket", "socket/child"] {
        let output = sentinel_output();
        let socket = output.path().join("socket");
        let _listener = UnixListener::bind(&socket).unwrap();
        assert_sentinel_unchanged(&hostile(name), &output);
        assert!(
            std::fs::symlink_metadata(socket)
                .unwrap()
                .file_type()
                .is_socket()
        );
    }
}

#[test]
fn preflight_rejects_file_directory_collisions_before_writing() {
    for (name, directory) in [("regular/", true), ("directory", false)] {
        let output = sentinel_output();
        if directory {
            std::fs::write(output.path().join("regular"), "regular").unwrap();
        } else {
            std::fs::create_dir(output.path().join("directory")).unwrap();
        }
        let temp = NamedTempFile::new().unwrap();
        let mut writer = ZipWriter::new(temp.reopen().unwrap());
        writer
            .start_file("sentinel", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"new").unwrap();
        if directory {
            writer
                .add_directory(name, SimpleFileOptions::default())
                .unwrap();
        } else {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"hostile").unwrap();
        }
        writer.finish().unwrap();
        assert_sentinel_unchanged(&DownloadedZip(temp), &output);
    }
}

#[test]
fn raw_path_conflicts_and_separators_preserve_sentinel() {
    for (case, entries) in [
        vec![
            ("File", b"x".as_slice(), CompressionMethod::Stored),
            ("file", b"y".as_slice(), CompressionMethod::Stored),
        ],
        vec![
            ("file", b"x".as_slice(), CompressionMethod::Stored),
            ("file/child", b"y".as_slice(), CompressionMethod::Stored),
        ],
        vec![
            ("file/child", b"x".as_slice(), CompressionMethod::Stored),
            ("file", b"y".as_slice(), CompressionMethod::Stored),
        ],
        vec![
            ("File", b"x".as_slice(), CompressionMethod::Stored),
            ("file/child", b"y".as_slice(), CompressionMethod::Stored),
        ],
        vec![
            ("file/child", b"x".as_slice(), CompressionMethod::Stored),
            ("File", b"y".as_slice(), CompressionMethod::Stored),
        ],
        vec![
            ("sentinel", b"new".as_slice(), CompressionMethod::Stored),
            ("a//b", b"x".as_slice(), CompressionMethod::Stored),
        ],
        vec![
            ("sentinel", b"new".as_slice(), CompressionMethod::Stored),
            ("a///", b"x".as_slice(), CompressionMethod::Stored),
        ],
    ]
    .into_iter()
    .enumerate()
    {
        let output = sentinel_output();
        let candidate = archive(&entries);
        assert!(
            candidate.extract(output.path(), limits()).is_err(),
            "case {case}"
        );
        assert_eq!(
            std::fs::read(output.path().join("sentinel")).unwrap(),
            b"old"
        );
    }
}

#[test]
fn hostile_names_preserve_sentinel() {
    let mut names = vec![
        "/absolute",
        "../parent",
        "./leading",
        "a/./interior",
        "a/../interior",
        "trailing/.",
        "trailing/..",
        "a//b",
        "a\\b",
        "C:drive",
        "\\\\server",
        "control\x1b",
        "trailing.",
        "trailing ",
        "CON",
        "PRN",
        "AUX",
        "NUL",
    ];
    names.extend([
        "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
        "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ]);
    for name in names {
        let output = sentinel_output();
        assert_sentinel_unchanged(
            &archive(&[
                ("sentinel", b"new", CompressionMethod::Stored),
                (name, b"bad", CompressionMethod::Stored),
            ]),
            &output,
        );
    }
}

#[test]
fn rejects_symlink_and_special_unix_entry_types_before_writing() {
    for mode in [0o120777, 0o010644] {
        let temp = NamedTempFile::new().unwrap();
        let mut writer = ZipWriter::new(temp.reopen().unwrap());
        writer
            .start_file("sentinel", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"new").unwrap();
        writer
            .start_file(
                "bad",
                SimpleFileOptions::default()
                    .system(zip::System::Unix)
                    .external_attributes(mode << 16),
            )
            .unwrap();
        writer.write_all(b"bad").unwrap();
        writer.finish().unwrap();
        let mut zip = ZipArchive::new(temp.reopen().unwrap()).unwrap();
        assert_eq!(zip.by_name("bad").unwrap().unix_mode().unwrap(), mode);
        drop(zip);
        let output = sentinel_output();
        assert_sentinel_unchanged(&DownloadedZip(temp), &output);
    }
}

#[test]
fn unicode_path_extra_cannot_bypass_depth_limit_before_publication() {
    let mut writer = ZipWriter::new(io::Cursor::new(Vec::new()));
    writer
        .start_file("x", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"x").unwrap();
    let mut bytes = writer.finish().unwrap().into_inner();
    let effective = vec!["a"; 65].join("/");
    let mut field = 0x7075u16.to_le_bytes().to_vec();
    field.extend(((5 + effective.len()) as u16).to_le_bytes());
    field.push(1);
    field.extend(0x8cdc1683u32.to_le_bytes());
    field.extend(effective.as_bytes());

    let local = bytes.windows(4).position(|w| w == b"PK\x03\x04").unwrap();
    let local_extra = local + 30 + 1;
    bytes.splice(local_extra..local_extra, field.iter().copied());
    let len = u16::from_le_bytes(bytes[local + 28..local + 30].try_into().unwrap());
    bytes[local + 28..local + 30].copy_from_slice(&(len + field.len() as u16).to_le_bytes());
    let central = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    let central_extra = central + 46 + 1;
    bytes.splice(central_extra..central_extra, field.iter().copied());
    let len = u16::from_le_bytes(bytes[central + 30..central + 32].try_into().unwrap());
    bytes[central + 30..central + 32].copy_from_slice(&(len + field.len() as u16).to_le_bytes());
    let eocd = bytes.windows(4).rposition(|w| w == b"PK\x05\x06").unwrap();
    let offset = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap());
    bytes[eocd + 16..eocd + 20].copy_from_slice(&(offset + field.len() as u32).to_le_bytes());
    let size = u32::from_le_bytes(bytes[eocd + 12..eocd + 16].try_into().unwrap());
    bytes[eocd + 12..eocd + 16].copy_from_slice(&(size + field.len() as u32).to_le_bytes());
    let mut zip = ZipArchive::new(io::Cursor::new(bytes.clone())).unwrap();
    assert_eq!(zip.by_index(0).unwrap().name().unwrap().as_ref(), effective);

    let archive = DownloadedZip(NamedTempFile::new().unwrap());
    std::fs::write(archive.path(), bytes).unwrap();
    let output = sentinel_output();
    assert_eq!(
        archive.extract(output.path(), limits()),
        Err("invalid result archive".into())
    );
    assert_sentinel_unchanged(&archive, &output);
}
