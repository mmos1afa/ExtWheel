use image::codecs::jpeg::JpegEncoder;
use image::imageops::{overlay, FilterType};
use image::{DynamicImage, GenericImageView, ImageFormat, RgbaImage};
use lopdf::{dictionary, content::{Content, Operation}, Document, Object, ObjectId, Stream};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use zip::ZipArchive;

#[derive(Debug, Clone)]
pub enum UndoOperation {
    TrashCreated(Vec<String>),
    RestoreRenames(Vec<(String, String)>),
    UngroupFolder {
        folder_path: String,
        moved_items: Vec<(String, String)>,
    },
}

pub fn execute_undo(op: UndoOperation) -> Result<String, String> {
    match op {
        UndoOperation::TrashCreated(paths) => {
            if !paths.is_empty() {
                trash::delete_all(&paths)
                    .map_err(|e| format!("Failed to move output to Recycle Bin: {e}"))?;
            }
            Ok("Moved to Recycle Bin".to_string())
        }
        UndoOperation::RestoreRenames(pairs) => {
            let pid = std::process::id();
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);

            let mut staged: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(pairs.len());
            for (idx, (old_path, new_path)) in pairs.into_iter().enumerate() {
                let src = PathBuf::from(&new_path);
                let dst = PathBuf::from(&old_path);
                if !src.exists() {
                    continue;
                }
                let parent = src.parent().unwrap_or_else(|| Path::new("."));
                let mut tmp = parent.join(format!(".extwheel_undo_tmp_{pid}_{idx}_{nonce}"));
                let mut suffix = 0usize;
                while tmp.exists() {
                    suffix += 1;
                    tmp = parent.join(format!(".extwheel_undo_tmp_{pid}_{idx}_{nonce}_{suffix}"));
                }
                fs::rename(&src, &tmp).map_err(|e| {
                    format!("Failed to stage {} for undo: {e}", src.display())
                })?;
                staged.push((tmp, dst));
            }

            for (tmp, dst) in staged {
                fs::rename(&tmp, &dst).map_err(|e| {
                    format!(
                        "Failed to restore {} to {}: {e}",
                        tmp.display(),
                        dst.display()
                    )
                })?;
            }
            Ok("Restored original names".to_string())
        }
        UndoOperation::UngroupFolder {
            folder_path,
            moved_items,
        } => {
            for (orig_path, moved_path) in moved_items.into_iter().rev() {
                let src = Path::new(&moved_path);
                let dst = Path::new(&orig_path);
                if src.exists() {
                    fs::rename(src, dst).map_err(|e| {
                        format!(
                            "Failed to move {} back to {}: {e}",
                            src.display(),
                            dst.display()
                        )
                    })?;
                }
            }
            let dir = Path::new(&folder_path);
            if dir.is_dir() {
                let _ = fs::remove_dir(dir);
            }
            Ok("Restored items".to_string())
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProcessOutcome {
    pub kind: &'static str,
    pub title: String,
    pub subtitle: String,
    pub created_paths: Vec<String>,
    pub primary_path: Option<String>,
    pub can_undo: bool,
    pub can_reveal: bool,
    pub undo_op: Option<UndoOperation>,
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{} KB", (b / KB).round() as u64)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_size_delta(input_bytes: u64, output_bytes: u64) -> String {
    if input_bytes == 0 {
        return format_bytes(output_bytes);
    }
    let in_str = format_bytes(input_bytes);
    let out_str = format_bytes(output_bytes);
    let pct = ((output_bytes as f64 - input_bytes as f64) / input_bytes as f64 * 100.0).round() as i64;
    let sign = if pct > 0 { "+" } else { "" };
    format!("{in_str} → {out_str} ({sign}{pct}%)")
}

pub fn sum_input_bytes(files: &[String]) -> u64 {
    files
        .iter()
        .filter_map(|p| fs::metadata(p).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

pub fn sum_output_bytes(paths: &[String]) -> u64 {
    paths
        .iter()
        .map(|p| {
            let path = Path::new(p);
            if path.is_dir() {
                walkdir::WalkDir::new(path)
                    .into_iter()
                    .filter_map(|e| e.ok())
                    .filter(|e| e.file_type().is_file())
                    .filter_map(|e| e.metadata().ok())
                    .map(|m| m.len())
                    .sum()
            } else {
                fs::metadata(path).map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

pub fn is_clipboard_capture_path(path: &Path) -> bool {
    let expected = std::env::temp_dir()
        .join("ExtWheel")
        .join("clipboard_capture.png");
    #[cfg(windows)]
    {
        path.to_string_lossy()
            .eq_ignore_ascii_case(&expected.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        path == expected
    }
}

fn desktop_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let desktop = PathBuf::from(&profile).join("Desktop");
        if desktop.exists() {
            return desktop;
        }
        return PathBuf::from(profile);
    }
    std::env::temp_dir()
}

fn civil_utc_parts() -> (i64, u64, u64, i64, i64, i64) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let days = secs.div_euclid(86400);
    let day_secs = secs.rem_euclid(86400);
    let hour = day_secs / 3600;
    let min = (day_secs % 3600) / 60;
    let sec = day_secs % 60;

    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, hour, min, sec)
}

fn utc_timestamp_compact() -> String {
    let (y, m, d, hour, min, sec) = civil_utc_parts();
    format!("{y:04}{m:02}{d:02}_{hour:02}{min:02}{sec:02}")
}

pub fn current_date_ymd() -> String {
    let (y, m, d, _, _, _) = civil_utc_parts();
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn resolve_output_dir_and_stem(source: &Path, suffix: &str) -> (PathBuf, String) {
    if is_clipboard_capture_path(source) {
        let dir = desktop_dir();
        let stem = format!("clipboard_{}{}", utc_timestamp_compact(), suffix);
        return (dir, stem);
    }

    let dir = source
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(desktop_dir);
    let base_stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("output");
    (dir, format!("{base_stem}{suffix}"))
}

pub fn unique_file_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let clean_ext = ext.trim_start_matches('.');
    let first = dir.join(format!("{stem}.{clean_ext}"));
    if !first.exists() {
        return first;
    }

    for idx in 1..10_000 {
        let candidate = dir.join(format!("{stem}_{idx}.{clean_ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }

    dir.join(format!("{stem}_{}.{clean_ext}", utc_timestamp_compact()))
}

pub fn unique_dir_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }

    for idx in 1..10_000 {
        let candidate = dir.join(format!("{name}_{idx}"));
        if !candidate.exists() {
            return candidate;
        }
    }

    dir.join(format!("{name}_{}", utc_timestamp_compact()))
}

fn is_word_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("docx" | "doc" | "rtf")
    )
}

fn source_image_format_and_ext(path: &Path) -> (ImageFormat, &'static str) {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => (ImageFormat::Jpeg, "jpg"),
        Some("webp") => (ImageFormat::WebP, "webp"),
        Some("bmp") => (ImageFormat::Bmp, "bmp"),
        Some("tiff" | "tif") => (ImageFormat::Tiff, "tiff"),
        Some("ico") => (ImageFormat::Ico, "ico"),
        _ => (ImageFormat::Png, "png"),
    }
}

fn to_white_rgb8(img: &DynamicImage) -> image::RgbImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut rgb = image::RgbImage::new(w, h);
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = px[3] as f32 / 255.0;
        let inv = 1.0 - a;
        let r = (px[0] as f32 * a + 255.0 * inv).round() as u8;
        let g = (px[1] as f32 * a + 255.0 * inv).round() as u8;
        let b = (px[2] as f32 * a + 255.0 * inv).round() as u8;
        rgb.put_pixel(x, y, image::Rgb([r, g, b]));
    }
    rgb
}

fn encode_jpeg_bytes(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = to_white_rgb8(img);
    let mut buf = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, quality);
    encoder
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| format!("JPEG encode failed: {e}"))?;
    Ok(buf)
}

