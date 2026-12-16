use crate::processor::{
    current_date_ymd, format_size_delta, resolve_output_dir_and_stem, sum_input_bytes,
    sum_output_bytes, unique_file_path, ProcessOutcome, UndoOperation,
};
use std::borrow::Cow;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn zip_selection(files: &[String]) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No files or folders selected.".to_string());
    }

    let first_path = Path::new(&files[0]);
    let (dir, stem) = if files.len() == 1 {
        if first_path.is_dir() {
            let parent = first_path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let folder_name = first_path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("archive")
                .to_string();
            (parent, folder_name)
        } else {
            resolve_output_dir_and_stem(first_path, "")
        }
    } else {
        let parent = first_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        (parent, "archive".to_string())
    };
    let out_path = unique_file_path(&dir, &stem, "zip");

    let mut input_bytes: u64 = 0;
    for p in files {
        let path = Path::new(p);
        if path.is_dir() {
            for entry in WalkDir::new(path).into_iter().filter_map(|e| e.ok()) {
                if entry.file_type().is_file() {
                    input_bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
                }
            }
        } else {
            input_bytes += sum_input_bytes(&[p.clone()]);
        }
    }

    let zip_file =
        File::create(&out_path).map_err(|e| format!("Failed to create zip file: {e}"))?;
    let mut writer = ZipWriter::new(zip_file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut used_entries = HashSet::<String>::new();

    for item_str in files {
        let item_path = Path::new(item_str);
        let base_root = item_path.parent().unwrap_or(item_path);

        if item_path.is_dir() {
            for entry in WalkDir::new(item_path).into_iter().filter_map(|e| e.ok()) {
                let entry_path = entry.path();
                let rel = entry_path
                    .strip_prefix(base_root)
                    .unwrap_or(entry_path)
                    .to_string_lossy()
                    .replace('\\', "/");

                if entry.file_type().is_dir() {
                    if !rel.is_empty() {
                        let dir_name = if rel.ends_with('/') {
                            rel
                        } else {
                            format!("{rel}/")
                        };
                        if used_entries.insert(dir_name.clone()) {
                            writer
                                .add_directory(dir_name, options)
                                .map_err(|e| format!("Failed to add directory to zip: {e}"))?;
                        }
                    }
                } else if entry.file_type().is_file() && used_entries.insert(rel.clone()) {
                    writer
                        .start_file(rel, options)
                        .map_err(|e| format!("Failed to start zip entry: {e}"))?;
                    let mut f = File::open(entry_path)
                        .map_err(|e| format!("Failed to read {}: {e}", entry_path.display()))?;
                    std::io::copy(&mut f, &mut writer)
                        .map_err(|e| format!("Failed to write zip entry: {e}"))?;
                }
            }
        } else if item_path.is_file() {
            let raw_name = item_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            let mut entry_name = raw_name.clone();
            if !used_entries.insert(entry_name.clone()) {
                let stem = item_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("file");
                let ext = item_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("");
                for idx in 1..10_000 {
                    let candidate = if ext.is_empty() {
                        format!("{stem}_{idx}")
                    } else {
                        format!("{stem}_{idx}.{ext}")
                    };
                    if used_entries.insert(candidate.clone()) {
                        entry_name = candidate;
                        break;
                    }
                }
            }
            writer
                .start_file(entry_name, options)
                .map_err(|e| format!("Failed to start zip entry: {e}"))?;
            let mut f = File::open(item_path)
                .map_err(|e| format!("Failed to read {}: {e}", item_path.display()))?;
            std::io::copy(&mut f, &mut writer)
                .map_err(|e| format!("Failed to write zip entry: {e}"))?;
        }
    }

    writer
        .finish()
        .map_err(|e| format!("Failed to finalize zip archive: {e}"))?;

    let out_str = out_path.to_string_lossy().to_string();
    let out_bytes = sum_output_bytes(&[out_str.clone()]);
    let file_name = out_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive.zip");

    Ok(ProcessOutcome {
        kind: "success",
        title: "Created Zip Archive".to_string(),
        subtitle: format!(
            "{file_name} · {}",
            format_size_delta(input_bytes, out_bytes)
        ),
        created_paths: vec![out_str.clone()],
        primary_path: Some(out_str.clone()),
        can_undo: true,
        can_reveal: true,
        undo_op: Some(UndoOperation::TrashCreated(vec![out_str])),
    })
}

