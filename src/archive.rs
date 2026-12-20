//! Pure-Rust archive backend for ZIP, TAR, TAR.GZ and 7z.
//! Every extracted path is validated with `sanitize_rel_path` (zip-slip protection).
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{
    collections::HashSet,
    fmt,
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArchiveFormat {
    Zip,
    Tar,
    TarGz,
    SevenZ,
}

impl ArchiveFormat {
    pub const ALL: [Self; 4] = [Self::Zip, Self::TarGz, Self::Tar, Self::SevenZ];

    pub fn from_path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?.to_ascii_lowercase();
        if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            Some(Self::TarGz)
        } else if name.ends_with(".zip") {
            Some(Self::Zip)
        } else if name.ends_with(".tar") {
            Some(Self::Tar)
        } else if name.ends_with(".7z") {
            Some(Self::SevenZ)
        } else {
            None
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::Tar => "TAR",
            Self::TarGz => "TAR.GZ",
            Self::SevenZ => "7z",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Tar => "tar",
            Self::TarGz => "tar.gz",
            Self::SevenZ => "7z",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub compressed_size: Option<u64>,
}

#[derive(Debug)]
pub enum ArchiveError {
    Io(io::Error),
    UnsupportedFormat,
    UnsafePath(String),
    Format(String),
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::UnsupportedFormat => write!(f, "Unsupported archive format"),
            Self::UnsafePath(p) => write!(f, "Refused unsafe archive path: {p}"),
            Self::Format(msg) => write!(f, "{msg}"),
        }
    }
}

impl From<io::Error> for ArchiveError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

/// Strictly reject absolute paths, `..`, Windows prefixes, and NUL bytes.
pub fn sanitize_rel_path(raw: &str) -> Result<PathBuf, ArchiveError> {
    if raw.contains('\0') {
        return Err(ArchiveError::UnsafePath(raw.to_owned()));
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(ArchiveError::UnsafePath(raw.to_owned()));
    }
    let mut out = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ArchiveError::UnsafePath(raw.to_owned()));
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Err(ArchiveError::UnsafePath(raw.to_owned()));
    }
    Ok(out)
}

fn clean_display_path(raw: &str) -> String {
    raw.replace('\\', "/")
        .trim_start_matches("./")
        .trim_end_matches('/')
        .to_owned()
}

pub fn list_archive(path: &Path) -> Result<(ArchiveFormat, Vec<ArchiveEntry>), ArchiveError> {
    let format = ArchiveFormat::from_path(path).ok_or(ArchiveError::UnsupportedFormat)?;
    let mut entries = match format {
        ArchiveFormat::Zip => {
            let file = File::open(path)?;
            let mut zip = ZipArchive::new(file).map_err(|e| ArchiveError::Format(e.to_string()))?;
            let mut list = Vec::with_capacity(zip.len());
            for i in 0..zip.len() {
                let item = zip
                    .by_index(i)
                    .map_err(|e| ArchiveError::Format(e.to_string()))?;
                let p = clean_display_path(item.name());
                if !p.is_empty() {
                    list.push(ArchiveEntry {
                        path: p,
                        is_dir: item.is_dir(),
                        size: item.size(),
                        compressed_size: Some(item.compressed_size()),
                    });
                }
            }
            list
        }
        ArchiveFormat::Tar => list_tar(tar::Archive::new(File::open(path)?))?,
        ArchiveFormat::TarGz => list_tar(tar::Archive::new(GzDecoder::new(File::open(path)?)))?,
        ArchiveFormat::SevenZ => {
            let reader = sevenz_rust::SevenZReader::open(path, "".into())
                .map_err(|e| ArchiveError::Format(e.to_string()))?;
            reader
                .archive()
                .files
                .iter()
                .filter_map(|f| {
                    let p = clean_display_path(f.name());
                    (!p.is_empty()).then_some(ArchiveEntry {
                        path: p,
                        is_dir: f.is_directory(),
                        size: f.size(),
                        compressed_size: Some(f.compressed_size),
                    })
                })
                .collect()
        }
    };
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
    });
    Ok((format, entries))
}

fn list_tar<R: io::Read>(mut archive: tar::Archive<R>) -> Result<Vec<ArchiveEntry>, ArchiveError> {
    let mut list = Vec::new();
    for item in archive.entries()? {
        let entry = item?;
        let raw = entry.path()?.to_string_lossy().into_owned();
        let p = clean_display_path(&raw);
        if !p.is_empty() {
            list.push(ArchiveEntry {
                path: p,
                is_dir: entry.header().entry_type().is_dir(),
                size: entry.size(),
                compressed_size: None,
            });
        }
    }
    Ok(list)
}