fn save_dynamic_image(img: &DynamicImage, out_path: &Path, fmt: ImageFormat) -> Result<(), String> {
    match fmt {
        ImageFormat::Jpeg => {
            let bytes = encode_jpeg_bytes(img, 90)?;
            fs::write(out_path, bytes).map_err(|e| format!("Failed to write JPEG: {e}"))
        }
        ImageFormat::Ico => {
            let resized = img.resize(256, 256, FilterType::Lanczos3);
            let mut canvas = RgbaImage::new(256, 256);
            let (rw, rh) = resized.dimensions();
            let offset_x = ((256 - rw) / 2) as i64;
            let offset_y = ((256 - rh) / 2) as i64;
            overlay(&mut canvas, &resized.to_rgba8(), offset_x, offset_y);
            DynamicImage::ImageRgba8(canvas)
                .save_with_format(out_path, ImageFormat::Ico)
                .map_err(|e| format!("Failed to save ICO: {e}"))
        }
        _ => img
            .save_with_format(out_path, fmt)
            .map_err(|e| format!("Failed to save image: {e}")),
    }
}

fn make_outcome(
    title: String,
    created_paths: Vec<String>,
    primary_path: Option<String>,
    input_bytes: u64,
    can_undo: bool,
    can_reveal: bool,
) -> ProcessOutcome {
    let output_bytes = sum_output_bytes(&created_paths);
    let display_name = primary_path
        .as_deref()
        .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
        .unwrap_or("Output");

    let subtitle = if created_paths.len() > 1 {
        format!(
            "{} files · {}",
            created_paths.len(),
            format_size_delta(input_bytes, output_bytes)
        )
    } else {
        format!(
            "{display_name} · {}",
            format_size_delta(input_bytes, output_bytes)
        )
    };

    let undo_op = if can_undo && !created_paths.is_empty() {
        Some(UndoOperation::TrashCreated(created_paths.clone()))
    } else {
        None
    };

    ProcessOutcome {
        kind: "success",
        title,
        subtitle,
        created_paths,
        primary_path,
        can_undo,
        can_reveal,
        undo_op,
    }
}