fn copy_paths_to_clipboard(files: &[String]) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No path to copy.".to_string());
    }

    let joined = files.join("\r\n");
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("Failed to open clipboard: {e}"))?;
    clipboard
        .set_text(joined)
        .map_err(|e| format!("Failed to copy path(s): {e}"))?;

    let subtitle = if files.len() == 1 {
        Path::new(&files[0])
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&files[0])
            .to_string()
    } else {
        format!("{} paths copied", files.len())
    };

    Ok(ProcessOutcome {
        kind: "success",
        title: "Copied Path".to_string(),
        subtitle,
        created_paths: Vec::new(),
        primary_path: None,
        can_undo: false,
        can_reveal: false,
        undo_op: None,
    })
}

fn copy_image_to_clipboard(files: &[String]) -> Result<ProcessOutcome, String> {
    let first = files
        .first()
        .ok_or_else(|| "No image file provided.".to_string())?;
    let path = Path::new(first);
    let rgba = image::open(path)
        .map_err(|e| format!("Failed to open image: {e}"))?
        .to_rgba8();
    let (width, height) = rgba.dimensions();

    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("Failed to open clipboard: {e}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: Cow::Owned(rgba.into_raw()),
        })
        .map_err(|e| format!("Failed to copy image to clipboard: {e}"))?;

    Ok(ProcessOutcome {
        kind: "success",
        title: "Copied Image".to_string(),
        subtitle: format!(
            "{} ({width}×{height})",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Image")
        ),
        created_paths: Vec::new(),
        primary_path: None,
        can_undo: false,
        can_reveal: false,
        undo_op: None,
    })
}

