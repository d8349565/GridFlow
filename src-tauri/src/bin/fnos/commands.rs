use super::{files, Workbench};
use excel_workbench::{model::*, rename::*, rename_config, split::*};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const TABLE: &[&str] = &["xlsx", "xls", "csv"];
const EXCEL: &[&str] = &["xlsx", "xls"];
const RESULTS: &[&str] = &["xlsx", "csv"];

#[derive(Serialize)]
pub struct Reply {
    data: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    download: Option<files::Download>,
}

// Only explicitly named engine operations are exposed. Arguments use the existing UI's IPC shape.
macro_rules! dispatch {
    ($name:expr, $args:expr, $($command:literal ($($field:ident: $ty:ty),* $(,)?) => $action:expr),+ $(,)?) => {
        match $name {
            $($command => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Args { $($field: $ty),* }
                let Args { $($field),* } = serde_json::from_value($args)
                    .map_err(|e| AppError::new("REQUEST", format!("请求参数无效：{e}")))?;
                serde_json::to_value($action?)?
            }),+
            _ => return Err(AppError::new("NOT_FOUND", "飞牛版不支持此操作")),
        }
    };
}

pub fn dispatch(workspace: &Workbench, name: &str, args: Value) -> Result<Reply> {
    let core = &workspace.core;
    let renamer = &workspace.rename;
    let split = &workspace.split;
    if !matches!(name, "workspace" | "unlock" | "lock") {
        core.guard()?;
    }
    let input = |path: &str, extensions: &[&str], directory| {
        files::input(&workspace.uploads, path, extensions, directory)
    };
    let inputs = |paths: Vec<String>, extensions: &[&str], directory| {
        paths
            .into_iter()
            .map(|path| input(&path, extensions, directory).map(|path| files::path_string(&path)))
            .collect::<Result<Vec<_>>>()
    };
    let mut download = None;
    let mut output = |name: &str, extensions: &[&str]| {
        let path = files::new_download(&workspace.exports, name, extensions)?;
        download = Some(files::download_ref(&path));
        Ok::<_, AppError>(path)
    };

    let data = dispatch!(name, args,
        "workspace"() => core.snapshot(),
        "save_draft"(rules: RuleSet, active_sheet_id: Option<String>) => core.save_draft(rules, active_sheet_id),
        "import_files"(paths: Vec<String>) => core.import_files(inputs(paths, TABLE, true)?),
        "import_progress"() => core.import_progress(),
        "cancel_import"() => core.cancel_import(),
        "load_sample_files"() => core.load_sample_files(),
        "preview_sheet"(sheet_id: String, offset: usize, limit: usize, header_row: Option<usize>) =>
            core.preview_sheet(&sheet_id, offset, limit, header_row),
        "preview_appearance"(sheet_id: String, offset: usize, limit: usize) => core.preview_appearance(&sheet_id, offset, limit),
        "available_columns"(rules: RuleSet) => core.available_columns(&rules),
        "input_columns"(rules: RuleSet) => core.input_columns(&rules),
        "suggestions"(rules: RuleSet) => core.suggestions(&rules),
        "preview_rules"(rules: RuleSet) => core.preview_rules(rules),
        "submit_task"(rules: RuleSet) => core.submit(rules),
        "retry_task"(task_id: String) => core.retry(&task_id),
        "cancel_task"(task_id: String) => core.cancel(&task_id),
        "tasks"() => core.tasks(),
        "query_dataset"(query: DatasetQuery) => core.query(query),
        "distinct_values"(query: DatasetQuery, key: String, offset: usize) => core.distinct_values(query, key, offset),
        "aggregate"(spec: PivotSpec) => core.aggregate(spec, Some(2000)),
        "issues"(dataset_id: String, offset: usize) => core.issues(&dataset_id, offset),
        "save_scheme"(name: String, rules: RuleSet) => core.save_scheme(name, rules),
        "rename_scheme"(scheme_id: String, name: String) => core.rename_scheme(&scheme_id, name),
        "apply_scheme"(scheme_id: String, rules: RuleSet) => core.apply_scheme(&scheme_id, rules),
        "import_scheme"(path: String) => core.import_scheme(files::path_string(&input(&path, &["json"], false)?)),
        "export_scheme"(scheme_id: String, path: String) =>
            core.export_scheme(scheme_id, files::path_string(&output(&path, &["json"])?)),
        "import_results"(paths: Vec<String>) => core.import_results(inputs(paths, TABLE, false)?),
        "export_dataset"(query: DatasetQuery, path: String) => core.export_dataset(query, files::path_string(&output(&path, RESULTS)?)),
        "export_analysis"(spec: PivotSpec, path: String) => core.export_analysis(spec, files::path_string(&output(&path, RESULTS)?)),
        "export_workbook"(queries: Vec<DatasetQuery>, path: String) => core.export_workbook(queries, files::path_string(&output(&path, &["xlsx"])?)),
        "export_batch"(ids: Vec<String>, format: String) => {
            let path = output("汇总结果合集.zip", &["zip"])?;
            core.export_batch(ids, files::path_string(path.parent().unwrap()), Some(files::path_string(&path)), format)
        },
        "save_image"(path: String, bytes: Vec<u8>, dataset_id: Option<String>) => {
            if let Some(ref id) = dataset_id { core.dataset(id)?; }
            let file = output(&path, &["png"])?;
            let saved = core.save_image(files::path_string(&file), bytes)?;
            if let Some(id) = dataset_id { core.record_export(&id, &file)?; }
            Ok::<_, AppError>(saved)
        },
        "delete_items"(kind: String, ids: Vec<String>) => core.delete_items(&kind, &ids),
        "unlock"(password: String) => core.unlock(&Zeroizing::new(password)),
        "set_password"(password: String, current_password: String) =>
            core.set_password(&Zeroizing::new(password), &Zeroizing::new(current_password)),
        "lock"() => core.lock(),
        "disk_usage"() => core.disk_usage(),

        "split_import"(path: String) => split.import_file(core, &files::path_string(&input(&path, TABLE, false)?)),
        "split_source_page"(sheet_id: String, offset: usize, limit: usize) => split.source_page(core, &sheet_id, offset, limit),
        "split_use_sheet"(sheet_id: String, range: SheetRange) => split.use_sheet(core, &sheet_id, range),
        "split_prepare"(request: SplitRequest, edits: Vec<SplitEdit>) => split.prepare(core, request, edits, SplitOutput {
            directory: files::path_string(&workspace.splits),
            new_folder: true,
            folder_name: id(),
        }),
        "split_page"(plan_id: String, group_id: Option<String>, offset: usize, limit: usize, sorts: Vec<Sort>) =>
            split.page(core, &plan_id, group_id.as_deref(), offset, limit, sorts),
        "split_execute"(plan_id: String) => split.execute(core, &plan_id),
        "split_progress"() => Ok::<_, AppError>(split.progress()),
        "split_cancel"() => { split.cancel(); Ok::<_, AppError>(()) },
        "split_download"(directory: String) => {
            let paths = files::split_files(&workspace.splits, &directory)?;
            files::archive(&output("拆分结果.zip", &["zip"])?, paths)
        },

        "rename_presets"() => rename_config::presets(core),
        "rename_save_preset"(preset_id: Option<String>, name: String, rules: RenameRules) => rename_config::save_preset(core, preset_id, &name, &rules),
        "rename_load_preset"(preset_id: String) => rename_config::load_preset(core, &preset_id),
        "rename_import_preset"(path: String, password: String) => rename_config::import_preset(core, &input(&path, &["gfrcfg"], false)?, &Zeroizing::new(password)),
        "rename_save_config"(path: String, password: String, rules: RenameRules) =>
            rename_config::save(&output(&path, &["gfrcfg"])?, &Zeroizing::new(password), &rules),
        "rename_load_config"(path: String, password: String) => rename_config::load(&input(&path, &["gfrcfg"], false)?, &Zeroizing::new(password)),
        "rename_save_draft"(rules: RenameRules) => rename_config::save_draft(&core.root, &rules),
        "rename_load_draft"() => rename_config::load_draft(&core.root),
        "rename_files"() => Ok::<_, AppError>(renamer.files()),
        "rename_scan"(paths: Vec<String>, recursive: bool) => renamer.scan(inputs(paths, EXCEL, true)?, recursive),
        "rename_sheet_names"(file_id: String) => renamer.sheet_names(&file_id),
        "rename_page"(file_id: String, sheet: String, offset: usize, limit: usize, column_offset: Option<usize>) =>
            renamer.page_window(&file_id, &sheet, offset, limit, column_offset.unwrap_or(0)),
        "rename_live"(file_id: String, rules: RenameRules) => renamer.live(&file_id, &rules),
        "rename_prepare"(ids: Vec<String>, rules: RenameRules) => renamer.prepare_to(ids, rules, RenameOutput::default()),
        "rename_execute"(plan_id: String) => renamer.execute(&plan_id, &core.root),
        "rename_progress"() => Ok::<_, AppError>(renamer.progress()),
        "rename_cancel"() => { renamer.cancel(); Ok::<_, AppError>(()) },
        "rename_latest"() => renamer.latest(&core.root),
        "rename_undo"(run_id: String) => renamer.undo(&run_id, &core.root),
        "rename_export"(plan: RenamePlan, path: String) => renamer.export(&plan, &output(&path, &["xlsx"])?),
        "rename_download"(run_id: String) => {
            let plan = renamer.latest(&core.root)?.filter(|plan| plan.id == run_id)
                .ok_or_else(|| AppError::new("STALE", "处理记录已更新，请打开上次记录"))?;
            let paths = plan.rows.iter().filter_map(|row| {
                let path = match row.state.as_str() {
                    "renamed" => Path::new(&row.path).with_file_name(&row.new_name),
                    "unchanged" => PathBuf::from(&row.path),
                    _ => return None,
                };
                Some(input(&files::path_string(&path), EXCEL, false))
            }).collect::<Result<Vec<_>>>()?;
            files::archive(&output("重命名结果.zip", &["zip"])?, paths)
        },
    );
    Ok(Reply { data, download })
}