fn convert_images_format(
    files: &[String],
    fmt: ImageFormat,
    ext: &str,
    label: &str,
) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No image files provided.".to_string());
    }

    let input_bytes = sum_input_bytes(files);
    let mut created = Vec::with_capacity(files.len());

    for src_str in files {
        let src = Path::new(src_str);
        let img = image::open(src)
            .map_err(|e| format!("Failed to open {}: {e}", src.display()))?;
        let (dir, stem) = resolve_output_dir_and_stem(src, "");
        let out_path = unique_file_path(&dir, &stem, ext);
        save_dynamic_image(&img, &out_path, fmt)?;
        created.push(out_path.to_string_lossy().to_string());
    }

    let primary = created.first().cloned();
    Ok(make_outcome(
        label.to_string(),
        created,
        primary,
        input_bytes,
        true,
        true,
    ))
}

fn images_to_pdf(files: &[String]) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No image files provided.".to_string());
    }

    let input_bytes = sum_input_bytes(files);
    let first_src = Path::new(&files[0]);
    let suffix = if files.len() > 1 { "_combined" } else { "" };
    let (dir, stem) = resolve_output_dir_and_stem(first_src, suffix);
    let out_path = unique_file_path(&dir, &stem, "pdf");

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut page_kids: Vec<Object> = Vec::with_capacity(files.len());

    for src_str in files {
        let src = Path::new(src_str);
        let img = image::open(src)
            .map_err(|e| format!("Failed to open {}: {e}", src.display()))?;
        let (w, h) = img.dimensions();
        let jpg_bytes = encode_jpeg_bytes(&img, 90)?;

        let pt_w = (w as f32 * 72.0 / 96.0).max(1.0);
        let pt_h = (h as f32 * 72.0 / 96.0).max(1.0);

        let img_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => w as i64,
                "Height" => h as i64,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpg_bytes,
        );
        let img_id = doc.add_object(img_stream);

        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![
                        pt_w.into(),
                        0.into(),
                        0.into(),
                        pt_h.into(),
                        0.into(),
                        0.into(),
                    ],
                ),
                Operation::new("Do", vec![Object::Name(b"Im0".to_vec())]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_bytes = content
            .encode()
            .map_err(|e| format!("Failed to encode PDF content: {e}"))?;
        let content_id = doc.add_object(Stream::new(dictionary! {}, content_bytes));

        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! {
                "Im0" => img_id,
            }
        });

        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), pt_w.into(), pt_h.into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
        page_kids.push(page_id.into());
    }

    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => page_kids.clone(),
            "Count" => page_kids.len() as i64,
        }),
    );

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);

    doc.save(&out_path)
        .map_err(|e| format!("Failed to save PDF: {e}"))?;

    let out_str = out_path.to_string_lossy().to_string();
    Ok(make_outcome(
        "Images to PDF".to_string(),
        vec![out_str.clone()],
        Some(out_str),
        input_bytes,
        true,
        true,
    ))
}

#[cfg(windows)]
fn hidden_command(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(not(windows))]
fn hidden_command(program: &str) -> Command {
    Command::new(program)
}

fn find_soffice_executable() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from(r"C:\Program Files\LibreOffice\program\soffice.exe"),
        PathBuf::from(r"C:\Program Files (x86)\LibreOffice\program\soffice.exe"),
        PathBuf::from("soffice.exe"),
    ];
    for c in candidates {
        if c.is_absolute() {
            if c.exists() {
                return Some(c);
            }
        } else if hidden_command(c.to_str().unwrap_or("soffice.exe"))
            .arg("--version")
            .output()
            .is_ok()
        {
            return Some(c);
        }
    }
    None
}

fn convert_word_via_com(input: &Path, output: &Path, wd_format: i32) -> Result<(), String> {
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$word = $null
$doc = $null
try {{
  $word = New-Object -ComObject Word.Application
  $word.Visible = $false
  $word.DisplayAlerts = 0
  $word.AutomationSecurity = 3
  $doc = $word.Documents.Open($env:EXTWHEEL_IN, $false, $true, $false)
  $doc.SaveAs2($env:EXTWHEEL_OUT, {wd_format})
}} finally {{
  if ($doc -ne $null) {{ $doc.Close($false) | Out-Null }}
  if ($word -ne $null) {{ $word.Quit() | Out-Null }}
}}
"#
    );

    let out = hidden_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .env("EXTWHEEL_IN", input)
        .env("EXTWHEEL_OUT", output)
        .output()
        .map_err(|e| format!("Failed to start PowerShell: {e}"))?;

    if out.status.success() && output.exists() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            "Microsoft Word COM conversion failed.".to_string()
        } else {
            stderr
        })
    }
}

fn convert_word_via_libreoffice(input: &Path, output: &Path, target_ext: &str) -> Result<(), String> {
    let soffice = find_soffice_executable().ok_or_else(|| {
        "Requires Microsoft Word or LibreOffice installed to convert Word documents.".to_string()
    })?;

    let tmp_dir = std::env::temp_dir()
        .join("ExtWheel")
        .join(format!("lo_{}", utc_timestamp_compact()));
    fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("Failed to create temp directory: {e}"))?;

    let status = hidden_command(&soffice.to_string_lossy())
        .args(["--headless", "--convert-to", target_ext, "--outdir"])
        .arg(&tmp_dir)
        .arg(input)
        .output()
        .map_err(|e| format!("Failed to run LibreOffice: {e}"))?;

    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let produced = tmp_dir.join(format!("{stem}.{target_ext}"));

    if status.status.success() && produced.exists() {
        fs::copy(&produced, output).map_err(|e| format!("Failed to copy converted output: {e}"))?;
        let _ = fs::remove_dir_all(&tmp_dir);
        Ok(())
    } else {
        let _ = fs::remove_dir_all(&tmp_dir);
        Err("LibreOffice conversion failed.".to_string())
    }
}