#[cfg(windows)]
fn run_winrt_ocr(png_bytes: &[u8]) -> Result<String, String> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    struct ComInitGuard {
        should_uninit: bool,
    }
    impl Drop for ComInitGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let should_uninit = if hr.is_ok() {
        true
    } else if hr == RPC_E_CHANGED_MODE {
        false
    } else {
        return Err(format!("Failed to initialize Windows Runtime COM: {hr:?}"));
    };
    let _guard = ComInitGuard { should_uninit };

    let stream = InMemoryRandomAccessStream::new()
        .map_err(|e| format!("Failed to create WinRT stream: {e}"))?;
    let writer = DataWriter::CreateDataWriter(&stream)
        .map_err(|e| format!("Failed to create WinRT DataWriter: {e}"))?;
    writer
        .WriteBytes(png_bytes)
        .map_err(|e| format!("Failed to write image bytes: {e}"))?;
    writer
        .StoreAsync()
        .map_err(|e| format!("Stream StoreAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("Stream store wait failed: {e}"))?;
    writer
        .FlushAsync()
        .map_err(|e| format!("Stream FlushAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("Stream flush wait failed: {e}"))?;
    let _ = writer.DetachStream();

    stream
        .Seek(0)
        .map_err(|e| format!("Failed to rewind stream: {e}"))?;

    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| format!("BitmapDecoder::CreateAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("BitmapDecoder wait failed: {e}"))?;

    let bitmap = decoder
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)
        .map_err(|e| format!("GetSoftwareBitmapConvertedAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("SoftwareBitmap decode failed: {e}"))?;

    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e| {
        format!("Windows OCR engine unavailable for current user profile languages: {e}")
    })?;

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("OcrEngine::RecognizeAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("OCR recognition failed: {e}"))?;

    if let Ok(lines) = result.Lines() {
        let count = lines.Size().unwrap_or(0);
        let mut collected = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(line) = lines.GetAt(i) {
                if let Ok(text) = line.Text() {
                    let s = text.to_string_lossy();
                    if !s.trim().is_empty() {
                        collected.push(s);
                    }
                }
            }
        }
        if !collected.is_empty() {
            return Ok(collected.join("\r\n"));
        }
    }

    let fallback = result
        .Text()
        .map_err(|e| format!("Failed to read OCR result text: {e}"))?
        .to_string_lossy();
    Ok(fallback)
}

#[cfg(not(windows))]
fn run_winrt_ocr(_png_bytes: &[u8]) -> Result<String, String> {
    Err("Windows OCR is only available on Windows.".to_string())
}

fn copy_text_via_ocr(files: &[String]) -> Result<ProcessOutcome, String> {
    let first = files
        .first()
        .ok_or_else(|| "No image file provided.".to_string())?;
    let img = image::open(Path::new(first))
        .map_err(|e| format!("Failed to open image for OCR: {e}"))?;

    let mut png_buf = Vec::new();
    img.write_to(&mut Cursor::new(&mut png_buf), image::ImageFormat::Png)
        .map_err(|e| format!("Failed to prepare image for OCR: {e}"))?;

    let extracted = run_winrt_ocr(&png_buf)?;
    let trimmed = extracted.trim();

    if trimmed.is_empty() {
        return Ok(ProcessOutcome {
            kind: "info",
            title: "No Text Detected".to_string(),
            subtitle: "No readable text found in image".to_string(),
            created_paths: Vec::new(),
            primary_path: None,
            can_undo: false,
            can_reveal: false,
            undo_op: None,
        });
    }

    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("Failed to open clipboard: {e}"))?;
    clipboard
        .set_text(trimmed.to_string())
        .map_err(|e| format!("Failed to copy OCR text to clipboard: {e}"))?;

    let char_count = trimmed.chars().count();
    let single_line: String = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let preview: String = if single_line.chars().count() > 48 {
        let head: String = single_line.chars().take(47).collect();
        format!("{head}…")
    } else {
        single_line
    };

    Ok(ProcessOutcome {
        kind: "success",
        title: format!("Copied {char_count} chars"),
        subtitle: preview,
        created_paths: Vec::new(),
        primary_path: None,
        can_undo: false,
        can_reveal: false,
        undo_op: None,
    })
}

#[derive(Debug, Clone)]
pub enum RenameMode<'a> {
    CustomBase(&'a str),
    DatePrefix,
    Slug,
    Sequential,
}

fn sanitize_custom_base(input: &str) -> Result<String, String> {
    let cleaned: String = input
        .chars()
        .filter(|&c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && c >= '\x20')
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim().to_string();
    if trimmed.is_empty() {
        return Err("Enter a valid name.".to_string());
    }

    let upper = trimmed.to_ascii_uppercase();
    let is_reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        return Err("Enter a valid name.".to_string());
    }

    Ok(trimmed)
}

fn slugify_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_dash = false;

    for ch in input.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_dash = false;
        } else if (lower.is_whitespace() || lower == '-' || lower == '_') && !prev_dash {
            if !out.is_empty() {
                out.push('-');
                prev_dash = true;
            }
        }
    }

    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "item".to_string()
    } else {
        trimmed
    }
}

fn build_renamed_name(
    path: &Path,
    mode: &RenameMode<'_>,
    custom_base: Option<&str>,
    date_prefix: &str,
    index: usize,
    total: usize,
    pad_width: usize,
) -> (String, String) {
    let is_dir = path.is_dir();
    let raw_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("item");

    if is_dir {
        let new_base = match mode {
            RenameMode::CustomBase(_) => {
                let base = custom_base.unwrap_or("item");
                if total == 1 {
                    base.to_string()
                } else {
                    format!("{base}_{index:0pad_width$}")
                }
            }
            RenameMode::Slug => slugify_segment(raw_name),
            RenameMode::Sequential => format!("{index:0pad_width$}_{raw_name}"),
            RenameMode::DatePrefix => format!("{date_prefix}_{raw_name}"),
        };
        return (new_base, String::new());
    }

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("file");
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");

    match mode {
        RenameMode::CustomBase(_) => {
            let base = custom_base.unwrap_or("file");
            let new_stem = if total == 1 {
                base.to_string()
            } else {
                format!("{base}_{index:0pad_width$}")
            };
            (new_stem, ext.to_string())
        }
        RenameMode::Slug => (slugify_segment(stem), ext.to_ascii_lowercase()),
        RenameMode::Sequential => (format!("{index:0pad_width$}_{stem}"), ext.to_string()),
        RenameMode::DatePrefix => (format!("{date_prefix}_{stem}"), ext.to_string()),
    }
}