pub fn extract_archive(
    archive_path: &Path,
    dest_dir: &Path,
    only_paths: Option<&HashSet<String>>,
) -> Result<usize, ArchiveError> {
    let format = ArchiveFormat::from_path(archive_path).ok_or(ArchiveError::UnsupportedFormat)?;
    fs::create_dir_all(dest_dir)?;
    let matches_filter = |clean: &str, is_dir: bool| -> bool {
        let Some(filter) = only_paths else {
            return true;
        };
        if filter.contains(clean) {
            return true;
        }
        filter.iter().any(|sel| {
            let prefix = format!("{sel}/");
            clean.starts_with(&prefix) || (is_dir && sel.starts_with(&format!("{clean}/")))
        })
    };

    match format {
        ArchiveFormat::Zip => {
            let mut zip = ZipArchive::new(File::open(archive_path)?)
                .map_err(|e| ArchiveError::Format(e.to_string()))?;
            let mut count = 0usize;
            for i in 0..zip.len() {
                let mut entry = zip
                    .by_index(i)
                    .map_err(|e| ArchiveError::Format(e.to_string()))?;
                let raw = entry.name().to_owned();
                let clean = clean_display_path(&raw);
                if clean.is_empty() || !matches_filter(&clean, entry.is_dir()) {
                    continue;
                }
                let rel = sanitize_rel_path(&clean)?;
                let target = dest_dir.join(rel);
                if entry.is_dir() {
                    fs::create_dir_all(&target)?;
                } else {
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    let mut out = File::create(&target)?;
                    io::copy(&mut entry, &mut out)?;
                    count += 1;
                }
            }
            Ok(count)
        }
        ArchiveFormat::Tar => extract_tar(
            tar::Archive::new(File::open(archive_path)?),
            dest_dir,
            matches_filter,
        ),
        ArchiveFormat::TarGz => extract_tar(
            tar::Archive::new(GzDecoder::new(File::open(archive_path)?)),
            dest_dir,
            matches_filter,
        ),
        ArchiveFormat::SevenZ => {
            // Validate every entry path for zip-slip before extracting.
            let reader = sevenz_rust::SevenZReader::open(archive_path, "".into())
                .map_err(|e| ArchiveError::Format(e.to_string()))?;
            for f in &reader.archive().files {
                let clean = clean_display_path(f.name());
                if !clean.is_empty() {
                    sanitize_rel_path(&clean)?;
                }
            }
            let mut count = 0usize;
            sevenz_rust::decompress_file_with_extract_fn(archive_path, dest_dir, |entry, r, _| {
                let clean = clean_display_path(entry.name());
                if clean.is_empty() || !matches_filter(&clean, entry.is_directory()) {
                    return Ok(true);
                }
                let rel = sanitize_rel_path(&clean).map_err(|e| {
                    sevenz_rust::Error::Io(
                        io::Error::new(io::ErrorKind::InvalidData, e.to_string()),
                        "".into(),
                    )
                })?;
                let target = dest_dir.join(rel);
                if entry.is_directory() {
                    fs::create_dir_all(&target)?;
                } else {
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    let mut out = File::create(&target)?;
                    io::copy(r, &mut out)?;
                    count += 1;
                }
                Ok(true)
            })
            .map_err(|e| ArchiveError::Format(e.to_string()))?;
            Ok(count)
        }
    }
}

fn extract_tar<R: io::Read>(
    mut archive: tar::Archive<R>,
    dest_dir: &Path,
    matches_filter: impl Fn(&str, bool) -> bool,
) -> Result<usize, ArchiveError> {
    let mut count = 0usize;
    for item in archive.entries()? {
        let mut entry = item?;
        let raw = entry.path()?.to_string_lossy().into_owned();
        let clean = clean_display_path(&raw);
        let is_dir = entry.header().entry_type().is_dir();
        if clean.is_empty() || !matches_filter(&clean, is_dir) {
            continue;
        }
        let rel = sanitize_rel_path(&clean)?;
        let target = dest_dir.join(rel);
        if is_dir {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)?;
            io::copy(&mut entry, &mut out)?;
            count += 1;
        }
    }
    Ok(count)
}