fn convert_word_files_to_pdf(files: &[String]) -> Result<ProcessOutcome, String> {
    let input_bytes = sum_input_bytes(files);
    let mut created = Vec::with_capacity(files.len());

    for src_str in files {
        let src = Path::new(src_str);
        let (dir, stem) = resolve_output_dir_and_stem(src, "");
        let out_path = unique_file_path(&dir, &stem, "pdf");

        let com_res = convert_word_via_com(src, &out_path, 17);
        if com_res.is_err() {
            convert_word_via_libreoffice(src, &out_path, "pdf")?;
        }
        created.push(out_path.to_string_lossy().to_string());
    }

    let primary = created.first().cloned();
    Ok(make_outcome(
        "Convert to PDF".to_string(),
        created,
        primary,
        input_bytes,
        true,
        true,
    ))
}

fn decode_xml_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn extract_docx_text(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("Failed to open DOCX: {e}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("Invalid DOCX archive: {e}"))?;
    let mut xml_entry = archive
        .by_name("word/document.xml")
        .map_err(|_| "DOCX is missing word/document.xml".to_string())?;
    let mut xml = String::new();
    xml_entry
        .read_to_string(&mut xml)
        .map_err(|e| format!("Failed to read DOCX XML: {e}"))?;

    let mut out = String::new();
    let mut cursor = 0usize;
    let bytes = xml.as_bytes();

    while cursor < bytes.len() {
        if bytes[cursor] == b'<' {
            let Some(rel_end) = xml[cursor..].find('>') else {
                break;
            };
            let tag = &xml[cursor + 1..cursor + rel_end];
            if !tag.ends_with('/')
                && tag.starts_with("w:t")
                && (tag.len() == 3 || tag.as_bytes()[3] == b' ' || tag.as_bytes()[3] == b'>')
            {
                let text_start = cursor + rel_end + 1;
                if let Some(close_rel) = xml[text_start..].find("</w:t>") {
                    out.push_str(&decode_xml_entities(&xml[text_start..text_start + close_rel]));
                    cursor = text_start + close_rel + "</w:t>".len();
                    continue;
                }
            } else if tag == "/w:p" || tag.starts_with("w:br") {
                out.push('\n');
            } else if tag.starts_with("w:tab") {
                out.push('\t');
            }
            cursor += rel_end + 1;
        } else {
            cursor += 1;
        }
    }

    Ok(out)
}

fn convert_word_files_to_txt(files: &[String]) -> Result<ProcessOutcome, String> {
    let input_bytes = sum_input_bytes(files);
    let mut created = Vec::with_capacity(files.len());

    for src_str in files {
        let src = Path::new(src_str);
        let (dir, stem) = resolve_output_dir_and_stem(src, "");
        let out_path = unique_file_path(&dir, &stem, "txt");

        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase());

        if ext.as_deref() == Some("docx") {
            let text = extract_docx_text(src)?;
            fs::write(&out_path, text).map_err(|e| format!("Failed to write TXT: {e}"))?;
        } else if convert_word_via_com(src, &out_path, 2).is_err() {
            convert_word_via_libreoffice(src, &out_path, "txt")?;
        }

        created.push(out_path.to_string_lossy().to_string());
    }

    let primary = created.first().cloned();
    Ok(make_outcome(
        "Convert to TXT".to_string(),
        created,
        primary,
        input_bytes,
        true,
        true,
    ))
}