fn join_name_ext(stem: &str, ext: &str) -> String {
    if ext.is_empty() {
        stem.to_string()
    } else {
        format!("{stem}.{ext}")
    }
}

pub fn rename_items(files: &[String], mode: RenameMode<'_>) -> Result<ProcessOutcome, String> {
    if files.is_empty() {
        return Err("No items selected to rename.".to_string());
    }

    let sanitized_custom = match &mode {
        RenameMode::CustomBase(raw) => Some(sanitize_custom_base(raw)?),
        _ => None,
    };

    let date_prefix = current_date_ymd();
    let total = files.len();
    let pad_width = 2.max(total.to_string().len());

    let mut batch_sources_lower = HashSet::<String>::with_capacity(total);
    let mut source_paths = Vec::with_capacity(total);
    for src_str in files {
        let src = PathBuf::from(src_str);
        if !src.exists() {
            return Err(format!("Source does not exist: {}", src.display()));
        }
        batch_sources_lower.insert(src.to_string_lossy().to_ascii_lowercase());
        source_paths.push(src);
    }

    let mut reserved_lower = HashSet::<String>::new();
    let mut planned: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(total);

    for (idx, src) in source_paths.iter().enumerate() {
        let parent = src
            .parent()
            .ok_or_else(|| format!("Invalid path: {}", src.display()))?;

        let (base_stem, ext) = build_renamed_name(
            src,
            &mode,
            sanitized_custom.as_deref(),
            &date_prefix,
            idx + 1,
            total,
            pad_width,
        );

        let mut candidate = parent.join(join_name_ext(&base_stem, &ext));
        let mut suffix_idx = 1usize;

        loop {
            let cand_lower = candidate.to_string_lossy().to_ascii_lowercase();
            let taken_by_batch = reserved_lower.contains(&cand_lower);
            let taken_on_disk = !batch_sources_lower.contains(&cand_lower) && candidate.exists();

            if !taken_by_batch && !taken_on_disk {
                reserved_lower.insert(cand_lower);
                break;
            }

            candidate = parent.join(join_name_ext(&format!("{base_stem}_{suffix_idx}"), &ext));
            suffix_idx += 1;
        }

        if candidate != *src {
            planned.push((src.clone(), candidate));
        }
    }

    if planned.is_empty() {
        return Ok(ProcessOutcome {
            kind: "info",
            title: "Names Unchanged".to_string(),
            subtitle: "Selected items already match target naming".to_string(),
            created_paths: Vec::new(),
            primary_path: None,
            can_undo: false,
            can_reveal: false,
            undo_op: None,
        });
    }

    let pid = std::process::id();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    // Phase 1: move each source to a unique sibling temp path so cross-item or case-only renames cannot collide.
    let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::with_capacity(planned.len());
    for (idx, (src, dst)) in planned.into_iter().enumerate() {
        let parent = src.parent().unwrap_or_else(|| Path::new("."));
        let mut tmp = parent.join(format!(".extwheel_rename_tmp_{pid}_{idx}_{nonce}"));
        let mut suffix = 0usize;
        while tmp.exists() {
            suffix += 1;
            tmp = parent.join(format!(".extwheel_rename_tmp_{pid}_{idx}_{nonce}_{suffix}"));
        }

        if let Err(err) = fs::rename(&src, &tmp) {
            for (orig_src, prev_tmp, _) in staged.into_iter().rev() {
                let _ = fs::rename(&prev_tmp, &orig_src);
            }
            return Err(format!("Failed to rename {}: {err}", src.display()));
        }
        staged.push((src, tmp, dst));
    }

    // Phase 2: move staged temp paths to their final destinations.
    let mut completed: Vec<(String, String)> = Vec::with_capacity(staged.len());
    for idx in 0..staged.len() {
        let (_, ref tmp, ref dst) = staged[idx];
        if let Err(err) = fs::rename(tmp, dst) {
            for (old_p, new_p) in completed.into_iter().rev() {
                let _ = fs::rename(Path::new(&new_p), Path::new(&old_p));
            }
            for (orig_src, rem_tmp, _) in staged.iter().skip(idx).rev() {
                if rem_tmp.exists() {
                    let _ = fs::rename(rem_tmp, orig_src);
                }
            }
            return Err(format!(
                "Failed to finalize rename to {}: {err}",
                dst.display()
            ));
        }
        completed.push((
            staged[idx].0.to_string_lossy().to_string(),
            dst.to_string_lossy().to_string(),
        ));
    }

    let first_new = completed.first().map(|(_, n)| n.clone());
    let first_name = first_new
        .as_deref()
        .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
        .unwrap_or("Done");

    let title = if completed.len() == 1 {
        "Renamed 1 item".to_string()
    } else {
        format!("Renamed {} items", completed.len())
    };

    let subtitle = match &mode {
        RenameMode::CustomBase(_) => first_name.to_string(),
        RenameMode::Slug => format!("Lowercase / Slug · {first_name}"),
        RenameMode::Sequential => format!("Sequential · {first_name}"),
        RenameMode::DatePrefix => format!("Date Prefix · {first_name}"),
    };

    Ok(ProcessOutcome {
        kind: "success",
        title,
        subtitle,
        created_paths: completed.iter().map(|(_, n)| n.clone()).collect(),
        primary_path: first_new,
        can_undo: true,
        can_reveal: true,
        undo_op: Some(UndoOperation::RestoreRenames(completed)),
    })
}

