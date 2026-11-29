use super::{HttpError, HttpResult, MAX_UPLOAD};
use axum::extract::Multipart;
use excel_workbench::model::*;
use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
};
use tokio::io::AsyncWriteExt;

const UPLOAD_EXTENSIONS: &[&str] = &["xlsx", "xls", "csv", "json", "gfrcfg"];

pub fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= 255
        && !name.chars().any(|c| c.is_control() || "/\\:".contains(c))
}

fn has_extension(path: &Path, allowed: &[&str]) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            allowed
                .iter()
                .any(|candidate| ext.eq_ignore_ascii_case(candidate))
        })
}

pub async fn upload(root: &Path, folder: bool, mut body: Multipart) -> HttpResult<Vec<String>> {
    fn multipart_error(error: axum::extract::multipart::MultipartError) -> HttpError {
        let message = if error.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE {
            "一次最多上传 500 MB，请分批添加"
        } else {
            "上传中断或格式异常，请重新选择文件"
        };
        HttpError(error.status(), AppError::new("UPLOAD", message))
    }

    let staging = tempfile::tempdir_in(root).map_err(AppError::from)?;
    let mut paths = Vec::new();
    let mut folder_name = None;
    let mut total = 0;
    while let Some(mut field) = body.next_field().await.map_err(multipart_error)? {
        let encoded = field
            .file_name()
            .filter(|_| field.name() == Some("file"))
            .ok_or_else(|| AppError::new("UPLOAD", "无法识别上传的文件名"))?;
        let name = percent_encoding::percent_decode_str(encoded)
            .decode_utf8()
            .map_err(|_| AppError::new("UPLOAD", "文件名不是有效的 UTF-8"))?;
        let parts = name.split('/').collect::<Vec<_>>();
        if parts.len() > 32
            || !parts.iter().all(|part| safe_name(part))
            || (folder && parts.len() < 2)
            || (!folder && parts.len() != 1)
        {
            return Err(AppError::new("PATH", "上传文件的名称或目录无效").into());
        }
        let relative = if folder {
            let top = folder_name.get_or_insert_with(|| parts[0].to_owned());
            if top != parts[0] {
                return Err(AppError::new("UPLOAD", "请一次选择一个文件夹").into());
            }
            parts.iter().collect::<PathBuf>()
        } else {
            // Two dropped files can share a basename. Give each its own input location.
            PathBuf::from(paths.len().to_string()).join(name.as_ref())
        };
        if !has_extension(&relative, UPLOAD_EXTENSIONS) {
            return Err(AppError::new("FORMAT", "只支持表格或汇格配置文件").into());
        }
        if paths.len() >= 10000 {
            return Err(AppError::new("LIMIT", "一次最多上传 10000 个文件，请分批添加").into());
        }
        let path = staging.path().join(relative);
        tokio::fs::create_dir_all(path.parent().unwrap())
            .await
            .map_err(AppError::from)?;
        let mut file = tokio::fs::File::create_new(&path)
            .await
            .map_err(AppError::from)?;
        while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
            total += chunk.len();
            if total > MAX_UPLOAD {
                return Err(AppError::new("LIMIT", "一次最多上传 500 MB，请分批添加").into());
            }
            file.write_all(&chunk).await.map_err(AppError::from)?;
        }
        file.flush().await.map_err(AppError::from)?;
        paths.push(path_string(&path));
    }
    if paths.is_empty() {
        return Err(AppError::new("UPLOAD", "请选择要上传的文件").into());
    }
    let kept = staging.keep();
    Ok(folder_name.map_or(paths, |name| vec![path_string(&kept.join(name))]))
}

fn scoped(path: &Path, root: &Path) -> Result<PathBuf> {
    let outside = || AppError::new("PATH", "只能访问当前汇格工作区里的文件");
    let below = path.strip_prefix(root).map_err(|_| outside())?;
    if below.as_os_str().is_empty()
        || !below
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(outside());
    }
    let resolved = path
        .canonicalize()
        .map_err(|_| AppError::new("NOT_FOUND", "文件已移除，请重新选择"))?;
    if resolved == root || !resolved.starts_with(root) {
        return Err(outside());
    }
    Ok(resolved)
}

pub fn input(root: &Path, path: &str, extensions: &[&str], directory: bool) -> Result<PathBuf> {
    let path = scoped(Path::new(path), root)?;
    if !(directory && path.is_dir() || path.is_file() && has_extension(&path, extensions)) {
        return Err(AppError::new("FORMAT", "请选择此操作支持的文件类型"));
    }
    Ok(path)
}

#[derive(Serialize)]
pub struct Download {
    pub token: String,
    pub name: String,
}

pub fn new_download(root: &Path, name: &str, extensions: &[&str]) -> Result<PathBuf> {
    if !safe_name(name) || !has_extension(Path::new(name), extensions) {
        return Err(AppError::new("PATH", "下载文件名或扩展名无效"));
    }
    let dir = root.join(id());
    fs::create_dir(&dir)?;
    Ok(dir.join(name))
}

pub fn download_ref(path: &Path) -> Download {
    Download {
        token: path
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        name: path.file_name().unwrap().to_string_lossy().into_owned(),
    }
}

pub fn download_path(root: &Path, token: &str, name: &str) -> Result<PathBuf> {
    if !safe_name(name)
        || !has_extension(
            Path::new(name),
            &["xlsx", "csv", "zip", "json", "png", "gfrcfg"],
        )
        || token.len() != 32
        || !token.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err(AppError::new("PATH", "下载地址无效"));
    }
    let path = scoped(&root.join(token).join(name), root)?;
    if !path.is_file() {
        return Err(AppError::new("NOT_FOUND", "下载文件不存在"));
    }
    Ok(path)
}

pub fn split_files(root: &Path, directory: &str) -> Result<Vec<PathBuf>> {
    let path = scoped(Path::new(directory), root)?;
    let mut files = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file() && has_extension(&path, &["xlsx", "csv"]) {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

pub fn archive(path: &Path, files: Vec<PathBuf>) -> Result<()> {
    if files.is_empty() {
        return Err(AppError::new("NOT_FOUND", "没有可下载的文件"));
    }
    let zip_error = |e: zip::result::ZipError| AppError::new("ZIP", e.to_string());
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    let mut zip = zip::ZipWriter::new(temp.as_file_mut());
    let mut used = HashSet::new();
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy();
        let mut entry = name.to_string();
        let mut number = 2;
        while !used.insert(entry.to_lowercase()) {
            entry = format!("{number}/{name}");
            number += 1;
        }
        let mut source = fs::File::open(&file)?;
        let options = zip::write::SimpleFileOptions::default()
            .large_file(source.metadata()?.len() >= (1 << 31))
            .compression_method(if has_extension(&file, &["csv"]) {
                zip::CompressionMethod::Deflated
            } else {
                zip::CompressionMethod::Stored
            });
        zip.start_file(entry, options).map_err(zip_error)?;
        std::io::copy(&mut source, &mut zip)?;
    }
    zip.finish().map_err(zip_error)?;
    temp.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}