fn merge_pdfs(files: &[String]) -> Result<ProcessOutcome, String> {
    if files.len() < 2 {
        return Err("Select at least 2 PDF files to merge.".to_string());
    }

    let input_bytes = sum_input_bytes(files);
    let first_src = Path::new(&files[0]);
    let (dir, stem) = resolve_output_dir_and_stem(first_src, "_merged");
    let out_path = unique_file_path(&dir, &stem, "pdf");

    let mut merged = Document::with_version("1.5");
    let pages_id = merged.new_object_id();
    let mut all_page_ids: Vec<Object> = Vec::new();
    let mut next_obj_num: u32 = 2;

    for src_str in files {
        let mut doc = Document::load(src_str)
            .map_err(|e| format!("Failed to load PDF {src_str}: {e}"))?;

        doc.renumber_objects_with(next_obj_num);
        next_obj_num = doc.max_id + 1;

        let page_map: BTreeMap<u32, ObjectId> = doc.get_pages();
        let page_id_list: Vec<ObjectId> = page_map.into_values().collect();

        // Snapshot inherited MediaBox / Resources if defined on ancestor /Pages nodes
        let mut inherited_media: BTreeMap<ObjectId, Object> = BTreeMap::new();
        let mut inherited_resources: BTreeMap<ObjectId, Object> = BTreeMap::new();
        for &pid in &page_id_list {
            if let Ok((res, _)) = doc.get_page_resources(pid) {
                if let Some(r) = res {
                    inherited_resources.insert(pid, Object::Dictionary(r.clone()));
                }
            }
            if let Ok(page_dict) = doc.get_dictionary(pid) {
                if !page_dict.has(b"MediaBox") {
                    if let Ok(parent_ref) = page_dict.get(b"Parent").and_then(|o| o.as_reference()) {
                        if let Ok(parent_dict) = doc.get_dictionary(parent_ref) {
                            if let Ok(mb) = parent_dict.get(b"MediaBox") {
                                inherited_media.insert(pid, mb.clone());
                            }
                        }
                    }
                }
            }
        }

        let catalog_id = doc.trailer.get(b"Root").ok().and_then(|o| o.as_reference().ok());
        let root_pages_id = catalog_id.and_then(|cid| {
            doc.get_dictionary(cid)
                .ok()
                .and_then(|d| d.get(b"Pages").ok())
                .and_then(|o| o.as_reference().ok())
        });

        for (obj_id, mut obj) in doc.objects {
            if Some(obj_id) == catalog_id || Some(obj_id) == root_pages_id {
                continue;
            }
            if let Object::Dictionary(ref dict) = obj {
                if dict
                    .get(b"Type")
                    .and_then(|o| o.as_name())
                    .is_ok_and(|n| n == b"Pages")
                {
                    continue;
                }
            }
            if page_id_list.contains(&obj_id) {
                if let Object::Dictionary(ref mut dict) = obj {
                    dict.set("Parent", pages_id);
                    if !dict.has(b"MediaBox") {
                        if let Some(mb) = inherited_media.remove(&obj_id) {
                            dict.set("MediaBox", mb);
                        }
                    }
                    if !dict.has(b"Resources") {
                        if let Some(res) = inherited_resources.remove(&obj_id) {
                            dict.set("Resources", res);
                        }
                    }
                }
            }
            merged.objects.insert(obj_id, obj);
        }

        for pid in page_id_list {
            all_page_ids.push(pid.into());
        }
    }

    if all_page_ids.is_empty() {
        return Err("No pages found in the selected PDFs.".to_string());
    }

    merged.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => all_page_ids.clone(),
            "Count" => all_page_ids.len() as i64,
        }),
    );

    merged.max_id = merged
        .objects
        .keys()
        .map(|(id, _)| *id)
        .max()
        .unwrap_or(1)
        .max(next_obj_num.saturating_sub(1));

    let catalog_id = merged.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    merged.trailer.set("Root", catalog_id);

    merged
        .save(&out_path)
        .map_err(|e| format!("Failed to save merged PDF: {e}"))?;

    let out_str = out_path.to_string_lossy().to_string();
    Ok(make_outcome(
        "Merge PDFs".to_string(),
        vec![out_str.clone()],
        Some(out_str),
        input_bytes,
        true,
        true,
    ))
}

fn extract_pdf_pages(files: &[String]) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No PDF file provided.".to_string());
    }

    let input_bytes = sum_input_bytes(files);
    let mut created_dirs = Vec::new();
    let mut first_page: Option<String> = None;
    let mut total_extracted = 0usize;

    for src_str in files {
        let src = Path::new(src_str);
        let doc = Document::load(src)
            .map_err(|e| format!("Failed to load PDF {}: {e}", src.display()))?;
        let page_count = doc.get_pages().len() as u32;
        if page_count == 0 {
            continue;
        }

        let (dir, folder_name) = resolve_output_dir_and_stem(src, "_pages");
        let out_dir = unique_dir_path(&dir, &folder_name);
        fs::create_dir_all(&out_dir)
            .map_err(|e| format!("Failed to create output folder: {e}"))?;

        let base_stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("page");

        for page_num in 1..=page_count {
            let mut single = doc.clone();
            let to_delete: Vec<u32> = (1..=page_count).filter(|&p| p != page_num).collect();
            if !to_delete.is_empty() {
                single.delete_pages(&to_delete);
                single.prune_objects();
                single.renumber_objects();
            }
            let page_path = out_dir.join(format!("{base_stem}_page_{page_num:03}.pdf"));
            single
                .save(&page_path)
                .map_err(|e| format!("Failed to save page {page_num}: {e}"))?;
            if first_page.is_none() {
                first_page = Some(page_path.to_string_lossy().to_string());
            }
            total_extracted += 1;
        }

        created_dirs.push(out_dir.to_string_lossy().to_string());
    }

    if total_extracted == 0 {
        return Err("No pages could be extracted.".to_string());
    }

    let output_bytes = sum_output_bytes(&created_dirs);
    let primary = first_page.or_else(|| created_dirs.first().cloned());

    let undo_op = Some(UndoOperation::TrashCreated(created_dirs.clone()));
    Ok(ProcessOutcome {
        kind: "success",
        title: format!("Extracted {total_extracted} pages"),
        subtitle: format!(
            "{} · {}",
            Path::new(&created_dirs[0])
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("pages"),
            format_size_delta(input_bytes, output_bytes)
        ),
        created_paths: created_dirs,
        primary_path: primary,
        can_undo: true,
        can_reveal: true,
        undo_op,
    })
}