fn batch_rename_items(files: &[String], sub_option: Option<&str>) -> Result<ProcessOutcome, String> {
    match sub_option {
        Some(s) if s.starts_with("custom:") => {
            rename_items(files, RenameMode::CustomBase(&s["custom:".len()..]))
        }
        Some("slug") => rename_items(files, RenameMode::Slug),
        Some("sequential") => rename_items(files, RenameMode::Sequential),
        _ => rename_items(files, RenameMode::DatePrefix),
    }
}

fn unique_new_folder_path(parent: &Path) -> PathBuf {
    let first = parent.join("New Folder");
    if !first.exists() {
        return first;
    }
    for n in 2..10_000 {
        let candidate = parent.join(format!("New Folder ({n})"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join("New Folder (Grouped)")
}

fn group_into_new_folder(files: &[String]) -> Result<ProcessOutcome, String> {
    if files.len() < 2 {
        return Err("Select 2 or more items to group into a folder.".to_string());
    }

    let first = Path::new(&files[0]);
    let parent = first
        .parent()
        .ok_or_else(|| "Cannot determine parent directory.".to_string())?;
    let target_dir = unique_new_folder_path(parent);
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("Failed to create {}: {e}", target_dir.display()))?;

    let mut moved: Vec<(String, String)> = Vec::with_capacity(files.len());
    let mut reserved_names = HashSet::<String>::new();

    for src_str in files {
        let src = Path::new(src_str);
        if !src.exists() {
            for (orig, dst) in moved.into_iter().rev() {
                let _ = fs::rename(Path::new(&dst), Path::new(&orig));
            }
            let _ = fs::remove_dir(&target_dir);
            return Err(format!("Source does not exist: {}", src.display()));
        }

        let raw_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("item");

        let mut dst = target_dir.join(raw_name);
        if !reserved_names.insert(dst.to_string_lossy().to_ascii_lowercase()) || dst.exists() {
            let is_dir = src.is_dir();
            let stem = if is_dir {
                raw_name
            } else {
                src.file_stem().and_then(|s| s.to_str()).unwrap_or(raw_name)
            };
            let ext = if is_dir {
                ""
            } else {
                src.extension().and_then(|e| e.to_str()).unwrap_or("")
            };
            for idx in 1..10_000 {
                let name = join_name_ext(&format!("{stem}_{idx}"), ext);
                let cand = target_dir.join(name);
                if reserved_names.insert(cand.to_string_lossy().to_ascii_lowercase())
                    && !cand.exists()
                {
                    dst = cand;
                    break;
                }
            }
        }

        if let Err(err) = fs::rename(src, &dst) {
            for (orig, prev_dst) in moved.into_iter().rev() {
                let _ = fs::rename(Path::new(&prev_dst), Path::new(&orig));
            }
            let _ = fs::remove_dir(&target_dir);
            return Err(format!("Failed to move {}: {err}", src.display()));
        }

        moved.push((
            src.to_string_lossy().to_string(),
            dst.to_string_lossy().to_string(),
        ));
    }

    let folder_name = target_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("New Folder")
        .to_string();
    let folder_str = target_dir.to_string_lossy().to_string();

    Ok(ProcessOutcome {
        kind: "success",
        title: format!("Grouped {} items into {folder_name}", moved.len()),
        subtitle: parent
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&folder_str)
            .to_string(),
        created_paths: vec![folder_str.clone()],
        primary_path: Some(folder_str.clone()),
        can_undo: true,
        can_reveal: true,
        undo_op: Some(UndoOperation::UngroupFolder {
            folder_path: folder_str,
            moved_items: moved,
        }),
    })
}

#[cfg(windows)]
fn set_wallpaper_win32(path: &Path) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER,
    };

    let abs = fs::canonicalize(path)
        .map_err(|e| format!("Failed to resolve wallpaper path: {e}"))?;
    let abs_str = abs.to_string_lossy();
    let clean_str = abs_str.strip_prefix(r"\\?\").unwrap_or(&abs_str);
    let wide: Vec<u16> = Path::new(clean_str)
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| format!("SystemParametersInfoW failed: {e}"))?;
    }

    Ok(())
}