fn collect_files(src: &Path, base: &Path, out: &mut Vec<(PathBuf, String)>) -> io::Result<()> {
    if src.is_file() {
        let rel = src.strip_prefix(base).unwrap_or(src);
        out.push((src.to_path_buf(), rel.to_string_lossy().replace('\\', "/")));
    } else if src.is_dir() {
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            collect_files(&entry.path(), base, out)?;
        }
    }
    Ok(())
}

pub fn create_archive(
    sources: &[PathBuf],
    output_path: &Path,
    format: ArchiveFormat,
) -> Result<usize, ArchiveError> {
    let mut files = Vec::new();
    for src in sources {
        let base = src.parent().unwrap_or_else(|| Path::new(""));
        collect_files(src, base, &mut files)?;
    }
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    match format {
        ArchiveFormat::Zip => {
            let file = File::create(output_path)?;
            let mut writer = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for (abs, rel) in &files {
                writer
                    .start_file(rel, opts)
                    .map_err(|e| ArchiveError::Format(e.to_string()))?;
                let mut src = File::open(abs)?;
                io::copy(&mut src, &mut writer)?;
            }
            writer
                .finish()
                .map_err(|e| ArchiveError::Format(e.to_string()))?;
        }
        ArchiveFormat::Tar => {
            let mut builder = tar::Builder::new(File::create(output_path)?);
            for (abs, rel) in &files {
                builder.append_path_with_name(abs, rel)?;
            }
            builder.finish()?;
        }
        ArchiveFormat::TarGz => {
            let enc = GzEncoder::new(File::create(output_path)?, Compression::default());
            let mut builder = tar::Builder::new(enc);
            for (abs, rel) in &files {
                builder.append_path_with_name(abs, rel)?;
            }
            builder.finish()?;
        }
        ArchiveFormat::SevenZ => {
            let mut sz = sevenz_rust::SevenZWriter::create(output_path)
                .map_err(|e| ArchiveError::Format(e.to_string()))?;
            for (abs, rel) in &files {
                let mut src = File::open(abs)?;
                sz.push_archive_entry(
                    sevenz_rust::SevenZArchiveEntry::from_path(abs, rel.clone()),
                    Some(&mut src),
                )
                .map_err(|e| ArchiveError::Format(e.to_string()))?;
            }
            sz.finish()
                .map_err(|e| ArchiveError::Format(e.to_string()))?;
        }
    }
    Ok(files.len())
}

pub fn format_size(bytes: u64, german: bool) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let s = if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / KB)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / MB)
    } else {
        format!("{:.2} GB", bytes as f64 / GB)
    };
    if german { s.replace('.', ",") } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "ricebale-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sanitize_rejects_zip_slip_and_absolute_paths() {
        assert!(sanitize_rel_path("../evil.txt").is_err());
        assert!(sanitize_rel_path("a/../../evil.txt").is_err());
        assert!(sanitize_rel_path("/etc/passwd").is_err());
        assert!(sanitize_rel_path("foo\0bar").is_err());
        assert_eq!(
            sanitize_rel_path("docs/readme.md").unwrap(),
            PathBuf::from("docs/readme.md")
        );
    }

    #[test]
    fn round_trip_all_formats() {
        let dir = temp_dir("roundtrip");
        let src = dir.join("sample");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("hello.txt"), "Hello RiceBale!").unwrap();
        fs::write(src.join("sub/data.txt"), "Nested data 12345").unwrap();

        for fmt in ArchiveFormat::ALL {
            let out = dir.join(format!("test.{}", fmt.extension()));
            let added = create_archive(std::slice::from_ref(&src), &out, fmt).unwrap();
            assert_eq!(added, 2);

            let (detected, entries) = list_archive(&out).unwrap();
            assert_eq!(detected, fmt);
            assert!(entries.iter().any(|e| e.path == "sample/hello.txt"));
            assert!(entries.iter().any(|e| e.path == "sample/sub/data.txt"));

            let dest = dir.join(format!("out-{}", fmt.label()));
            let extracted = extract_archive(&out, &dest, None).unwrap();
            assert_eq!(extracted, 2);
            assert_eq!(
                fs::read_to_string(dest.join("sample/hello.txt")).unwrap(),
                "Hello RiceBale!"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_corrupt_zip() {
        let dir = temp_dir("corrupt");
        let bad = dir.join("broken.zip");
        fs::write(&bad, b"not a zip file").unwrap();
        assert!(list_archive(&bad).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn format_size_respects_locale() {
        assert_eq!(format_size(512, false), "512 B");
        assert_eq!(format_size(2048, false), "2.0 KB");
        assert_eq!(format_size(2048, true), "2,0 KB");
    }
}