fn compress_to_target(img: &DynamicImage, target_bytes: Option<usize>) -> Result<Vec<u8>, String> {
    let Some(target) = target_bytes else {
        return encode_jpeg_bytes(img, 80);
    };

    let mut current = img.clone();

    for _scale_pass in 0..5 {
        let mut lo: u8 = 25;
        let mut hi: u8 = 92;
        let mut best_fit: Option<Vec<u8>> = None;

        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            let encoded = encode_jpeg_bytes(&current, mid)?;
            if encoded.len() <= target {
                best_fit = Some(encoded);
                if mid == 92 {
                    break;
                }
                lo = mid + 1;
            } else {
                if mid == 25 {
                    break;
                }
                hi = mid - 1;
            }
        }

        if let Some(bytes) = best_fit {
            return Ok(bytes);
        }

        let (w, h) = current.dimensions();
        let next_w = ((w as f32) * 0.8).round() as u32;
        let next_h = ((h as f32) * 0.8).round() as u32;
        if next_w < 160 || next_h < 160 {
            break;
        }
        current = current.resize(next_w, next_h, FilterType::Lanczos3);
    }

    encode_jpeg_bytes(&current, 25)
}

fn compress_images(files: &[String], sub_option: Option<&str>) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No image files provided.".to_string());
    }

    let (target_bytes, label) = match sub_option {
        Some("under_1mb") => (Some(1_000_000usize), "Compress · Under 1 MB"),
        Some("under_500kb") => (Some(500_000usize), "Compress · Under 500 KB"),
        _ => (None, "Compress · Balanced 80%"),
    };

    let input_bytes = sum_input_bytes(files);

    // Reserve collision-free output paths sequentially before parallel compression.
    let mut reserved = HashSet::<String>::new();
    let mut plan: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(files.len());
    for src_str in files {
        let src = Path::new(src_str);
        let (dir, stem) = resolve_output_dir_and_stem(src, "_compressed");
        let mut candidate = unique_file_path(&dir, &stem, "jpg");
        let mut extra = 1usize;
        while !reserved.insert(candidate.to_string_lossy().to_ascii_lowercase()) {
            candidate = unique_file_path(&dir, &format!("{stem}_{extra}"), "jpg");
            extra += 1;
        }
        plan.push((src.to_path_buf(), candidate));
    }

    let created: Vec<String> = plan
        .par_iter()
        .map(|(src, out_path)| -> Result<String, String> {
            let img = image::open(src)
                .map_err(|e| format!("Failed to open {}: {e}", src.display()))?;
            let bytes = compress_to_target(&img, target_bytes)?;
            fs::write(out_path, bytes)
                .map_err(|e| format!("Failed to write compressed image: {e}"))?;
            Ok(out_path.to_string_lossy().to_string())
        })
        .collect::<Result<Vec<String>, String>>()?;

    let primary = created.first().cloned();
    let title = if created.len() > 1 {
        format!("Compressed {} images", created.len())
    } else {
        label.to_string()
    };

    Ok(make_outcome(
        title,
        created,
        primary,
        input_bytes,
        true,
        true,
    ))
}

fn resize_images(files: &[String], sub_option: Option<&str>) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No image files provided.".to_string());
    }

    let (suffix, label) = match sub_option {
        Some("1080p") => ("_1080p", "Resize · 1080p"),
        Some("720p") => ("_720p", "Resize · 720p"),
        Some("square_1024") => ("_1024x1024", "Resize · 1024px"),
        _ => ("_50pct", "Resize · 50%"),
    };

    let input_bytes = sum_input_bytes(files);
    let mut created = Vec::with_capacity(files.len());

    for src_str in files {
        let src = Path::new(src_str);
        let img = image::open(src)
            .map_err(|e| format!("Failed to open {}: {e}", src.display()))?;
        let (w, h) = img.dimensions();
        let resized = match sub_option {
            Some("1080p") => img.resize(1920, 1080, FilterType::Lanczos3),
            Some("720p") => img.resize(1280, 720, FilterType::Lanczos3),
            Some("square_1024") => img.resize_to_fill(1024, 1024, FilterType::Lanczos3),
            _ => img.resize((w / 2).max(1), (h / 2).max(1), FilterType::Lanczos3),
        };

        let (fmt, ext) = source_image_format_and_ext(src);
        let (dir, stem) = resolve_output_dir_and_stem(src, suffix);
        let out_path = unique_file_path(&dir, &stem, ext);
        save_dynamic_image(&resized, &out_path, fmt)?;
        created.push(out_path.to_string_lossy().to_string());
    }

    let primary = created.first().cloned();
    Ok(make_outcome(
        label.to_string(),
        created,
        primary,
        input_bytes,
        true,
        true,
    ))
}