#[cfg(not(windows))]
fn set_wallpaper_win32(_path: &Path) -> Result<(), String> {
    Err("Wallpaper setting is only supported on Windows.".to_string())
}

fn set_as_wallpaper(files: &[String]) -> Result<ProcessOutcome, String> {
    let first = files
        .first()
        .ok_or_else(|| "No image file provided.".to_string())?;
    let src = Path::new(first);

    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    // Windows SystemParametersInfoW reliably accepts BMP/JPG/PNG; transcode WebP/ICO/TIFF to PNG first.
    let target_path = if matches!(ext.as_deref(), Some("png" | "jpg" | "jpeg" | "bmp")) {
        src.to_path_buf()
    } else {
        let base = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join("ExtWheel");
        fs::create_dir_all(&base)
            .map_err(|e| format!("Failed to create wallpaper cache dir: {e}"))?;
        let cached = base.join("wallpaper.png");
        let img = image::open(src)
            .map_err(|e| format!("Failed to decode image for wallpaper: {e}"))?;
        img.save_with_format(&cached, image::ImageFormat::Png)
            .map_err(|e| format!("Failed to save wallpaper cache: {e}"))?;
        cached
    };

    set_wallpaper_win32(&target_path)?;

    Ok(ProcessOutcome {
        kind: "success",
        title: "Wallpaper Updated".to_string(),
        subtitle: src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Image")
            .to_string(),
        created_paths: Vec::new(),
        primary_path: None,
        can_undo: false,
        can_reveal: false,
        undo_op: None,
    })
}

pub fn execute_action(
    slice_id: &str,
    sub_option_id: Option<&str>,
    files: &[String],
) -> Result<ProcessOutcome, String> {
    match slice_id {
        "actions.zip" => zip_selection(files),
        "actions.copy_path" => copy_paths_to_clipboard(files),
        "actions.copy_image" => copy_image_to_clipboard(files),
        "actions.copy_text" => copy_text_via_ocr(files),
        "actions.batch_rename" => batch_rename_items(files, sub_option_id),
        "actions.group_folder" => group_into_new_folder(files),
        "actions.set_wallpaper" => set_as_wallpaper(files),
        _ => Err(format!("Unknown action: {slice_id}")),
    }
}

#[cfg(any(windows, test))]
fn sanitize_explorer_select_path(path: &str) -> Result<String, String> {
    if path.is_empty()
        || path.contains('"')
        || path.chars().any(|c| (c as u32) < 0x20)
    {
        return Err("Invalid path for Explorer selection.".to_string());
    }

    let p = Path::new(path);
    if !p.exists() {
        return Err(format!("Path does not exist: {}", p.display()));
    }

    let canonical = fs::canonicalize(p)
        .map_err(|e| format!("Failed to resolve path {}: {e}", p.display()))?;
    let canonical_str = canonical.to_string_lossy();
    let clean = canonical_str.strip_prefix(r"\\?\").unwrap_or(&canonical_str);
    Ok(clean.to_string())
}

#[cfg(windows)]
pub fn reveal_in_explorer(path: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let clean = sanitize_explorer_select_path(path)?;
    Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{clean}\""))
        .spawn()
        .map_err(|e| format!("Failed to open Explorer: {e}"))?;
    Ok(())
}