fn rotate_images(files: &[String], sub_option: Option<&str>) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No image files provided.".to_string());
    }

    let (suffix, label) = match sub_option {
        Some("ccw_90") => ("_ccw90", "Rotate · 90° CCW"),
        Some("flip_h") => ("_flipped", "Rotate · Flip H"),
        _ => ("_cw90", "Rotate · 90° CW"),
    };

    let input_bytes = sum_input_bytes(files);
    let mut created = Vec::with_capacity(files.len());

    for src_str in files {
        let src = Path::new(src_str);
        let img = image::open(src)
            .map_err(|e| format!("Failed to open {}: {e}", src.display()))?;
        let transformed = match sub_option {
            Some("ccw_90") => img.rotate270(),
            Some("flip_h") => img.fliph(),
            _ => img.rotate90(),
        };

        let (fmt, ext) = source_image_format_and_ext(src);
        let (dir, stem) = resolve_output_dir_and_stem(src, suffix);
        let out_path = unique_file_path(&dir, &stem, ext);
        save_dynamic_image(&transformed, &out_path, fmt)?;
        created.push(out_path.to_string_lossy().to_string());
    }

    let primary = created.first().cloned();
    Ok(make_outcome(
        label.to_string(),
        created,
        primary,
        input_bytes,
        true,
        true,
    ))
}

fn strip_metadata(files: &[String]) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No image files provided.".to_string());
    }

    let input_bytes = sum_input_bytes(files);
    let mut created = Vec::with_capacity(files.len());

    for src_str in files {
        let src = Path::new(src_str);
        // Decoding through ImageReader -> DynamicImage strips EXIF/XMP/IPTC metadata chunks cleanly.
        let reader = image::ImageReader::open(src)
            .map_err(|e| format!("Failed to open {}: {e}", src.display()))?;
        let img = reader
            .decode()
            .map_err(|e| format!("Failed to decode {}: {e}", src.display()))?;
        let (fmt, ext) = source_image_format_and_ext(src);
        let (dir, stem) = resolve_output_dir_and_stem(src, "_clean");
        let out_path = unique_file_path(&dir, &stem, ext);
        save_dynamic_image(&img, &out_path, fmt)?;
        created.push(out_path.to_string_lossy().to_string());
    }

    let primary = created.first().cloned();
    Ok(make_outcome(
        "Metadata Stripped".to_string(),
        created,
        primary,
        input_bytes,
        true,
        true,
    ))
}

pub fn execute_processor(
    slice_id: &str,
    sub_option_id: Option<&str>,
    files: &[String],
) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No input files selected.".to_string());
    }

    match slice_id {
        "convert.png" => convert_images_format(files, ImageFormat::Png, "png", "Converted to PNG"),
        "convert.jpg" => convert_images_format(files, ImageFormat::Jpeg, "jpg", "Converted to JPG"),
        "convert.webp" => convert_images_format(files, ImageFormat::WebP, "webp", "Converted to WebP"),
        "convert.ico" => convert_images_format(files, ImageFormat::Ico, "ico", "Converted to ICO"),
        "convert.pdf" => {
            if files.iter().all(|f| is_word_file(Path::new(f))) {
                convert_word_files_to_pdf(files)
            } else {
                images_to_pdf(files)
            }
        }
        "convert.txt" => convert_word_files_to_txt(files),
        "convert.merge_pdf" => merge_pdfs(files),
        "convert.extract_pages" => extract_pdf_pages(files),
        "tools.compress" => compress_images(files, sub_option_id),
        "tools.resize" => resize_images(files, sub_option_id),
        "tools.rotate" => rotate_images(files, sub_option_id),
        "tools.strip_metadata" => strip_metadata(files),
        _ => Err(format!("Unknown processor action: {slice_id}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "extwheel_test_{name}_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_sample_png(path: &Path, w: u32, h: u32) {
        let mut img = RgbaImage::new(w, h);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgba([(x % 255) as u8, (y % 255) as u8, 128, 255]);
        }
        DynamicImage::ImageRgba8(img)
            .save_with_format(path, ImageFormat::Png)
            .unwrap();
    }

    #[test]
    fn non_destructive_auto_increment_and_clipboard_routing() {
        let dir = make_temp_dir("naming");
        let p0 = unique_file_path(&dir, "photo", "png");
        assert_eq!(p0.file_name().unwrap(), "photo.png");
        fs::write(&p0, b"a").unwrap();

        let p1 = unique_file_path(&dir, "photo", "png");
        assert_eq!(p1.file_name().unwrap(), "photo_1.png");
        fs::write(&p1, b"b").unwrap();

        let p2 = unique_file_path(&dir, "photo", "png");
        assert_eq!(p2.file_name().unwrap(), "photo_2.png");

        let d0 = unique_dir_path(&dir, "doc_pages");
        assert_eq!(d0.file_name().unwrap(), "doc_pages");
        fs::create_dir_all(&d0).unwrap();
        let d1 = unique_dir_path(&dir, "doc_pages");
        assert_eq!(d1.file_name().unwrap(), "doc_pages_1");

        let clip = std::env::temp_dir()
            .join("ExtWheel")
            .join("clipboard_capture.png");
        assert!(is_clipboard_capture_path(&clip));
        let (clip_dir, clip_stem) = resolve_output_dir_and_stem(&clip, "");
        assert!(clip_stem.starts_with("clipboard_"));
        assert_eq!(clip_dir, desktop_dir());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_conversions_and_tools_work_end_to_end() {
        let dir = make_temp_dir("images");
        let src = dir.join("sample.png");
        write_sample_png(&src, 640, 480);
        let src_str = src.to_string_lossy().to_string();

        for (slice, expected_ext) in [
            ("convert.jpg", "jpg"),
            ("convert.webp", "webp"),
            ("convert.ico", "ico"),
            ("convert.pdf", "pdf"),
        ] {
            let outcome = execute_processor(slice, None, &[src_str.clone()]).unwrap();
            assert_eq!(outcome.created_paths.len(), 1);
            let out_path = Path::new(&outcome.created_paths[0]);
            assert!(out_path.exists(), "missing output for {slice}");
            assert_eq!(out_path.extension().unwrap(), expected_ext);
            assert!(outcome.can_undo && outcome.can_reveal);
        }

        // Verify ICO dimensions = 256x256
        let ico_out = dir.join("sample.ico");
        let ico_img = image::open(&ico_out).unwrap();
        assert_eq!(ico_img.dimensions(), (256, 256));

        // Tools: Compress, Resize, Rotate, Strip Metadata
        let comp = execute_processor("tools.compress", Some("under_500kb"), &[src_str.clone()]).unwrap();
        assert!(fs::metadata(&comp.created_paths[0]).unwrap().len() <= 500_000);

        let res_50 = execute_processor("tools.resize", Some("50_percent"), &[src_str.clone()]).unwrap();
        assert_eq!(image::open(&res_50.created_paths[0]).unwrap().dimensions(), (320, 240));

        let res_sq = execute_processor("tools.resize", Some("square_1024"), &[src_str.clone()]).unwrap();
        assert_eq!(image::open(&res_sq.created_paths[0]).unwrap().dimensions(), (1024, 1024));

        let rot = execute_processor("tools.rotate", Some("cw_90"), &[src_str.clone()]).unwrap();
        assert_eq!(image::open(&rot.created_paths[0]).unwrap().dimensions(), (480, 640));

        let clean = execute_processor("tools.strip_metadata", None, &[src_str]).unwrap();
        assert!(Path::new(&clean.created_paths[0]).exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_merge_and_extract_pages_preserve_all_pages() {
        let dir = make_temp_dir("pdfs");
        let img1 = dir.join("a.png");
        let img2 = dir.join("b.png");
        write_sample_png(&img1, 200, 150);
        write_sample_png(&img2, 300, 200);

        let pdf1 = execute_processor("convert.pdf", None, &[img1.to_string_lossy().to_string()])
            .unwrap()
            .created_paths
            .remove(0);
        let pdf2 = execute_processor("convert.pdf", None, &[img2.to_string_lossy().to_string()])
            .unwrap()
            .created_paths
            .remove(0);

        let merged = execute_processor("convert.merge_pdf", None, &[pdf1, pdf2]).unwrap();
        let merged_path = Path::new(&merged.created_paths[0]);
        assert!(merged_path.exists());
        let merged_doc = Document::load(merged_path).unwrap();
        assert_eq!(merged_doc.get_pages().len(), 2);

        let extracted =
            execute_processor("convert.extract_pages", None, &[merged.created_paths[0].clone()])
                .unwrap();
        let pages_dir = Path::new(&extracted.created_paths[0]);
        assert!(pages_dir.is_dir());
        let page_files: Vec<_> = fs::read_dir(pages_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(page_files.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn docx_text_extraction_handles_self_closing_tags_and_entities() {
        let dir = make_temp_dir("docx");
        let docx_path = dir.join("note.docx");
        {
            let file = File::create(&docx_path).unwrap();
            let mut zip = ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zip.start_file("word/document.xml", opts).unwrap();
            zip.write_all(
                br#"<?xml version="1.0"?><w:document><w:body><w:p><w:r><w:t>Hello &amp; </w:t><w:t/><w:t>World</w:t></w:r></w:p><w:p><w:r><w:t>Line 2</w:t></w:r></w:p></w:body></w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let outcome =
            execute_processor("convert.txt", None, &[docx_path.to_string_lossy().to_string()])
                .unwrap();
        let txt = fs::read_to_string(&outcome.created_paths[0]).unwrap();
        assert_eq!(txt, "Hello & World\nLine 2\n");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_compress_multiple_images_in_parallel() {
        let dir = make_temp_dir("batch_compress");
        let mut inputs = Vec::new();
        for name in ["one.png", "two.png", "three.png"] {
            let p = dir.join(name);
            write_sample_png(&p, 500, 400);
            inputs.push(p.to_string_lossy().to_string());
        }

        let outcome = execute_processor("tools.compress", Some("under_500kb"), &inputs).unwrap();
        assert_eq!(outcome.title, "Compressed 3 images");
        assert_eq!(outcome.created_paths.len(), 3);
        for out in &outcome.created_paths {
            let path = Path::new(out);
            assert!(path.exists());
            assert!(fs::metadata(path).unwrap().len() <= 500_000);
        }

        let undo_msg = execute_undo(outcome.undo_op.unwrap()).unwrap();
        assert_eq!(undo_msg, "Moved to Recycle Bin");
        for out in &outcome.created_paths {
            assert!(!Path::new(out).exists());
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