#[cfg(not(windows))]
pub fn reveal_in_explorer(_path: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processor::execute_undo;
    use std::time::{SystemTime, UNIX_EPOCH};
    use zip::ZipArchive;

    fn make_temp_dir(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "extwheel_action_test_{label}_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn zip_handles_dot_named_folders_and_duplicate_filenames() {
        let root = make_temp_dir("zip");
        let sub_a = root.join("sub_a");
        let sub_b = root.join("sub_b");
        let dot_folder = root.join("my.project");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();
        fs::create_dir_all(&dot_folder).unwrap();

        let f_a = sub_a.join("readme.txt");
        let f_b = sub_b.join("readme.txt");
        fs::write(&f_a, b"first").unwrap();
        fs::write(&f_b, b"second").unwrap();
        fs::write(dot_folder.join("main.rs"), b"fn main() {}").unwrap();

        let multi = execute_action(
            "actions.zip",
            None,
            &[
                f_a.to_string_lossy().to_string(),
                f_b.to_string_lossy().to_string(),
            ],
        )
        .unwrap();
        let archive_file = File::open(&multi.created_paths[0]).unwrap();
        let archive = ZipArchive::new(archive_file).unwrap();
        assert_eq!(archive.len(), 2);

        let folder_zip = execute_action(
            "actions.zip",
            None,
            &[dot_folder.to_string_lossy().to_string()],
        )
        .unwrap();
        assert!(folder_zip.created_paths[0].ends_with("my.project.zip"));

        trash::delete_all(&multi.created_paths).unwrap();
        assert!(!Path::new(&multi.created_paths[0]).exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn batch_rename_modes_and_undo() {
        let root = make_temp_dir("rename");
        let f1 = root.join("My Photo (1).PNG");
        let f2 = root.join("Draft Notes.txt");
        fs::write(&f1, b"1").unwrap();
        fs::write(&f2, b"2").unwrap();
        let inputs = vec![
            f1.to_string_lossy().to_string(),
            f2.to_string_lossy().to_string(),
        ];

        // 1. Slug rename + undo
        let slug_out = execute_action("actions.batch_rename", Some("slug"), &inputs).unwrap();
        assert_eq!(slug_out.title, "Renamed 2 items");
        assert!(root.join("my-photo-1.png").exists());
        assert!(root.join("draft-notes.txt").exists());
        assert!(!f1.exists() && !f2.exists());

        let undo_msg = execute_undo(slug_out.undo_op.unwrap()).unwrap();
        assert_eq!(undo_msg, "Restored original names");
        assert!(f1.exists() && f2.exists());

        // 2. Date prefix rename + undo
        let date_prefix = current_date_ymd();
        let date_out =
            execute_action("actions.batch_rename", Some("date_prefix"), &inputs).unwrap();
        assert!(root.join(format!("{date_prefix}_My Photo (1).PNG")).exists());
        assert!(root.join(format!("{date_prefix}_Draft Notes.txt")).exists());
        execute_undo(date_out.undo_op.unwrap()).unwrap();
        assert!(f1.exists() && f2.exists());

        // 3. Sequential rename + undo
        let seq_out = execute_action("actions.batch_rename", Some("sequential"), &inputs).unwrap();
        assert!(root.join("01_My Photo (1).PNG").exists());
        assert!(root.join("02_Draft Notes.txt").exists());
        execute_undo(seq_out.undo_op.unwrap()).unwrap();
        assert!(f1.exists() && f2.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn custom_base_batch_rename_preserves_extensions_handles_collisions_and_undoes() {
        let root = make_temp_dir("custom_rename");
        let f1 = root.join("IMG_100.jpg");
        let f2 = root.join("IMG_200.PNG");
        fs::write(&f1, b"pic1").unwrap();
        fs::write(&f2, b"pic2").unwrap();
        let inputs = vec![
            f1.to_string_lossy().to_string(),
            f2.to_string_lossy().to_string(),
        ];

        // 1. Multi-file custom base name + undo
        let out = rename_items(&inputs, RenameMode::CustomBase("vacation")).unwrap();
        assert_eq!(out.title, "Renamed 2 items");
        assert_eq!(out.subtitle, "vacation_01.jpg");
        assert!(root.join("vacation_01.jpg").exists());
        assert!(root.join("vacation_02.PNG").exists());
        assert!(!f1.exists() && !f2.exists());

        let undo_msg = execute_undo(out.undo_op.unwrap()).unwrap();
        assert_eq!(undo_msg, "Restored original names");
        assert!(f1.exists() && f2.exists());
        assert!(!root.join("vacation_01.jpg").exists());
        assert!(!root.join("vacation_02.PNG").exists());

        // 2. Collision avoidance when vacation_01.jpg already exists on disk
        let existing_blocker = root.join("vacation_01.jpg");
        fs::write(&existing_blocker, b"keep-existing").unwrap();
        let collision_out = rename_items(&inputs, RenameMode::CustomBase("vacation")).unwrap();
        assert!(root.join("vacation_01_1.jpg").exists());
        assert!(root.join("vacation_02.PNG").exists());
        assert_eq!(fs::read(&existing_blocker).unwrap(), b"keep-existing");

        execute_undo(collision_out.undo_op.unwrap()).unwrap();
        assert!(f1.exists() && f2.exists());
        assert_eq!(fs::read(&existing_blocker).unwrap(), b"keep-existing");

        // 3. Single-file custom rename + undo
        let single_file = root.join("draft.pdf");
        fs::write(&single_file, b"pdf").unwrap();
        let single_out = rename_items(
            &[single_file.to_string_lossy().to_string()],
            RenameMode::CustomBase("final_report"),
        )
        .unwrap();
        assert_eq!(single_out.title, "Renamed 1 item");
        assert!(root.join("final_report.pdf").exists());
        assert!(!single_file.exists());
        execute_undo(single_out.undo_op.unwrap()).unwrap();
        assert!(single_file.exists());

        // 4. Rejects empty/invalid custom names
        assert!(rename_items(&inputs, RenameMode::CustomBase("   ")).is_err());
        assert!(rename_items(&inputs, RenameMode::CustomBase("<>:*")).is_err());
        assert!(rename_items(&inputs, RenameMode::CustomBase("CON")).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn group_into_new_folder_and_undo() {
        let root = make_temp_dir("group");
        let existing = root.join("New Folder");
        fs::create_dir_all(&existing).unwrap();

        let a = root.join("alpha.txt");
        let b = root.join("beta.txt");
        let sub = root.join("sub");
        fs::write(&a, b"a").unwrap();
        fs::write(&b, b"b").unwrap();
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("nested.txt"), b"n").unwrap();

        let inputs = vec![
            a.to_string_lossy().to_string(),
            b.to_string_lossy().to_string(),
            sub.to_string_lossy().to_string(),
        ];

        let outcome = execute_action("actions.group_folder", None, &inputs).unwrap();
        assert_eq!(outcome.title, "Grouped 3 items into New Folder (2)");
        let created_folder = root.join("New Folder (2)");
        assert!(created_folder.join("alpha.txt").exists());
        assert!(created_folder.join("beta.txt").exists());
        assert!(created_folder.join("sub").join("nested.txt").exists());
        assert!(!a.exists() && !b.exists() && !sub.exists());

        let undo_msg = execute_undo(outcome.undo_op.unwrap()).unwrap();
        assert_eq!(undo_msg, "Restored items");
        assert!(a.exists() && b.exists() && sub.join("nested.txt").exists());
        assert!(!created_folder.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn explorer_select_path_sanitizes_and_validates() {
        let root = make_temp_dir("reveal");
        let file = root.join("item.txt");
        fs::write(&file, b"ok").unwrap();

        let clean = sanitize_explorer_select_path(&file.to_string_lossy()).unwrap();
        assert!(!clean.starts_with(r"\\?\"));
        assert!(Path::new(&clean).exists());

        assert!(sanitize_explorer_select_path("").is_err());
        assert!(sanitize_explorer_select_path("C:\\foo\"bar.txt").is_err());
        assert!(sanitize_explorer_select_path("C:\\foo\nbar.txt").is_err());
        assert!(sanitize_explorer_select_path(&root.join("missing.txt").to_string_lossy()).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
