use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use oneasr_core::engine::local::LocalEngineProvider;
use oneasr_core::engine::{EngineProvider, TranscribeRequest};
use oneasr_core::i18n;
use oneasr_core::media::slice_wav;
use oneasr_core::task::{TaskKind, WorkStore};
use oneasr_core::{
    AsrStage, AvailableLanguages, DownloadHandle, DownloadOutcome, GroupLookup, HotwordRun,
    HotwordStore, ModelId, ModelKind, ProcessExportOptions, Settings, StageClock, StageUpdate,
    TaskTiming, download_model, ffmpeg_source, process_media_file_with_export, resolve_app_root,
};
use serde_json::json;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();

    let ui_lang = match env::var("ONEASR_UI_LANG").ok().as_deref() {
        Some(code) if code.eq_ignore_ascii_case("zh") => i18n::UiLang::Zh,
        Some(code) if code.eq_ignore_ascii_case("en") => i18n::UiLang::En,
        _ => i18n::detect_system_lang(),
    };
    oneasr_core::i18n::set_ui_lang(ui_lang);

    if args.len() >= 2 && (args[1] == "--version" || args[1] == "version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let args = expand_equals(&args);

    if args.len() < 2 || is_help(&args[1]) {
        print_help();
        return if args.len() < 2 {
            ExitCode::from(2)
        } else {
            ExitCode::SUCCESS
        };
    }

    let (cmd, rest) = if args[1].starts_with('-') {
        ("transcribe", &args[1..])
    } else {
        (args[1].as_str(), &args[2..])
    };

    let result = match cmd {
        "transcribe" | "run" | "pipeline" => cmd_transcribe(rest),
        "asr-chunk" | "chunk" => cmd_asr_chunk(rest),
        "align" => cmd_align(rest),
        "transcript" => cmd_transcript(rest),
        "render" => cmd_render(rest),
        "download" => cmd_download(rest),
        "status" => cmd_status(rest),
        "probe" => cmd_probe(rest),
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        other => {
            eprintln!("{}", i18n::cli_unknown_command(other));
            print_help();
            Err(2)
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => ExitCode::from(code as u8),
    }
}

fn print_help() {
    eprintln!("{}", i18n::cli_help());
}

fn cmd_transcribe(args: &[String]) -> Result<(), i32> {
    run_transcribe(args)
}

fn run_transcribe(args: &[String]) -> Result<(), i32> {
    if flag(args, "--help") || flag(args, "-h") {
        print_help();
        return Ok(());
    }
    validate_flags(args, &TRANSCRIBE_FLAGS)?;
    let events_json = events_json_arg(args)?;
    let mut events = StageEvents::new(events_json, Vec::new());
    let input = require_arg(args, "--input").map_err(|e| fail_event(&events, &e.1, e.0))?;
    let app_root = parse_app_root(args).map_err(|e| fail_event(&events, &e.1, e.0))?;

    let data_root = pin_data_root(args, &app_root).map_err(|e| fail_event(&events, &e.1, e.0))?;
    let language = arg(args, "--language").unwrap_or_else(|| "zh".into());
    let chunk_seconds: u32 = arg_parse(args, "--chunk-seconds")?.unwrap_or(60);
    let backend = backend_arg(args)?;
    let max_new_tokens = arg_parse::<usize>(args, "--max-new-tokens")?;
    let asr_batch = match arg(args, "--batch") {
        None => None,
        Some(raw) => match raw.parse::<usize>() {
            Ok(n) if (oneasr_core::ASR_BATCH_MIN..=oneasr_core::ASR_BATCH_MAX).contains(&n) => {
                Some(n)
            }
            _ => {
                return Err(fail_event(&events, &i18n::cli_batch_invalid(), 2));
            }
        },
    };
    let output_copy = arg(args, "--output").map(PathBuf::from);
    let words_json = arg(args, "--words-json").map(PathBuf::from);
    let want_txt = flag(args, "--txt");
    let want_vtt = flag(args, "--vtt");
    let want_ass = flag(args, "--ass");
    let want_lrc = flag(args, "--lrc");
    let no_srt = flag(args, "--no-srt");
    let timeline = timeline_requested(args);
    let script = script_arg(args).map_err(|e| fail_event(&events, &e.1, e.0))?;
    let asr_dir_flag = arg(args, "--asr-model-dir").map(PathBuf::from);
    let aligner_dir_flag = arg(args, "--aligner-model-dir").map(PathBuf::from);
    let hotword_group = arg(args, "--hotword-group");
    let hotword_words = arg(args, "--hotwords");
    let sensevoice_model_dir = arg(args, "--sensevoice-model-dir").map(PathBuf::from);
    let output_dir = arg(args, "--output-dir").map(PathBuf::from);
    let save_next_to_source = flag(args, "--save-next-to-source");
    let clean_mode = flag(args, "--clean-mode");
    let no_native_timestamps = flag(args, "--no-native-timestamps");
    let subtitle_preset = match arg(args, "--preset") {
        None => None,
        Some(raw) if matches!(raw.as_str(), "short" | "standard" | "loose") => Some(raw),
        Some(raw) => {
            return Err(fail_event(&events, &i18n::cli_preset_unknown(&raw), 2));
        }
    };

    let input_path = PathBuf::from(&input);
    if !input_path.is_file() {
        return Err(fail_event(
            &events,
            &i18n::cli_input_not_found(&input_path),
            1,
        ));
    }
    ensure_ffmpeg(&app_root).map_err(|e| fail_event(&events, &e.1, e.0))?;

    let (saved, settings_found) = load_model_settings();

    let mut settings = Settings {
        language,
        ..Settings::default()
    };

    settings.chunk_target_seconds = chunk_seconds;
    settings.backend = backend;
    if let Some(n) = max_new_tokens {
        settings.max_new_tokens = n;
    }
    if let Some(n) = asr_batch {
        settings.asr_batch = n;
    }
    settings.output_txt = want_txt;
    settings.output_vtt = want_vtt;
    settings.output_ass = want_ass;
    settings.output_lrc = want_lrc;
    settings.output_srt = !no_srt;
    if let Some(preset) = subtitle_preset {
        settings.subtitle_length_preset = preset;
    }
    if no_srt && !want_txt && !want_vtt && !want_ass && !want_lrc && !settings.output_json {
        eprintln!("{}", i18n::cli_no_srt_warning());
    }
    if let Some(s) = script {
        settings.text_script = s;
    }

    let asr_override = match arg(args, "--asr").as_deref() {
        None => None,
        Some(raw) => match parse_asr_arg(raw) {
            Some(id) => Some(id),
            None => {
                return Err(fail_event(&events, &i18n::cli_asr_unknown(raw), 2));
            }
        },
    };

    let aligner_override = match arg(args, "--aligner").as_deref() {
        None => None,
        Some(raw) => match parse_aligner_arg(raw) {
            Some(id) => Some(id),
            None => {
                return Err(fail_event(&events, &i18n::cli_aligner_unknown(raw), 2));
            }
        },
    };

    if settings_found {
        apply_saved_model_config(&mut settings, &saved);
        if let Some(pick) = asr_override {
            settings.asr_model = choose_saved_asr(&saved, pick).as_str().into();
        }
        if let Some(id) = aligner_override {
            let base = settings.selected_asr_id().asr_base();
            settings.set_asr_timing(base, oneasr_core::settings::AsrTiming::Aligner(id));
        }

        settings.output_dir = oneasr_core::paths::output_dir_under(&data_root);
        settings.save_next_to_source = false;
    } else {
        apply_app_root_paths(
            &mut settings,
            &app_root,
            &data_root,
            asr_override,
            aligner_override,
        );
    }
    if flag(args, "--output-json") {
        settings.output_json = true;
    }
    if flag(args, "--beautify") {
        settings.subtitle_beautify = true;
    }
    if clean_mode {
        settings.set_clean_mode_for(settings.selected_asr_id(), true);
    }
    apply_vad_refine_flags(&mut settings, args);
    if no_native_timestamps {
        let base = settings.selected_asr_id().asr_base();
        let aligner = ModelId::try_parse_aligner(&settings.aligner_model)
            .unwrap_or_else(ModelId::default_aligner);
        settings.set_asr_timing(base, oneasr_core::settings::AsrTiming::Aligner(aligner));
    }
    apply_output_flags(&mut settings, output_dir, save_next_to_source);

    if hotword_group.is_some() || hotword_words.is_some() {
        let store = load_hotwords_or_warn();
        settings.hotword_run = resolve_cli_hotwords(
            &store,
            settings.selected_asr_id(),
            hotword_group.as_deref(),
            hotword_words.as_deref(),
            &settings.language,
            i18n::ui_lang(),
        )?;
    }
    settings.normalize();
    if settings_found {
        pin_saved_active_dirs(&mut settings);
    }
    if let Some(dir) = asr_dir_flag {
        let id = ModelId::parse_asr(&settings.asr_model);
        settings.asr_model = id.as_str().into();
        settings.asr_dirs.insert(id.as_str().into(), dir.clone());
        settings.asr_model_dir = dir;
    }
    if let Some(dir) = aligner_dir_flag {
        let id = settings
            .effective_aligner()
            .unwrap_or_else(ModelId::default_aligner);
        settings.set_model_dir(id, dir);
    }

    if let Some(dir) = sensevoice_model_dir {
        settings.sensevoice_model_dir = dir;
    }
    if let Err(e) = settings.can_start() {
        return Err(fail_event(&events, &e.to_string(), 1));
    }

    eprintln!("{}", i18n::cli_transcribe_banner());
    eprintln!("{}", i18n::cli_kv(i18n::CLI_KV_INPUT, &input_path));
    eprintln!("{}", i18n::cli_kv(i18n::CLI_KV_APP, &app_root));
    eprintln!("{}", i18n::cli_kv(i18n::CLI_KV_DATA, &data_root));
    eprintln!(
        "{}",
        i18n::cli_kv(i18n::CLI_KV_ASR, &settings.asr_model_dir)
    );
    eprintln!(
        "{}",
        i18n::cli_kv(i18n::CLI_KV_ALIGN, &settings.aligner_model_dir)
    );
    eprintln!(
        "{}",
        i18n::cli_kv(i18n::CLI_KV_OUTPUT, &settings.srt_target_dir(&input_path))
    );
    if let Some(run) = &settings.hotword_run {
        eprintln!("{}", i18n::cli_hotword_run(run.word_count()));

        if !settings.supports_hotwords_for(&settings.language) {
            eprintln!(
                "{}",
                i18n::cli_warn(&i18n::cli_hotwords_language_skipped(&settings.language))
            );
        }
    }
    eprintln!(
        "{} {}",
        i18n::cli_run_flags_decode(
            &settings.language,
            // 打印实际生效的分段时长：模型自带值优先，
            // 直接打全局值会和实际跑的段长对不上。
            settings.chunk_target_seconds_of(settings.selected_asr_id()),
            &settings.backend,
            settings.max_new_tokens,
            settings.asr_batch_clamped(),
        ),
        i18n::cli_run_flags_output(
            settings.output_srt,
            settings.output_txt,
            settings.text_script_choice().label(i18n::ui_lang()),
        ),
    );

    let media_name = input_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| input_path.display().to_string());

    let export = ProcessExportOptions {
        words_json: words_json.clone(),

        timeline_json: timeline,

        timeline_cache: None,
    };

    events.plan = transcribe_stage_plan(&settings, &export);
    let mut clock = StageClock::new();
    let t0 = Instant::now();
    let mut last_stage_line: Option<String> = None;
    let mut sink = |update: StageUpdate| {
        clock.note(&update);
        events.note(&update);
        if let Some(w) = &update.warning {
            eprintln!("{}", i18n::cli_warn(w));
        }
        let label = if let Some(status) = &update.status {
            status.clone()
        } else if update.stage == AsrStage::Burning
            && let Some((done, total)) = update.audio
            && total > 0.0
        {
            let pct = ((done / total).clamp(0.0, 0.99) * 100.0).round() as u32;
            format!("{} · {pct}%", update.label(i18n::ui_lang()))
        } else {
            update.label(i18n::ui_lang())
        };
        if last_stage_line.as_deref() != Some(label.as_str()) {
            last_stage_line = Some(label.clone());
            eprintln!("{}", i18n::cli_stage(&label));
        }
    };
    let result = process_media_file_with_export(
        &input_path,
        &media_name,
        &settings,
        &data_root,
        &mut sink,
        export,
    );

    let mut work = WorkStore::inspect(&data_root, &input_path, TaskKind::Transcribe, &settings);
    let timing = work
        .as_ref()
        .map(oneasr_core::accumulated_timing)
        .unwrap_or_else(|| clock.finish());
    let wall = t0.elapsed();

    match result {
        Ok(primary) => {
            if let Some(w) = work.as_mut() {
                w.finish();
            }
            eprintln!("{}", i18n::cli_ok_output(&primary));
            if let Some(dst) = output_copy {
                if let Some(parent) = dst.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(e) = std::fs::copy(&primary, &dst) {
                    let message = e.to_string();
                    eprintln!("{}", i18n::cli_copy_failed(&message));

                    events.finish(&timing);
                    events.error(&i18n::cli_copy_failed(&message), false);
                    return Err(1);
                }
                eprintln!("{}", i18n::cli_copied(&dst));
            }
            let outputs = sibling_outputs(&primary, &settings, timeline, words_json.as_deref());
            if let Some(wj) = words_json {
                eprintln!("{}", i18n::cli_words_written(&wj));
            }
            eprintln!(
                "{}",
                i18n::cli_timing(wall.as_secs_f64(), timing.total_ms, timing.stages.len())
            );
            for s in &timing.stages {
                eprintln!(
                    "{}",
                    i18n::cli_stage_row(
                        s.stage.label(i18n::ui_lang()),
                        &oneasr_core::format_process_ms(s.elapsed_ms)
                    )
                );
            }
            events.finish(&timing);
            events.done(&primary, &outputs);
            Ok(())
        }
        Err(e) => {
            if let Some(w) = work.as_mut()
                && w.progress().is_none()
            {
                w.finish();
            }
            eprintln!("{}", i18n::cli_failed(wall.as_secs_f64(), &e.to_string()));
            for s in &timing.stages {
                eprintln!(
                    "{}",
                    i18n::cli_stage_row(
                        s.stage.label(i18n::ui_lang()),
                        &oneasr_core::format_process_ms(s.elapsed_ms)
                    )
                );
            }
            events.finish(&timing);
            events.error(
                &e.to_string(),
                matches!(e, oneasr_core::asr::AsrError::Cancelled),
            );
            Err(1)
        }
    }
}

fn events_json_arg(args: &[String]) -> Result<bool, i32> {
    let raw = args
        .iter()
        .find_map(|a| a.strip_prefix("--events="))
        .map(str::to_string)
        .or_else(|| arg(args, "--events"));
    if raw.is_none() && flag(args, "--events") {
        eprintln!("{}", i18n::cli_missing_required("--events"));
        return Err(2);
    }
    match raw.as_deref() {
        None => Ok(false),
        Some(v) if v.eq_ignore_ascii_case("json") => Ok(true),
        Some(v) => {
            eprintln!("{}", i18n::cli_events_unknown(v));
            Err(2)
        }
    }
}

fn script_arg(args: &[String]) -> Result<Option<String>, CliError> {
    match arg(args, "--script") {
        None => Ok(None),
        Some(raw) if matches!(raw.as_str(), "original" | "simplified" | "traditional") => {
            Ok(Some(raw))
        }
        Some(raw) => Err((2, i18n::cli_script_unknown(&raw))),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StageProgress {
    index: usize,

    total: usize,

    pct: u32,
}

fn stage_progress(plan: &[AsrStage], stage: AsrStage) -> Option<StageProgress> {
    let index = plan.iter().position(|s| *s == stage)? + 1;
    let total = plan.len();
    let pct = ((index as f64 / total as f64) * 100.0).round() as u32;
    Some(StageProgress { index, total, pct })
}

/// 压制阶段在 `done` 前一律从阶段起点按音频秒数插值并封顶 99%，
/// 包括尚无音频秒数的首帧与未知时长任务，避免刚进入压制就误报 100%。
fn stage_progress_for(
    plan: &[AsrStage],
    stage: AsrStage,
    audio: Option<(f64, f64)>,
) -> Option<StageProgress> {
    let mut progress = stage_progress(plan, stage)?;
    if stage == AsrStage::Burning {
        let within = audio
            .filter(|&(_, t)| t.is_finite() && t > 0.0)
            .map(|(done, total_sec)| (done / total_sec).clamp(0.0, 0.99))
            .unwrap_or(0.0);
        let scaled = (((progress.index - 1) as f64 + within) / progress.total as f64) * 100.0;
        progress.pct = (scaled.floor() as u32).min(99);
    }
    Some(progress)
}

/// 进度条的阶段表直接读管线的计划，不再自己判断一遍。
fn transcribe_stage_plan(settings: &Settings, export: &ProcessExportOptions) -> Vec<AsrStage> {
    oneasr_core::PipelinePlan::for_transcribe(settings, export)
        .stages()
        .to_vec()
}

fn align_stage_plan() -> Vec<AsrStage> {
    oneasr_core::PipelinePlan::for_transcript()
        .stages()
        .to_vec()
}

fn chunk_mark(chunk: Option<(usize, usize)>) -> Option<(usize, usize)> {
    match chunk {
        Some((cur, total)) if total > 1 => Some((cur, total)),
        _ => None,
    }
}

fn stage_event(
    stage: AsrStage,
    progress: StageProgress,
    chunk: Option<(usize, usize)>,
    audio: Option<(f64, f64)>,
) -> serde_json::Value {
    let mut value = json!({
        "event": "stage",
        "key": stage.key(),
        "label": stage.label(i18n::ui_lang()),
        "index": progress.index,
        "total": progress.total,
        "pct": progress.pct,
    });
    if let Some((cur, total)) = chunk_mark(chunk) {
        value["chunk"] = json!(cur);
        value["chunkTotal"] = json!(total);
    }
    if let Some((done_sec, total_sec)) = audio.filter(|&(_, total)| total > 0.0) {
        value["audioDoneSec"] = json!(done_sec);
        value["audioTotalSec"] = json!(total_sec);
    }
    value
}

fn timing_events(timing: &TaskTiming) -> Vec<serde_json::Value> {
    let mut events: Vec<serde_json::Value> = timing
        .stages
        .iter()
        .map(|s| {
            json!({
                "event": "timing",
                "key": s.stage.key(),
                "label": s.stage.label(i18n::ui_lang()),
                "ms": s.elapsed_ms,
            })
        })
        .collect();
    events.push(json!({ "event": "total", "ms": timing.total_ms }));
    events
}

fn done_event(output: &Path, others: &[PathBuf]) -> serde_json::Value {
    let primary = output.display().to_string();
    let mut outputs = vec![primary.clone()];
    for path in others {
        let s = path.display().to_string();
        if s != primary && !outputs.contains(&s) {
            outputs.push(s);
        }
    }
    json!({ "event": "done", "output": primary, "outputs": outputs })
}

/// 成功时在主产物同目录凑齐本次启用的全部产物路径，供 done 事件一次性列全。
/// 只收真实存在的文件，避免上一轮残留文件冒充本次产物。
fn sibling_outputs(
    primary: &Path,
    settings: &Settings,
    include_timeline: bool,
    words_json: Option<&Path>,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let (Some(dir), Some(stem)) = (primary.parent(), primary.file_stem()) {
        let stem = stem.to_string_lossy();
        let named = |ext: &str| dir.join(format!("{stem}.{ext}"));
        if settings.output_txt {
            paths.push(named("txt"));
        }
        if settings.output_vtt {
            paths.push(named("vtt"));
        }
        if settings.output_ass {
            paths.push(named("ass"));
        }
        if settings.output_lrc {
            paths.push(named("lrc"));
        }
        if settings.output_json {
            paths.push(named("json"));
        }
        if include_timeline {
            paths.push(named("timeline.json"));
        }
    }
    if let Some(words) = words_json {
        paths.push(words.to_path_buf());
    }
    paths.retain(|p| p.is_file() && p != primary);
    paths
}

fn error_event(message: &str, cancelled: bool) -> serde_json::Value {
    json!({ "event": "error", "message": message, "cancelled": cancelled })
}

type StageCursor = Option<(AsrStage, Option<(usize, usize)>, Option<(f64, f64)>)>;

fn stage_note(
    plan: &mut Vec<AsrStage>,
    last: StageCursor,
    update: &StageUpdate,
) -> (Option<serde_json::Value>, StageCursor) {
    let mark = chunk_mark(update.chunk);
    let audio_mark = update.audio.filter(|&(_, total)| total > 0.0);
    if let Some((stage, prev_chunk, prev_audio)) = last
        && stage == update.stage
        && (mark.is_none() || mark == prev_chunk)
        && (audio_mark.is_none() || audio_mark == prev_audio)
    {
        return (None, last);
    }
    if !plan.contains(&update.stage) {
        plan.push(update.stage);
    }
    let event = stage_progress_for(plan, update.stage, audio_mark)
        .map(|progress| stage_event(update.stage, progress, mark, audio_mark));
    (event, Some((update.stage, mark, audio_mark)))
}

/// 早期失败的统一出口：人读消息进 stderr，events 开着时同一条进 stdout 的 error 事件。
fn fail_event(events: &StageEvents, message: &str, code: i32) -> i32 {
    eprintln!("{message}");
    events.error(message, false);
    code
}

struct StageEvents {
    enabled: bool,
    plan: Vec<AsrStage>,
    last: StageCursor,
}

impl StageEvents {
    fn new(enabled: bool, plan: Vec<AsrStage>) -> Self {
        Self {
            enabled,
            plan,
            last: None,
        }
    }

    fn note(&mut self, update: &StageUpdate) {
        if !self.enabled {
            return;
        }
        let (event, next) = stage_note(&mut self.plan, self.last, update);
        self.last = next;
        if let Some(event) = event {
            println!("{event}");
        }
    }

    fn finish(&self, timing: &TaskTiming) {
        if !self.enabled {
            return;
        }
        for event in timing_events(timing) {
            println!("{event}");
        }
    }

    fn done(&self, output: &Path, others: &[PathBuf]) {
        if !self.enabled {
            return;
        }
        println!("{}", done_event(output, others));
    }

    fn error(&self, message: &str, cancelled: bool) {
        if !self.enabled {
            return;
        }
        println!("{}", error_event(message, cancelled));
    }
}

fn cmd_status(args: &[String]) -> Result<(), i32> {
    if flag(args, "--help") || flag(args, "-h") {
        print_help();
        return Ok(());
    }
    validate_flags(args, &STATUS_FLAGS)?;
    let app_root = parse_app_root(args).map_err(report_err)?;

    let data_root = pin_data_root(args, &app_root).map_err(report_err)?;
    let want_json = flag(args, "--json");
    let asr_pick = match arg(args, "--asr").as_deref() {
        None => None,
        Some(raw) => match parse_asr_arg(raw) {
            Some(pick) => Some(pick),
            None => {
                eprintln!("{}", i18n::cli_asr_unknown(raw));
                return Err(2);
            }
        },
    };
    let asr_dir_flag = arg(args, "--asr-model-dir").map(PathBuf::from);
    let aligner_dir_flag = arg(args, "--aligner-model-dir").map(PathBuf::from);

    let (mut settings, report) = Settings::load_with_report();

    i18n::set_ui_lang(settings.resolved_ui_language());
    if let Some(pick) = asr_pick {
        let id = if report.found {
            choose_saved_asr(&settings, pick)
        } else {
            pick.primary()
        };
        settings.asr_model = id.as_str().into();
    }
    apply_status_overrides(&mut settings, args)?;

    if report.found {
        settings.normalize();

        pin_saved_active_dirs(&mut settings);
    } else {
        settings = resolve_status_paths(settings, &app_root, &data_root, asr_pick);
    }

    if let Some(dir) = asr_dir_flag {
        let id = ModelId::parse_asr(&settings.asr_model);
        settings.asr_model = id.as_str().into();
        settings.asr_dirs.insert(id.as_str().into(), dir.clone());
        settings.asr_model_dir = dir;
    }
    if let Some(dir) = aligner_dir_flag {
        let id = settings
            .effective_aligner()
            .unwrap_or_else(ModelId::default_aligner);
        settings.set_model_dir(id, dir);
    }

    let mut report = status_report(
        &settings,
        &app_root,
        &data_root,
        &oneasr_core::paths::models_root(),
    );

    if flag(args, "--transcript") {
        report.can_start_reason = settings.can_start_transcript().err();
    }

    if want_json {
        println!("{}", report.to_json());
    } else {
        print_status_human(&report);
    }
    Ok(())
}

fn apply_status_overrides(settings: &mut Settings, args: &[String]) -> Result<(), i32> {
    if let Some(language) = arg(args, "--language") {
        settings.language = language;
    }

    if let Some(raw) = arg(args, "--aligner") {
        match parse_aligner_arg(&raw) {
            Some(id) => {
                let base = settings.selected_asr_id().asr_base();
                settings.set_asr_timing(base, oneasr_core::settings::AsrTiming::Aligner(id));
            }
            None => {
                eprintln!("{}", i18n::cli_aligner_unknown(&raw));
                return Err(2);
            }
        }
    }
    if flag(args, "--txt") {
        settings.output_txt = true;
    }
    if flag(args, "--vtt") {
        settings.output_vtt = true;
    }
    if flag(args, "--ass") {
        settings.output_ass = true;
    }
    if flag(args, "--lrc") {
        settings.output_lrc = true;
    }
    if flag(args, "--no-srt") {
        settings.output_srt = false;
    }
    if flag(args, "--output-json") {
        settings.output_json = true;
    }
    if flag(args, "--beautify") {
        settings.subtitle_beautify = true;
    }
    if flag(args, "--clean-mode") {
        settings.set_clean_mode_for(settings.selected_asr_id(), true);
    }
    if flag(args, "--no-native-timestamps") {
        let base = settings.selected_asr_id().asr_base();
        let aligner = ModelId::try_parse_aligner(&settings.aligner_model)
            .unwrap_or_else(ModelId::default_aligner);
        settings.set_asr_timing(base, oneasr_core::settings::AsrTiming::Aligner(aligner));
    }

    let hotword_group = arg(args, "--hotword-group");
    let hotword_words = arg(args, "--hotwords");
    if hotword_group.is_some() || hotword_words.is_some() {
        let store = load_hotwords_or_warn();
        settings.hotword_run = resolve_cli_hotwords(
            &store,
            settings.selected_asr_id(),
            hotword_group.as_deref(),
            hotword_words.as_deref(),
            &settings.language,
            i18n::ui_lang(),
        )?;
    }
    Ok(())
}

fn resolve_status_paths(
    mut settings: Settings,
    app_root: &Path,
    data_root: &Path,
    asr_override: Option<AsrPick>,
) -> Settings {
    settings.asr_dirs.clear();
    settings.aligner_dirs.clear();
    let asr = asr_override.unwrap_or(AsrPick::Exact(settings.selected_asr_id()));
    let aligner = settings
        .effective_aligner()
        .unwrap_or_else(ModelId::default_aligner);
    apply_app_root_paths(&mut settings, app_root, data_root, Some(asr), Some(aligner));
    settings.normalize();
    settings
}

struct ModelSlot {
    id: String,
    dir: PathBuf,
    ready: bool,

    error: Option<String>,
}

struct CatalogEntry {
    id: &'static str,
    roles: Vec<&'static str>,
    dir: PathBuf,
    ready: bool,
}

struct StatusReport {
    version: &'static str,
    app_root: PathBuf,
    data_root: PathBuf,
    models_root: PathBuf,
    output_dir: PathBuf,
    backend: String,
    language: String,

    ui_language: &'static str,

    media_exts: Vec<&'static str>,

    transcript_exts: Vec<&'static str>,
    asr: ModelSlot,
    aligner: ModelSlot,
    sensevoice: ModelSlot,
    catalog: Vec<CatalogEntry>,
    uses_native_timestamps: bool,
    available_languages: AvailableLanguages,

    can_start_reason: Option<String>,
}

impl StatusReport {
    fn can_start_ok(&self) -> bool {
        self.can_start_reason.is_none()
    }

    fn to_json(&self) -> serde_json::Value {
        fn slot(slot: &ModelSlot) -> serde_json::Value {
            json!({
                "id": slot.id,
                "dir": slot.dir.display().to_string(),
                "ready": slot.ready,
                "error": slot.error,
            })
        }
        json!({
            "version": self.version,
            "app_root": self.app_root.display().to_string(),
            "data_root": self.data_root.display().to_string(),
            "models_root": self.models_root.display().to_string(),
            "output_dir": self.output_dir.display().to_string(),
            "backend": self.backend,
            "language": self.language,
            "ui_language": self.ui_language,
            "uses_native_timestamps": self.uses_native_timestamps,
            "available_languages": {
                "ids": self.available_languages.ids,
                "supports_auto": self.available_languages.supports_auto,
            },
            "media_exts": self.media_exts,
            "transcript_exts": self.transcript_exts,
            "models": {
                "asr": slot(&self.asr),
                "aligner": slot(&self.aligner),
                "sensevoice": slot(&self.sensevoice),
            },
            "catalog": self
                .catalog
                .iter()
                .map(|entry| json!({
                    "id": entry.id,
                    "roles": entry.roles,
                    "dir": entry.dir.display().to_string(),
                    "ready": entry.ready,
                }))
                .collect::<Vec<_>>(),
            "can_start": {
                "ok": self.can_start_ok(),
                "reason": self.can_start_reason,
            },
        })
    }
}

fn status_report(
    settings: &Settings,
    app_root: &Path,
    data_root: &Path,
    models_root: &Path,
) -> StatusReport {
    let slot = |id: ModelId, dir: &Path| {
        let (ready, error) = ready_and_error(id, dir);
        ModelSlot {
            id: id.as_str().to_string(),
            dir: dir.to_path_buf(),
            ready,
            error,
        }
    };
    StatusReport {
        version: env!("CARGO_PKG_VERSION"),
        app_root: app_root.to_path_buf(),
        data_root: data_root.to_path_buf(),
        models_root: models_root.to_path_buf(),
        output_dir: settings.resolved_output_dir(),
        backend: settings.backend.clone(),
        language: settings.language.clone(),
        ui_language: settings.resolved_ui_language().setting_value(),

        media_exts: oneasr_core::media::supported_exts(),
        transcript_exts: oneasr_core::transcript::TRANSCRIPT_EXTS.to_vec(),
        asr: slot(settings.selected_asr_id(), &settings.asr_model_dir),
        aligner: slot(
            settings
                .effective_aligner()
                .unwrap_or_else(ModelId::default_aligner),
            &settings.aligner_model_dir,
        ),
        sensevoice: slot(
            ModelId::SenseVoiceSmall,
            &settings.resolved_sensevoice_model_dir(),
        ),
        catalog: ModelId::all()
            .map(|id| {
                let dir = models_root.join(id.as_str());
                CatalogEntry {
                    id: id.as_str(),
                    roles: id.roles().iter().map(|role| role.as_str()).collect(),
                    ready: check_model_dir(id, &dir).is_ok(),
                    dir,
                }
            })
            .collect(),
        uses_native_timestamps: settings.uses_native_timestamps(),
        available_languages: settings.available_languages(),
        can_start_reason: settings.can_start().err(),
    }
}

fn ready_and_error(id: ModelId, dir: &Path) -> (bool, Option<String>) {
    match check_model_dir(id, dir) {
        Ok(()) => (true, None),
        Err(error) => (false, Some(error)),
    }
}

fn status_model_rows(report: &StatusReport) -> Vec<(&'static str, &ModelSlot)> {
    let mut rows = vec![("asr", &report.asr), ("aligner", &report.aligner)];
    if report.sensevoice.id != report.asr.id {
        rows.push(("sensevoice", &report.sensevoice));
    }
    rows
}

fn print_status_human(report: &StatusReport) {
    println!("{}", i18n::cli_status_banner());
    println!("{}", i18n::cli_kv_str(i18n::CLI_KV_VERSION, report.version));
    println!("{}", i18n::cli_kv(i18n::CLI_KV_APP, &report.app_root));
    println!("{}", i18n::cli_kv(i18n::CLI_KV_DATA, &report.data_root));
    println!(
        "{}",
        i18n::cli_kv(i18n::CLI_KV_MODELS_ROOT, &report.models_root)
    );
    println!("{}", i18n::cli_kv(i18n::CLI_KV_OUTPUT, &report.output_dir));
    println!(
        "{}",
        i18n::cli_kv_str(i18n::CLI_KV_BACKEND, &report.backend)
    );
    println!(
        "{}",
        i18n::cli_kv_str(i18n::CLI_KV_LANGUAGE, &report.language)
    );
    println!(
        "{}",
        i18n::cli_kv_str(i18n::CLI_KV_UI_LANGUAGE, report.ui_language)
    );
    println!(
        "{}",
        i18n::cli_kv_str(
            i18n::CLI_KV_TIMESTAMPS,
            i18n::cli_timestamps_source(report.uses_native_timestamps),
        )
    );
    println!(
        "{}",
        i18n::cli_kv_str(i18n::CLI_KV_MEDIA_EXTS, &report.media_exts.join(", "))
    );
    println!("{}", i18n::cli_status_models_header());
    for (role, slot) in status_model_rows(report) {
        println!(
            "{}",
            i18n::cli_model_row(role, &slot.id, &slot.dir, slot.ready, slot.error.as_deref())
        );
    }
    println!("{}", i18n::cli_status_catalog_header());
    for entry in &report.catalog {
        println!(
            "{}",
            i18n::cli_catalog_row(&entry.roles.join("+"), entry.id, entry.ready)
        );
    }
    println!(
        "{}",
        i18n::cli_kv_str(
            i18n::CLI_KV_CAN_START,
            &i18n::cli_can_start_line(report.can_start_ok(), report.can_start_reason.as_deref()),
        )
    );
}

fn cmd_probe(args: &[String]) -> Result<(), i32> {
    if flag(args, "--help") || flag(args, "-h") {
        print_help();
        return Ok(());
    }
    validate_flags(args, &PROBE_FLAGS)?;
    let input = PathBuf::from(require_arg(args, "--input").map_err(report_err)?);
    let want_json = flag(args, "--json");

    let info = probe_info(&input).map_err(|error| {
        eprintln!("{}", i18n::cli_probe_failed(&input, &error));
        1
    })?;

    if want_json {
        println!("{}", info.to_json());
        return Ok(());
    }

    println!(
        "{}",
        i18n::cli_kv_str(i18n::CLI_KV_SIZE, &format!("{} B", info.size_bytes))
    );
    println!(
        "{}",
        i18n::cli_kv_str(
            i18n::CLI_KV_DURATION,
            &i18n::cli_probe_duration(info.duration_sec)
        )
    );
    println!(
        "{}",
        i18n::cli_kv_str(i18n::CLI_KV_KIND, info.kind.label(i18n::ui_lang()))
    );
    Ok(())
}

struct ProbeInfo {
    input: PathBuf,
    size_bytes: u64,
    duration_sec: Option<f64>,
    kind: oneasr_core::MediaKind,
}

impl ProbeInfo {
    fn to_json(&self) -> serde_json::Value {
        json!({
            "input": self.input.display().to_string(),
            "size_bytes": self.size_bytes,
            "duration_sec": self.duration_sec,
            "kind": self.kind.as_str(),
        })
    }
}

fn probe_info(path: &Path) -> Result<ProbeInfo, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    Ok(ProbeInfo {
        input: path.to_path_buf(),
        size_bytes: meta.len(),
        duration_sec: oneasr_core::media::probe_duration_sec(path),
        kind: oneasr_core::media::media_kind(path),
    })
}

fn cmd_asr_chunk(args: &[String]) -> Result<(), i32> {
    if flag(args, "--help") || flag(args, "-h") {
        print_help();
        return Ok(());
    }
    validate_flags(args, &ASR_CHUNK_FLAGS)?;
    let wav = PathBuf::from(require_arg(args, "--wav").map_err(report_err)?);
    let start: f32 = require_arg(args, "--start")
        .map_err(report_err)?
        .parse()
        .map_err(|_| {
            eprintln!("{}", i18n::cli_flag_not_number("--start"));
            2
        })?;
    let end: f32 = require_arg(args, "--end")
        .map_err(report_err)?
        .parse()
        .map_err(|_| {
            eprintln!("{}", i18n::cli_flag_not_number("--end"));
            2
        })?;
    if end <= start {
        eprintln!("{}", i18n::cli_end_before_start());
        return Err(2);
    }
    let language = arg(args, "--language").unwrap_or_else(|| "zh".into());
    let out = arg(args, "--out").map(PathBuf::from);
    let backend_s = backend_arg(args)?;
    let max_new_tokens = arg_parse::<usize>(args, "--max-new-tokens")?;
    let app_root = parse_app_root(args).map_err(report_err)?;
    let data_root = pin_data_root(args, &app_root).map_err(report_err)?;

    if !wav.is_file() {
        eprintln!("{}", i18n::cli_wav_not_found(&wav));
        return Err(1);
    }

    let mut settings = Settings {
        language,
        backend: backend_s.clone(),
        ..Settings::default()
    };
    if let Some(n) = max_new_tokens {
        settings.max_new_tokens = n;
    }

    let asr_override = match arg(args, "--asr").as_deref() {
        None => None,
        Some(raw) => match parse_asr_arg(raw) {
            Some(id) => Some(id),
            None => {
                eprintln!("{}", i18n::cli_asr_unknown(raw));
                return Err(2);
            }
        },
    };

    let clean_mode = flag(args, "--clean-mode");
    let (saved, settings_found) = load_model_settings();
    if settings_found {
        apply_saved_model_config(&mut settings, &saved);
        if let Some(pick) = asr_override {
            settings.asr_model = choose_saved_asr(&saved, pick).as_str().into();
        }
    } else {
        apply_app_root_paths(&mut settings, &app_root, &data_root, asr_override, None);
    }
    if clean_mode {
        settings.set_clean_mode_for(settings.selected_asr_id(), true);
    }
    settings.normalize();
    if settings_found {
        pin_saved_active_dirs(&mut settings);
    }

    let tmp = env::temp_dir().join(format!(
        "oneasr_dump_{}_{}_{}.wav",
        (start * 1000.0) as u32,
        (end * 1000.0) as u32,
        std::process::id()
    ));

    let tmp = TempFileGuard::new(tmp);
    slice_wav(&wav, start, end, tmp.path()).map_err(|e| {
        eprintln!("{}", i18n::cli_slice_failed(&e.to_string()));
        1
    })?;
    eprintln!(
        "{}",
        i18n::cli_slice_done(start, end, end - start, tmp.path())
    );

    let provider = LocalEngineProvider::from_settings(&settings).map_err(|e| {
        eprintln!("{}", i18n::load_asr_failed(&e.to_string()));
        1
    })?;
    let asr = provider.load_asr().map_err(|e| {
        eprintln!("{}", i18n::load_asr_failed(&e.to_string()));
        1
    })?;
    // 策略层只给规范语种键（zh / ja / auto…）；每个引擎自己映射成它那套方言。
    let force_lang = oneasr_core::lang::to_lang_key(&settings.language);
    let t0 = Instant::now();
    let report = asr
        .transcribe(TranscribeRequest {
            wav: tmp.path(),
            language: &force_lang,
            max_new_tokens: settings.max_new_tokens,
            context: None,
        })
        .map_err(|e| {
            eprintln!("{}", i18n::cli_transcribe_failed(&e.to_string()));
            1
        })?;
    let text = report.text.trim();
    let chars = text.chars().count();
    eprintln!(
        "{}",
        i18n::cli_chars(
            chars,
            report.raw_output.chars().count(),
            t0.elapsed().as_secs_f64()
        )
    );
    eprintln!("{}", i18n::t(i18n::CLI_ASR_TEXT_BEGIN));
    println!("{text}");
    eprintln!("{}", i18n::t(i18n::CLI_ASR_TEXT_END));

    if let Some(p) = out {
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&p, text.as_bytes()).map_err(|e| {
            eprintln!("{}", i18n::cli_write_failed(&e.to_string()));
            1
        })?;
        eprintln!("{}", i18n::cli_wrote(&p));
    }

    Ok(())
}

fn rendered_txt_body(sentences: &[oneasr_core::sentence_boundary::SourceSentence]) -> String {
    oneasr_core::txt::body_from_parts(sentences.iter().map(|s| s.text.as_str()))
}

fn cmd_render(args: &[String]) -> Result<(), i32> {
    if flag(args, "--help") || flag(args, "-h") {
        print_help();
        return Ok(());
    }
    validate_flags(args, &RENDER_FLAGS)?;
    let timeline_arg = require_arg(args, "--timeline").map_err(report_err)?;
    let timeline_path = PathBuf::from(&timeline_arg);
    if !timeline_path.is_file() {
        eprintln!("{}", i18n::cli_input_not_found(&timeline_path));
        return Err(1);
    }

    let preset = match arg(args, "--preset") {
        None => None,
        Some(raw) => match raw.as_str() {
            "short" | "standard" | "loose" => Some(raw),
            other => {
                eprintln!("{}", i18n::cli_preset_unknown(other));
                return Err(2);
            }
        },
    };

    let want_txt = flag(args, "--txt");
    let want_vtt = flag(args, "--vtt");
    let want_ass = flag(args, "--ass");
    let want_lrc = flag(args, "--lrc");
    let want_json = flag(args, "--json");
    let want_beautify = flag(args, "--beautify");
    let want_srt = !flag(args, "--no-srt");
    if !want_srt && !want_txt && !want_vtt && !want_ass && !want_lrc && !want_json {
        eprintln!("{}", i18n::cli_no_srt_warning());
    }

    eprintln!("{}", i18n::cli_render_banner());
    let measured = oneasr_core::timeline::read_timeline(&timeline_path).map_err(|e| {
        eprintln!("{}", i18n::cli_timeline_read_failed(&e));
        1
    })?;
    eprintln!("{}", i18n::cli_kv(i18n::CLI_KV_TIMELINE, &timeline_path));

    let script = match script_arg(args).map_err(report_err)? {
        Some(raw) => oneasr_core::TextScript::from_id(&raw),
        None => oneasr_core::TextScript::Original,
    };

    let transcript = match arg(args, "--transcript") {
        None => None,
        Some(path) => {
            let path = PathBuf::from(path);
            Some(read_transcript_or_exit(&path).map_err(report_err)?.text)
        }
    };
    let rendered = oneasr_core::timeline::render(
        &measured,
        &oneasr_core::RenderOptions {
            preset,
            transcript,
            script,
            srt: want_srt,
            vtt: want_vtt,
            ass: want_ass,
            lrc: want_lrc,
            lrc_length_ms: None,
            json: want_json,
            min_cue_duration_ms: Some(oneasr_core::timeline::DEFAULT_MIN_CUE_DURATION_MS),
            beautify: want_beautify,
        },
    )
    .map_err(|e| {
        eprintln!("{}", i18n::cli_render_failed(&e));
        1
    })?;

    let out_dir = arg(args, "--output")
        .map(PathBuf::from)
        .or_else(|| timeline_path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let stem = oneasr_core::paths::media_stem(&timeline_path);
    let stem = stem.strip_suffix(".timeline").unwrap_or(&stem);

    let mut wrote_any = false;

    let txt_body = want_txt.then(|| rendered_txt_body(&rendered.sentences.translation_sentences));
    for (body, ext) in [
        (&rendered.srt, "srt"),
        (&rendered.vtt, "vtt"),
        (&txt_body, "txt"),
        (&rendered.json, "json"),
        (&rendered.ass, "ass"),
        (&rendered.lrc, "lrc"),
    ] {
        let Some(body) = body.as_deref() else {
            continue;
        };
        if body.trim().is_empty() {
            eprintln!("{}", i18n::cli_render_empty(ext));
            continue;
        }
        let path = out_dir.join(format!("{stem}.{ext}"));
        oneasr_core::media::write_atomic(&path, body).map_err(|e| {
            eprintln!("{}", i18n::cli_write_failed(&e.to_string()));
            1
        })?;
        eprintln!("{}", i18n::cli_wrote(&path));
        wrote_any = true;
    }
    if !wrote_any {
        return Err(1);
    }
    Ok(())
}

struct TempFileGuard(PathBuf);

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn apply_output_flags(
    settings: &mut Settings,
    output_dir: Option<PathBuf>,
    save_next_to_source: bool,
) {
    if let Some(dir) = output_dir {
        settings.output_dir = dir;
    }
    if save_next_to_source {
        settings.save_next_to_source = true;
    }
}

fn load_model_settings() -> (Settings, bool) {
    let (saved, report) = Settings::load_with_report();
    (saved, report.found)
}

fn apply_saved_model_config(settings: &mut Settings, saved: &Settings) {
    settings.asr_model = saved.asr_model.clone();
    settings.asr_dirs = saved.asr_dirs.clone();
    settings.aligner_model = saved.aligner_model.clone();
    settings.aligner_dirs = saved.aligner_dirs.clone();
    settings.sensevoice_model_dir = saved.sensevoice_model_dir.clone();
    settings.model_dirs = saved.model_dirs.clone();
    settings.asr_timing = saved.asr_timing.clone();
    settings.legacy_native_timestamps = saved.legacy_native_timestamps;
    settings.clean_mode = saved.clean_mode;
    settings.clean_modes = saved.clean_modes.clone();
    settings.output_json = saved.output_json;
    settings.subtitle_beautify = saved.subtitle_beautify;
    settings.vad_refine = saved.vad_refine;
}

fn pin_saved_active_dirs(settings: &mut Settings) {
    settings.asr_model_dir = settings.dir_for(settings.selected_asr_id());
    settings.sync_effective_aligner();
}

fn choose_saved_asr(saved: &Settings, pick: AsrPick) -> ModelId {
    match pick {
        AsrPick::Exact(id) => id,
        AsrPick::Size(id) => {
            let base = id.asr_base();
            let variant = id.with_variant(true);
            if saved.dir_for(base).is_dir() {
                base
            } else if saved.dir_for(variant).is_dir() {
                variant
            } else {
                base
            }
        }
    }
}

fn configured_model_dir(settings: &Settings, id: ModelId) -> PathBuf {
    settings.model_dir(id)
}

fn apply_app_root_paths(
    settings: &mut Settings,
    app_root: &Path,
    data_root: &Path,
    asr_override: Option<AsrPick>,
    aligner_override: Option<ModelId>,
) {
    let roots: Vec<&Path> = if data_root == app_root {
        vec![data_root]
    } else {
        vec![data_root, app_root]
    };

    if let Some(pick) = asr_override {
        let candidates = pick.candidates();
        let found = candidates.iter().find_map(|id| {
            roots
                .iter()
                .map(|root| root.join("models").join(id.as_str()))
                .find(|dir| dir.is_dir())
                .map(|dir| (dir, *id))
        });
        match found {
            Some((dir, id)) => {
                settings.asr_model = id.as_str().into();
                settings.asr_model_dir = dir;
            }
            None => {
                let id = pick.primary();
                settings.asr_model = id.as_str().into();
                settings.asr_model_dir = roots[0].join("models").join(id.as_str());
            }
        }
    } else {
        // 设置屏的卡在前，量化版跟在后面：目录都在时先认非量化的那张卡。
        let choices = ModelId::asr_choices();
        let candidates: Vec<ModelId> = choices
            .iter()
            .copied()
            .chain(ModelId::of_kind(ModelKind::Asr).filter(|id| !choices.contains(id)))
            .collect();
        let found = candidates.iter().find_map(|id| {
            roots
                .iter()
                .map(|root| root.join("models").join(id.as_str()))
                .find(|dir| dir.is_dir())
                .map(|dir| (dir, *id))
        });
        if let Some((dir, id)) = found {
            settings.asr_model = id.as_str().into();
            settings.asr_model_dir = dir;
        }
    }

    if let Some(id) = aligner_override {
        settings.aligner_model = id.as_str().into();
        settings.aligner_model_dir = roots
            .iter()
            .map(|root| root.join("models").join(id.as_str()))
            .find(|dir| dir.is_dir())
            .unwrap_or_else(|| roots[0].join("models").join(id.as_str()));
    } else {
        let default = ModelId::default_aligner();
        let found = std::iter::once(default)
            .chain(
                ModelId::aligner_choices()
                    .into_iter()
                    .filter(|id| *id != default),
            )
            .find_map(|id| {
                roots
                    .iter()
                    .map(|root| root.join("models").join(id.as_str()))
                    .find(|dir| dir.is_dir())
                    .map(|dir| (dir, id))
            });
        if let Some((dir, id)) = found {
            settings.aligner_model = id.as_str().into();
            settings.aligner_model_dir = dir;
        }
    }

    let sensevoice = roots
        .iter()
        .map(|root| root.join("models").join(ModelId::SenseVoiceSmall.as_str()))
        .find(|dir| dir.is_dir());
    if let Some(dir) = sensevoice {
        settings.sensevoice_model_dir = dir;
    }
    settings.output_dir = oneasr_core::paths::output_dir_under(data_root);

    settings.save_next_to_source = false;
}

fn load_hotwords_or_warn() -> HotwordStore {
    let (store, report) = HotwordStore::load();
    if report.is_notable() {
        eprintln!(
            "{}",
            i18n::cli_warn(&i18n::cli_hotword_store_issue(&report.summary()))
        );
    }
    store
}

fn resolve_cli_hotwords(
    store: &HotwordStore,
    asr: ModelId,
    group: Option<&str>,
    words: Option<&str>,
    source_lang: &str,
    lang: i18n::UiLang,
) -> Result<Option<HotwordRun>, i32> {
    match (group, words) {
        (None, None) => Ok(None),
        (Some(_), Some(_)) => {
            eprintln!("{}", i18n::cli_hotwords_both_flags());
            Err(2)
        }
        (Some(query), None) => match store.group_by_id_or_name(query) {
            GroupLookup::Found(g) => {
                if !store.group_matches_language(&g.id, source_lang) {
                    eprintln!(
                        "{}",
                        i18n::cli_hotword_group_language_mismatch(query, source_lang)
                    );
                    return Err(2);
                }
                Ok(store.resolve_run_for_model(asr, Some(&g.id), source_lang, lang))
            }
            GroupLookup::Ambiguous(ids) => {
                eprintln!("{}", i18n::cli_hotword_group_ambiguous(query, &ids));
                Err(2)
            }
            GroupLookup::NotFound => {
                eprintln!(
                    "{}",
                    i18n::cli_hotword_group_unknown(query, &store.menu_options(lang))
                );
                Err(2)
            }
        },
        (None, Some(raw)) => {
            if oneasr_core::hotword::parse_word_list(raw).is_empty() {
                eprintln!("{}", i18n::cli_hotwords_empty());
                return Err(2);
            }

            Ok(Some(HotwordRun {
                group_id: "cli".into(),
                group_name: i18n::t(i18n::CLI_HOTWORD_INLINE).to_string(),
                text: raw.to_string(),
                top_k: store.top_k,
                threshold: store.threshold,
            }))
        }
    }
}

fn looks_like_ctc_aligner_dir(dir: &Path) -> bool {
    dir.join("vocab.json").is_file()
}

fn cmd_align(args: &[String]) -> Result<(), i32> {
    run_align(args)
}

fn run_align(args: &[String]) -> Result<(), i32> {
    if flag(args, "--help") || flag(args, "-h") {
        print_help();
        return Ok(());
    }
    validate_flags(args, &ALIGN_FLAGS)?;
    let events_json = events_json_arg(args)?;
    let mut events = StageEvents::new(events_json, align_stage_plan());
    let audio =
        PathBuf::from(require_arg(args, "--audio").map_err(|e| fail_event(&events, &e.1, e.0))?);
    if !audio.is_file() {
        return Err(fail_event(&events, &i18n::cli_input_not_found(&audio), 1));
    }
    let text_path =
        PathBuf::from(require_arg(args, "--text").map_err(|e| fail_event(&events, &e.1, e.0))?);
    let transcript =
        read_transcript_or_exit(&text_path).map_err(|e| fail_event(&events, &e.1, e.0))?;

    let want_txt = flag(args, "--txt");
    let want_vtt = flag(args, "--vtt");
    let want_ass = flag(args, "--ass");
    let want_lrc = flag(args, "--lrc");
    let no_srt = flag(args, "--no-srt");
    let timeline = timeline_requested(args);
    if let Err(msg) = check_align_outputs(no_srt, want_vtt, want_ass, want_lrc) {
        return Err(fail_event(&events, msg, 2));
    }
    let output_dir = arg(args, "--output-dir").map(PathBuf::from);
    let save_next_to_source = flag(args, "--save-next-to-source");
    let aligner_dir_flag = arg(args, "--aligner-model-dir").map(PathBuf::from);
    let script_flag = script_arg(args).map_err(|e| fail_event(&events, &e.1, e.0))?;

    let app_root = parse_app_root(args).map_err(|e| fail_event(&events, &e.1, e.0))?;

    let data_root = pin_data_root(args, &app_root).map_err(|e| fail_event(&events, &e.1, e.0))?;

    ensure_ffmpeg(&app_root).map_err(|e| fail_event(&events, &e.1, e.0))?;

    let language = arg(args, "--language").unwrap_or_else(|| "zh".into());
    let chunk_seconds: u32 = arg_parse(args, "--chunk-seconds")?.unwrap_or(60);
    let backend = backend_arg(args)?;

    if arg(args, "--hotword-group").is_some() || arg(args, "--hotwords").is_some() {
        eprintln!(
            "{}",
            i18n::cli_warn(i18n::t(i18n::CLI_ALIGN_HOTWORDS_IGNORED))
        );
    }

    if flag(args, "--beautify") {
        eprintln!(
            "{}",
            i18n::cli_warn(i18n::t(i18n::CLI_ALIGN_BEAUTIFY_IGNORED))
        );
    }

    let (saved, settings_found) = load_model_settings();
    let mut settings = Settings {
        language,
        backend,
        save_next_to_source: false,
        ..Settings::default()
    };
    settings.chunk_target_seconds = chunk_seconds;
    settings.output_srt = !no_srt;
    settings.output_txt = want_txt;
    settings.output_vtt = want_vtt;
    settings.output_ass = want_ass;
    settings.output_lrc = want_lrc;

    if let Some(script) = script_flag {
        settings.text_script = script;
    } else if settings_found {
        settings.text_script = saved.text_script.clone();
    }

    if settings_found {
        apply_saved_model_config(&mut settings, &saved);

        settings.output_dir = oneasr_core::paths::output_dir_under(&data_root);
        settings.save_next_to_source = false;
    } else {
        apply_app_root_paths(
            &mut settings,
            &app_root,
            &data_root,
            None,
            Some(oneasr_core::ModelId::OmniAsrCtc300M),
        );
    }
    apply_output_flags(&mut settings, output_dir, save_next_to_source);
    if flag(args, "--output-json") {
        settings.output_json = true;
    }
    apply_vad_refine_flags(&mut settings, args);
    settings.normalize();
    if settings_found {
        pin_saved_active_dirs(&mut settings);

        settings.sensevoice_model_dir = saved.resolved_sensevoice_model_dir();
    }
    if let Some(dir) = aligner_dir_flag {
        if dir.is_dir() && !looks_like_ctc_aligner_dir(&dir) {
            return Err(fail_event(&events, &i18n::cli_align_needs_ctc_dir(&dir), 2));
        }
        // 文稿路径固定 CTC，所以这个目录记给 CTC，而不是记给打轴用的对齐器。
        settings.set_model_dir(oneasr_core::ModelId::OmniAsrCtc300M, dir);
    }
    if let Err(e) = settings.can_start_transcript() {
        return Err(fail_event(&events, &e.to_string(), 1));
    }

    eprintln!("{}", i18n::cli_align_banner());
    eprintln!("{}", i18n::cli_kv(i18n::CLI_KV_INPUT, &audio));
    let align_stats = transcript.stats_with_language(&settings.language);
    eprintln!(
        "{} {}",
        i18n::cli_kv(i18n::CLI_KV_TRANSCRIPT, &text_path),
        i18n::cli_transcript_loaded(
            align_stats.lines,
            align_stats.units,
            !align_stats.spaced,
            transcript.dropped_timecodes()
        )
    );
    eprintln!(
        "{}",
        i18n::cli_kv(i18n::CLI_KV_OUTPUT, &settings.srt_target_dir(&audio))
    );

    let media_name = audio
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| audio.display().to_string());
    let mut clock = StageClock::new();
    let t0 = Instant::now();
    let transcript_input = oneasr_core::asr::TranscriptInput {
        text: transcript.text,
        path: Some(text_path),
    };
    let export = ProcessExportOptions {
        words_json: None,
        timeline_json: timeline,
        timeline_cache: None,
    };
    let mut last_stage_line: Option<String> = None;
    let mut sink = |update: StageUpdate| {
        clock.note(&update);
        events.note(&update);
        if let Some(w) = &update.warning {
            eprintln!("{}", i18n::cli_warn(w));
        }
        let label = if let Some(status) = &update.status {
            status.clone()
        } else if update.stage == AsrStage::Burning
            && let Some((done, total)) = update.audio
            && total > 0.0
        {
            let pct = ((done / total).clamp(0.0, 0.99) * 100.0).round() as u32;
            format!("{} · {pct}%", update.label(i18n::ui_lang()))
        } else {
            update.label(i18n::ui_lang())
        };
        if last_stage_line.as_deref() != Some(label.as_str()) {
            last_stage_line = Some(label.clone());
            eprintln!("{}", i18n::cli_stage(&label));
        }
    };
    let result = oneasr_core::process_media_file_with_transcript_export(
        &audio,
        &media_name,
        &transcript_input,
        &settings,
        &data_root,
        &mut sink,
        export,
    );
    let mut work = WorkStore::inspect(&data_root, &audio, TaskKind::Transcript, &settings);
    let timing = work
        .as_ref()
        .map(oneasr_core::accumulated_timing)
        .unwrap_or_else(|| clock.finish());
    match result {
        Ok(primary) => {
            if let Some(w) = work.as_mut() {
                w.finish();
            }
            eprintln!("{}", i18n::cli_ok_output(&primary));
            eprintln!(
                "{}",
                i18n::cli_timing(
                    t0.elapsed().as_secs_f64(),
                    timing.total_ms,
                    timing.stages.len()
                )
            );
            let outputs = sibling_outputs(&primary, &settings, timeline, None);
            events.finish(&timing);
            events.done(&primary, &outputs);
            Ok(())
        }
        Err(e) => {
            if let Some(w) = work.as_mut()
                && w.progress().is_none()
            {
                w.finish();
            }
            eprintln!("{e}");
            events.finish(&timing);
            events.error(
                &e.to_string(),
                matches!(e, oneasr_core::asr::AsrError::Cancelled),
            );
            Err(1)
        }
    }
}

fn cmd_transcript(args: &[String]) -> Result<(), i32> {
    match args.first().map(String::as_str) {
        Some("inspect") => cmd_transcript_inspect(&args[1..]),
        Some("split") => cmd_transcript_split(&args[1..]),
        Some("polish") => cmd_transcript_polish(&args[1..]),
        _ => {
            print_help();
            Err(2)
        }
    }
}

fn transcript_speech_rate(rate: Option<oneasr_core::transcript::SpeechRate>) -> serde_json::Value {
    match rate {
        Some(rate) => json!({
            "per_second": rate.per_second,
            "spaced": rate.spaced,
            "plausible": rate.plausible(),
        }),
        None => serde_json::Value::Null,
    }
}

fn transcript_kind_name(kind: oneasr_core::transcript::TranscriptKind) -> &'static str {
    use oneasr_core::transcript::TranscriptKind;
    match kind {
        TranscriptKind::Plain => "plain",
        TranscriptKind::SubRip => "subrip",
        TranscriptKind::WebVtt => "webvtt",
        TranscriptKind::Ass => "ass",
    }
}

fn transcript_json(
    transcript: &oneasr_core::transcript::Transcript,
    audio_seconds: Option<f64>,
) -> serde_json::Value {
    let stats = transcript.stats();
    json!({
        "kind": transcript_kind_name(transcript.kind),
        "text": &transcript.text,
        "lines": stats.lines,
        "chars": stats.chars,

        "encoding": transcript.encoding.map(|e| e.id()),
        "dropped_timecodes": transcript.dropped_timecodes(),
        "speech_rate": transcript_speech_rate(audio_seconds.and_then(|s| stats.rate(s))),
    })
}

fn read_transcript_or_exit(input: &Path) -> Result<oneasr_core::transcript::Transcript, CliError> {
    match oneasr_core::transcript::read_transcript(input) {
        Ok(transcript) => {
            if let Some(encoding) = transcript.encoding.filter(|e| !e.is_utf8()) {
                eprintln!("{}", i18n::cli_transcript_encoding(encoding.name()));
            }
            Ok(transcript)
        }
        Err(e) => Err((1, e.to_string())),
    }
}

fn transcript_text_json(
    text: &str,
    kind: oneasr_core::transcript::TranscriptKind,
    audio_seconds: Option<f64>,
) -> serde_json::Value {
    let stats = oneasr_core::transcript::text_stats(text);
    json!({
        "kind": transcript_kind_name(kind),
        "text": text,
        "lines": stats.lines,
        "chars": stats.chars,
        "dropped_timecodes": kind != oneasr_core::transcript::TranscriptKind::Plain,
        "speech_rate": transcript_speech_rate(audio_seconds.and_then(|s| stats.rate(s))),
    })
}

fn cmd_transcript_inspect(args: &[String]) -> Result<(), i32> {
    if flag(args, "--help") || flag(args, "-h") {
        print_help();
        return Ok(());
    }
    validate_flags(args, &TRANSCRIPT_INSPECT_FLAGS)?;
    let input = require_arg(args, "--input").map_err(report_err)?;
    let audio_seconds = audio_seconds_arg(args)?;
    let transcript = read_transcript_or_exit(Path::new(&input)).map_err(report_err)?;
    if flag(args, "--json") {
        println!("{}", transcript_json(&transcript, audio_seconds));
    } else {
        let stats = transcript.stats();
        eprintln!(
            "{}",
            i18n::cli_transcript_loaded(
                stats.lines,
                stats.units,
                !stats.spaced,
                transcript.dropped_timecodes()
            )
        );
        println!("{}", transcript.text);
    }
    Ok(())
}

fn cmd_transcript_split(args: &[String]) -> Result<(), i32> {
    if flag(args, "--help") || flag(args, "-h") {
        print_help();
        return Ok(());
    }
    validate_flags(args, &TRANSCRIPT_SPLIT_FLAGS)?;
    let input = require_arg(args, "--input").map_err(report_err)?;
    let lang = arg(args, "--lang").unwrap_or_else(|| "zh".into());
    let preset = arg(args, "--preset").unwrap_or_else(|| "standard".into());
    if !matches!(preset.as_str(), "short" | "standard" | "loose") {
        eprintln!("{}", i18n::cli_preset_unknown(&preset));
        return Err(2);
    }
    let audio_seconds = audio_seconds_arg(args)?;
    let transcript = read_transcript_or_exit(Path::new(&input)).map_err(report_err)?;
    // 断句语言按整份文稿计量（正文主导、--lang 兜底），与 inspect 的语速口径、
    // GUI 的预算上限同源；JSON 字段不变。
    let measure = oneasr_core::sentence_boundary::measure_text(&transcript.text, &lang);
    let text = oneasr_core::sentence_boundary::break_long_lines(
        &transcript.text,
        &measure.language,
        &preset,
    );
    if flag(args, "--json") {
        println!(
            "{}",
            transcript_text_json(&text, transcript.kind, audio_seconds)
        );
    } else {
        println!("{text}");
    }
    Ok(())
}

fn cmd_transcript_polish(args: &[String]) -> Result<(), i32> {
    if flag(args, "--help") || flag(args, "-h") {
        print_help();
        return Ok(());
    }
    validate_flags(args, &TRANSCRIPT_POLISH_FLAGS)?;
    let input = require_arg(args, "--input").map_err(report_err)?;
    let audio_seconds = audio_seconds_arg(args)?;
    let transcript = read_transcript_or_exit(Path::new(&input)).map_err(report_err)?;
    let text = oneasr_core::subtitle::polish::polish_text(&transcript.text);
    if flag(args, "--json") {
        println!(
            "{}",
            transcript_text_json(&text, transcript.kind, audio_seconds)
        );
    } else {
        println!("{text}");
    }
    Ok(())
}

fn check_align_outputs(
    no_srt: bool,
    want_vtt: bool,
    want_ass: bool,
    want_lrc: bool,
) -> Result<(), &'static str> {
    if oneasr_core::settings::timed_output_selected(!no_srt, want_vtt, want_ass, want_lrc) {
        Ok(())
    } else {
        Err(i18n::cli_align_needs_timed_output())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DownloadPick {
    target: ModelId,

    candidates: Vec<ModelId>,
}

impl DownloadPick {
    fn one(id: ModelId) -> Self {
        Self {
            target: id,
            candidates: vec![id],
        }
    }

    fn from_asr(pick: AsrPick) -> Self {
        Self {
            target: pick.primary(),
            candidates: pick.candidates(),
        }
    }
}

fn parse_download_arg(raw: &str) -> Option<DownloadPick> {
    let s = raw.trim();
    if let Some(pick) = parse_asr_arg(s) {
        return Some(DownloadPick::from_asr(pick));
    }
    if let Some(id) = parse_aligner_arg(s) {
        return Some(DownloadPick::one(id));
    }
    let id = ModelId::SenseVoiceSmall;
    if s.eq_ignore_ascii_case(id.as_str()) || s.eq_ignore_ascii_case("sensevoice") {
        return Some(DownloadPick::one(id));
    }
    None
}

fn cmd_download(args: &[String]) -> Result<(), i32> {
    if flag(args, "--help") || flag(args, "-h") {
        print_help();
        return Ok(());
    }
    validate_flags(args, &DOWNLOAD_FLAGS)?;
    let raw = require_arg(args, "--model").map_err(report_err)?;
    let pick = match parse_download_arg(&raw) {
        Some(pick) => pick,
        None => {
            eprintln!("{}", i18n::cli_download_unknown(&raw));
            return Err(2);
        }
    };
    let app_root = parse_app_root(args).map_err(report_err)?;

    let data_root = pin_data_root(args, &app_root).map_err(report_err)?;
    let explicit_dir = arg(args, "--model-dir").map(PathBuf::from);
    let (saved, settings_found) = load_model_settings();

    let target = pick.target;
    let target_dir = explicit_dir.clone().unwrap_or_else(|| {
        if settings_found {
            configured_model_dir(&saved, target)
        } else {
            oneasr_core::paths::models_root().join(target.as_str())
        }
    });

    eprintln!("{}", i18n::cli_download_banner());
    eprintln!("{}", i18n::cli_kv_str(i18n::CLI_KV_MODEL, target.as_str()));
    eprintln!("{}", i18n::cli_kv(i18n::CLI_KV_APP, &app_root));
    eprintln!("{}", i18n::cli_kv(i18n::CLI_KV_DATA, &data_root));
    eprintln!("{}", i18n::cli_kv(i18n::CLI_KV_TARGET, &target_dir));

    let roots: Vec<&Path> = if data_root == app_root {
        vec![&data_root]
    } else {
        vec![&data_root, &app_root]
    };
    let dirs_for = |id: ModelId| -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if id == target && explicit_dir.is_some() {
            dirs.push(explicit_dir.clone().unwrap());
        } else if settings_found {
            dirs.push(configured_model_dir(&saved, id));
        } else {
            dirs.extend(
                roots
                    .iter()
                    .map(|root| root.join(oneasr_core::paths::MODELS_DIR).join(id.as_str())),
            );
        }
        dirs
    };
    let total = catalog_bytes(target);
    emit_download_event("verifying", target, 0, total, 0, None, None);
    eprintln!("{}", i18n::cli_download_verifying(target.as_str()));
    if let Some((id, dir)) = installed_model(&pick, dirs_for) {
        let total = catalog_bytes(id);
        eprintln!("{}", i18n::cli_download_already(id.as_str(), &dir));
        emit_download_event("done", id, total, total, 0, Some(&dir), None);
        return Ok(());
    }

    if let Err(e) = oneasr_core::probe_writable(&target_dir) {
        let message = i18n::cli_download_dir_not_writable(&target_dir, &e.to_string());
        eprintln!("{message}");
        emit_download_event(
            "error",
            target,
            0,
            total,
            0,
            Some(&target_dir),
            Some(&message),
        );
        return Err(1);
    }

    let handle = DownloadHandle::new(target, target_dir.clone());
    let outcome = download_model(&handle, |p| {
        eprintln!(
            "{}",
            i18n::cli_download_progress(
                target.as_str(),
                p.downloaded_bytes,
                p.total_bytes,
                p.speed_bytes_per_sec,
            )
        );
        emit_download_event(
            "downloading",
            target,
            p.downloaded_bytes,
            p.total_bytes,
            p.speed_bytes_per_sec,
            None,
            None,
        );
    });
    match outcome {
        DownloadOutcome::Completed { model_dir } => {
            let total = catalog_bytes(target);
            eprintln!("{}", i18n::cli_download_done(target.as_str(), &model_dir));
            emit_download_event("done", target, total, total, 0, Some(&model_dir), None);
            Ok(())
        }
        DownloadOutcome::Failed {
            message,
            downloaded_bytes,
            total_bytes,
        } => {
            eprintln!("{}", i18n::cli_download_failed(target.as_str(), &message));
            emit_download_event(
                "error",
                target,
                downloaded_bytes,
                total_bytes.max(total),
                0,
                Some(&target_dir),
                Some(&message),
            );
            Err(1)
        }

        DownloadOutcome::Cancelled { .. } => {
            let message = i18n::cli_download_cancelled(target.as_str());
            eprintln!("{message}");
            emit_download_event(
                "error",
                target,
                0,
                total,
                0,
                Some(&target_dir),
                Some(&message),
            );
            Err(1)
        }
    }
}

fn catalog_bytes(id: ModelId) -> u64 {
    oneasr_core::model::model_definition(id)
        .download_files
        .iter()
        .map(|f| f.expected_size)
        .sum()
}

fn emit_download_event(
    state: &str,
    model: ModelId,
    done: u64,
    total: u64,
    speed: u64,
    dir: Option<&Path>,
    message: Option<&str>,
) {
    println!(
        "{}",
        i18n::cli_download_event(state, model.as_str(), done, total, speed, dir, message)
    );
}

fn installed_model(
    pick: &DownloadPick,
    dirs_for: impl Fn(ModelId) -> Vec<PathBuf>,
) -> Option<(ModelId, PathBuf)> {
    first_ready(&pick.candidates, dirs_for, |id, dir| {
        check_model_dir(id, dir).is_ok()
    })
}

fn first_ready(
    candidates: &[ModelId],
    dirs_for: impl Fn(ModelId) -> Vec<PathBuf>,
    ready: impl Fn(ModelId, &Path) -> bool,
) -> Option<(ModelId, PathBuf)> {
    candidates.iter().find_map(|id| {
        dirs_for(*id)
            .into_iter()
            .find(|dir| ready(*id, dir))
            .map(|dir| (*id, dir))
    })
}

fn check_model_dir(id: ModelId, dir: &Path) -> Result<(), String> {
    oneasr_core::check_model_dir(id, dir).map_err(|e| e.to_string())
}

fn parse_aligner_arg(raw: &str) -> Option<ModelId> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("ctc") {
        return Some(ModelId::OmniAsrCtc300M);
    }

    if s.eq_ignore_ascii_case("qwen") || s.eq_ignore_ascii_case("qwen-align") {
        return Some(ModelId::QwenAlignUltra);
    }
    ModelId::try_parse_aligner(s)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AsrPick {
    Size(ModelId),
    Exact(ModelId),
}

impl AsrPick {
    fn primary(self) -> ModelId {
        match self {
            Self::Size(id) | Self::Exact(id) => id,
        }
    }

    fn candidates(self) -> Vec<ModelId> {
        match self {
            Self::Size(id) => vec![id.asr_base(), id.with_variant(true)],
            Self::Exact(id) => vec![id],
        }
    }
}

fn parse_asr_arg(raw: &str) -> Option<AsrPick> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("0.6b") {
        return Some(AsrPick::Size(ModelId::Qwen3Asr06B));
    }
    if s.eq_ignore_ascii_case("1.7b") {
        return Some(AsrPick::Size(ModelId::Qwen3Asr17B));
    }

    if s.eq_ignore_ascii_case("0.6b-int8") {
        return Some(AsrPick::Exact(ModelId::Qwen3Asr06BInt8));
    }
    if s.eq_ignore_ascii_case("1.7b-int8") {
        return Some(AsrPick::Exact(ModelId::Qwen3Asr17BInt8));
    }
    if s.eq_ignore_ascii_case("fluid")
        || s.eq_ignore_ascii_case("fsp")
        || s.eq_ignore_ascii_case(oneasr_core::model::FLUID_SPEECH_PRO)
    {
        return Some(AsrPick::Exact(ModelId::FluidSpeechPro));
    }
    if s.eq_ignore_ascii_case("sensevoice")
        || s.eq_ignore_ascii_case(ModelId::SenseVoiceSmall.as_str())
    {
        return Some(AsrPick::Exact(ModelId::SenseVoiceSmall));
    }
    // 「cohere」指标准版（2B），「nano」指 Nano 那张卡；「cohere-int8」/「cohere-nano-int8」指各自的量化版。
    if s.eq_ignore_ascii_case("cohere-nano-int8")
        || s.eq_ignore_ascii_case("cohere-nano-quantized")
        || s.eq_ignore_ascii_case("nano-int8")
        || s.eq_ignore_ascii_case(ModelId::CohereTranscribeNanoInt8.as_str())
    {
        return Some(AsrPick::Exact(ModelId::CohereTranscribeNanoInt8));
    }
    if s.eq_ignore_ascii_case("cohere-nano")
        || s.eq_ignore_ascii_case("nano")
        || s.eq_ignore_ascii_case(ModelId::CohereTranscribeNano.as_str())
    {
        return Some(AsrPick::Exact(ModelId::CohereTranscribeNano));
    }
    if s.eq_ignore_ascii_case("cohere-int8")
        || s.eq_ignore_ascii_case("cohere-quantized")
        || s.eq_ignore_ascii_case(ModelId::CohereTranscribe2BInt8.as_str())
    {
        return Some(AsrPick::Exact(ModelId::CohereTranscribe2BInt8));
    }
    if s.eq_ignore_ascii_case("cohere")
        || s.eq_ignore_ascii_case("cohere-2b")
        || s.eq_ignore_ascii_case("cohere2b")
        || s.eq_ignore_ascii_case(ModelId::CohereTranscribe2B.as_str())
    {
        return Some(AsrPick::Exact(ModelId::CohereTranscribe2B));
    }
    ModelId::try_parse_asr(s).map(AsrPick::Exact)
}

/// CLI 边界错误：退出码 + 给人看的消息。消息在边界处打印（或发 events），
/// 内部函数不再自己 eprintln 后只抛一个裸码——events 场景需要原文。
type CliError = (i32, String);

fn report_err((code, message): CliError) -> i32 {
    eprintln!("{message}");
    code
}

fn data_root_arg(args: &[String]) -> Result<Option<PathBuf>, CliError> {
    let Some(s) = arg(args, "--data-root") else {
        return Ok(None);
    };
    let p = PathBuf::from(s);
    if p.exists() && !p.is_dir() {
        return Err((1, i18n::cli_data_root_not_dir(&p)));
    }
    Ok(Some(p))
}

fn pin_data_root(args: &[String], app_root: &Path) -> Result<PathBuf, CliError> {
    let explicit = data_root_arg(args)?;
    let from_env = env::var_os("ONEASR_DATA_DIR").map(PathBuf::from);
    let dir = choose_data_root(explicit, from_env, app_root);

    if dir.exists() && !dir.is_dir() {
        return Err((1, i18n::cli_data_root_not_dir(&dir)));
    }
    oneasr_core::paths::set_data_root_override(dir.clone());
    Ok(dir)
}

fn choose_data_root(
    explicit: Option<PathBuf>,
    from_env: Option<PathBuf>,
    app_root: &Path,
) -> PathBuf {
    explicit
        .or(from_env)
        .unwrap_or_else(|| app_root.to_path_buf())
}

fn ensure_ffmpeg(app_root: &Path) -> Result<(), CliError> {
    let bin = app_root.join("bin");
    if bin.join("ffmpeg.exe").is_file() || bin.join("ffmpeg").is_file() {
        return Ok(());
    }

    match ffmpeg_source() {
        Some(source) => {
            eprintln!("{}", i18n::cli_ffmpeg_fallback(&bin, &source.to_string()));
            Ok(())
        }
        None => Err((1, i18n::cli_ffmpeg_not_found(&bin))),
    }
}

fn default_app_root() -> PathBuf {
    resolve_app_root().unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

fn parse_app_root(args: &[String]) -> Result<PathBuf, CliError> {
    if let Some(s) = arg(args, "--app-root") {
        let p = PathBuf::from(s);
        if !p.is_dir() {
            return Err((1, i18n::cli_app_root_not_dir(&p)));
        }
        return Ok(p);
    }
    Ok(default_app_root())
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

/// `--flag=value` 展开成 `--flag` + `value` 两个 token，
/// 之后所有命令共用同一套 arg()/flag() 扫描，不必各自处理两种形式。
fn expand_equals(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    for token in args {
        match token
            .strip_prefix("--")
            .and_then(|rest| rest.split_once('='))
        {
            Some((name, value)) => {
                out.push(format!("--{name}"));
                out.push(value.to_string());
            }
            None => out.push(token.clone()),
        }
    }
    out
}

struct FlagSpec {
    value: &'static [&'static str],
    boolean: &'static [&'static str],
}

const TRANSCRIBE_FLAGS: FlagSpec = FlagSpec {
    value: &[
        "--input",
        "--app-root",
        "--data-root",
        "--language",
        "--chunk-seconds",
        "--backend",
        "--asr",
        "--asr-model-dir",
        "--aligner",
        "--aligner-model-dir",
        "--preset",
        "--max-new-tokens",
        "--batch",
        "--output",
        "--output-dir",
        "--words-json",
        "--hotword-group",
        "--hotwords",
        "--sensevoice-model-dir",
        "--script",
        "--events",
    ],
    boolean: &[
        "--help",
        "-h",
        "--txt",
        "--vtt",
        "--ass",
        "--lrc",
        "--no-srt",
        "--timeline",
        "--no-timeline",
        "--clean-mode",
        "--no-native-timestamps",
        "--vad-refine",
        "--no-vad-refine",
        "--save-next-to-source",
        "--beautify",
        "--output-json",
    ],
};

const STATUS_FLAGS: FlagSpec = FlagSpec {
    value: &[
        "--app-root",
        "--data-root",
        "--language",
        "--asr",
        "--aligner",
        "--asr-model-dir",
        "--aligner-model-dir",
        "--hotword-group",
        "--hotwords",
    ],
    boolean: &[
        "--help",
        "-h",
        "--json",
        "--txt",
        "--vtt",
        "--ass",
        "--lrc",
        "--no-srt",
        "--clean-mode",
        "--no-native-timestamps",
        "--transcript",
        "--output-json",
        "--beautify",
    ],
};

const PROBE_FLAGS: FlagSpec = FlagSpec {
    value: &["--input", "--app-root", "--data-root"],
    boolean: &["--help", "-h", "--json"],
};

const ASR_CHUNK_FLAGS: FlagSpec = FlagSpec {
    value: &[
        "--wav",
        "--start",
        "--end",
        "--language",
        "--app-root",
        "--data-root",
        "--asr",
        "--max-new-tokens",
        "--out",
        "--backend",
    ],
    boolean: &["--help", "-h", "--clean-mode"],
};

const RENDER_FLAGS: FlagSpec = FlagSpec {
    value: &[
        "--timeline",
        "--output",
        "--transcript",
        "--preset",
        "--script",
    ],
    boolean: &[
        "--help",
        "-h",
        "--txt",
        "--vtt",
        "--ass",
        "--lrc",
        "--no-srt",
        "--json",
        "--beautify",
    ],
};

const ALIGN_FLAGS: FlagSpec = FlagSpec {
    value: &[
        "--audio",
        "--text",
        "--app-root",
        "--data-root",
        "--language",
        "--backend",
        "--chunk-seconds",
        "--aligner-model-dir",
        "--output-dir",
        "--script",
        "--events",
    ],
    boolean: &[
        "--help",
        "-h",
        "--txt",
        "--vtt",
        "--ass",
        "--lrc",
        "--no-srt",
        "--timeline",
        "--no-timeline",
        "--vad-refine",
        "--no-vad-refine",
        "--save-next-to-source",
        "--beautify",
        "--output-json",
    ],
};

const TRANSCRIPT_INSPECT_FLAGS: FlagSpec = FlagSpec {
    value: &["--input", "--audio-seconds"],
    boolean: &["--help", "-h", "--json"],
};

const TRANSCRIPT_SPLIT_FLAGS: FlagSpec = FlagSpec {
    value: &["--input", "--lang", "--preset", "--audio-seconds"],
    boolean: &["--help", "-h", "--json"],
};

const TRANSCRIPT_POLISH_FLAGS: FlagSpec = FlagSpec {
    value: &["--input", "--audio-seconds"],
    boolean: &["--help", "-h", "--json"],
};

const DOWNLOAD_FLAGS: FlagSpec = FlagSpec {
    value: &["--model", "--app-root", "--data-root", "--model-dir"],
    boolean: &["--help", "-h"],
};

/// 未知 flag 在边界处拒绝，而不是被静默忽略后走默认值——拼写错误
/// （如 --jsonn）必须以用法错误退出，集成方才能发现。flag 的取值
/// 整体跳过，所以取值可以是负数或以 `-` 开头的路径。
fn validate_flags(args: &[String], spec: &FlagSpec) -> Result<(), i32> {
    let mut i = 0;
    while i < args.len() {
        let token = &args[i];
        if token == "--" {
            break;
        }
        // main() 已展开 `--k=v`，但校验函数单独用时也认这个形式。
        if let Some((name, _)) = token.strip_prefix("--").and_then(|r| r.split_once('=')) {
            let flag = format!("--{name}");
            if spec.value.contains(&flag.as_str()) || spec.boolean.contains(&flag.as_str()) {
                i += 1;
                continue;
            }
            eprintln!("{}", i18n::cli_unknown_flag(token));
            return Err(2);
        }
        if spec.value.contains(&token.as_str()) {
            i += 2;
            continue;
        }
        if spec.boolean.contains(&token.as_str()) {
            i += 1;
            continue;
        }
        if token.starts_with('-') && token.len() > 1 {
            eprintln!("{}", i18n::cli_unknown_flag(token));
            return Err(2);
        }
        i += 1;
    }
    Ok(())
}

fn arg_parse<T>(args: &[String], name: &str) -> Result<Option<T>, i32>
where
    T: std::str::FromStr,
{
    match arg(args, name) {
        None => Ok(None),
        Some(raw) => raw.parse::<T>().map(Some).map_err(|_| {
            eprintln!("{}", i18n::cli_flag_not_integer(name));
            2
        }),
    }
}

fn backend_arg(args: &[String]) -> Result<String, i32> {
    let raw = arg(args, "--backend").unwrap_or_else(|| "auto".to_string());
    let value = raw.trim().to_ascii_lowercase();
    match value.as_str() {
        "auto" | "cpu" | "gpu" => Ok(value),
        _ => {
            eprintln!("{}", i18n::cli_backend_unknown(&raw));
            Err(2)
        }
    }
}

fn audio_seconds_arg(args: &[String]) -> Result<Option<f64>, i32> {
    match arg(args, "--audio-seconds") {
        None => Ok(None),
        Some(raw) => raw.parse::<f64>().map(Some).map_err(|_| {
            eprintln!("{}", i18n::cli_flag_not_number("--audio-seconds"));
            2
        }),
    }
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

/// `--vad-refine` / `--no-vad-refine` 覆盖本趟精修开关（同传以关为准）。
/// 只写一份：转写与 align 两条路径都调它，别再各自抄一遍。
fn apply_vad_refine_flags(settings: &mut Settings, args: &[String]) {
    if flag(args, "--vad-refine") {
        settings.vad_refine = true;
    }
    if flag(args, "--no-vad-refine") {
        settings.vad_refine = false;
    }
}

/// timeline 边车默认不写：只有显式 `--timeline` 才写；`--no-timeline` 保留
/// 兼容（老脚本还在传），且两者同传时以关为准（显式抑制优先）。
fn timeline_requested(args: &[String]) -> bool {
    flag(args, "--timeline") && !flag(args, "--no-timeline")
}

fn require_arg(args: &[String], name: &str) -> Result<String, CliError> {
    arg(args, name).ok_or_else(|| (2, i18n::cli_missing_required(name)))
}

fn is_help(s: &str) -> bool {
    matches!(s, "--help" | "-h" | "help")
}

#[cfg(test)]
mod tests {
    use super::*;
    use oneasr_core::model::MODELS;
    use oneasr_core::sentence_boundary::SourceSentence;

    #[test]
    fn timeline_sidecar_is_opt_in_only() {
        let none: Vec<String> = Vec::new();
        assert!(!timeline_requested(&none), "默认不写边车");
        assert!(timeline_requested(&["--timeline".to_owned()]));
        assert!(!timeline_requested(&["--no-timeline".to_owned()]));
        assert!(
            !timeline_requested(&["--timeline".to_owned(), "--no-timeline".to_owned()]),
            "同传以 --no-timeline 为准"
        );
    }

    #[test]
    fn vad_refine_flags_override_saved_setting() {
        let mut s = Settings::default();
        apply_vad_refine_flags(&mut s, &["--vad-refine".to_owned()]);
        assert!(s.vad_refine, "--vad-refine 应把精修打开");
        apply_vad_refine_flags(&mut s, &["--no-vad-refine".to_owned()]);
        assert!(!s.vad_refine, "--no-vad-refine 应把精修关掉");
        // 同传以关为准（和 --timeline 同一套口径）。
        let mut both = Settings::default();
        apply_vad_refine_flags(
            &mut both,
            &["--vad-refine".to_owned(), "--no-vad-refine".to_owned()],
        );
        assert!(!both.vad_refine, "两个都传时以关为准");

        let saved = Settings {
            vad_refine: true,
            ..Settings::default()
        };
        let mut run = Settings::default();
        apply_saved_model_config(&mut run, &saved);
        assert!(run.vad_refine, "已保存的精修开关要带进转写路径");
    }

    fn root_with_all_asr_variants(tag: &str) -> std::path::PathBuf {
        let root = env::temp_dir().join(format!("oneasr-asr-pick-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for id in [
            ModelId::Qwen3Asr06B,
            ModelId::Qwen3Asr17B,
            ModelId::Qwen3Asr06BInt8,
            ModelId::Qwen3Asr17BInt8,
        ] {
            std::fs::create_dir_all(root.join("models").join(id.as_str())).unwrap();
        }
        root
    }

    #[test]
    fn an_explicit_asr_flag_beats_the_installed_scan() {
        let root = root_with_all_asr_variants("explicit");
        let mut s = Settings::default();
        apply_app_root_paths(
            &mut s,
            &root,
            &root,
            Some(AsrPick::Exact(ModelId::Qwen3Asr17BInt8)),
            None,
        );

        assert_eq!(s.asr_model, ModelId::Qwen3Asr17BInt8.as_str());
        assert_eq!(
            s.asr_model_dir,
            root.join("models").join(ModelId::Qwen3Asr17BInt8.as_str()),
            "显式指定必须赢过扫描到的 0.6B"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn without_the_flag_the_installed_scan_still_runs() {
        let root = root_with_all_asr_variants("scan");
        let mut s = Settings::default();
        apply_app_root_paths(&mut s, &root, &root, None, None);

        assert_eq!(s.asr_model, ModelId::Qwen3Asr06B.as_str());
        assert_eq!(
            s.asr_model_dir,
            root.join("models").join(ModelId::Qwen3Asr06B.as_str())
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_asr_flag_naming_a_size_that_is_not_installed_is_not_silently_swapped() {
        let root = root_with_all_asr_variants("missing");
        for id in [ModelId::Qwen3Asr17B, ModelId::Qwen3Asr17BInt8] {
            std::fs::remove_dir_all(root.join("models").join(id.as_str())).unwrap();
        }
        let mut s = Settings::default();
        apply_app_root_paths(
            &mut s,
            &root,
            &root,
            Some(AsrPick::Size(ModelId::Qwen3Asr17B)),
            None,
        );
        assert_eq!(
            s.asr_model_dir,
            root.join("models").join(ModelId::Qwen3Asr17B.as_str()),
            "没装就该保留它自己的路径报错，而不是回退去跑已装的 0.6B"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_asr_size_alias_falls_back_to_the_installed_int8_sibling() {
        let root = root_with_all_asr_variants("int8-only");
        std::fs::remove_dir_all(root.join("models").join(ModelId::Qwen3Asr17B.as_str())).unwrap();
        let mut s = Settings::default();
        apply_app_root_paths(
            &mut s,
            &root,
            &root,
            Some(AsrPick::Size(ModelId::Qwen3Asr17B)),
            None,
        );
        assert_eq!(s.asr_model, ModelId::Qwen3Asr17BInt8.as_str());
        assert_eq!(
            s.asr_model_dir,
            root.join("models").join(ModelId::Qwen3Asr17BInt8.as_str()),
            "尺寸级指定：同尺寸的 int8 装了就该用它，而不是报缺目录"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_asr_size_alias_prefers_fp16_when_both_variants_are_installed() {
        let root = root_with_all_asr_variants("fp16-first");
        let mut s = Settings::default();
        apply_app_root_paths(
            &mut s,
            &root,
            &root,
            Some(AsrPick::Size(ModelId::Qwen3Asr17B)),
            None,
        );
        assert_eq!(
            s.asr_model_dir,
            root.join("models").join(ModelId::Qwen3Asr17B.as_str())
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fp16_preference_is_global_across_data_and_app_roots() {
        let data = root_with_all_asr_variants("xroot-data");
        let app = root_with_all_asr_variants("xroot-app");

        for id in [
            ModelId::Qwen3Asr06B,
            ModelId::Qwen3Asr17B,
            ModelId::Qwen3Asr06BInt8,
        ] {
            std::fs::remove_dir_all(data.join("models").join(id.as_str())).unwrap();
        }
        for id in [
            ModelId::Qwen3Asr06B,
            ModelId::Qwen3Asr17BInt8,
            ModelId::Qwen3Asr06BInt8,
        ] {
            std::fs::remove_dir_all(app.join("models").join(id.as_str())).unwrap();
        }
        let want = app.join("models").join(ModelId::Qwen3Asr17B.as_str());

        let mut explicit = Settings::default();
        apply_app_root_paths(
            &mut explicit,
            &app,
            &data,
            Some(AsrPick::Size(ModelId::Qwen3Asr17B)),
            None,
        );
        assert_eq!(
            explicit.asr_model_dir, want,
            "点名尺寸：app_root 的 fp16 必须赢过 data_root 的 int8"
        );

        let mut scanned = Settings::default();
        apply_app_root_paths(&mut scanned, &app, &data, None, None);
        assert_eq!(
            scanned.asr_model_dir, want,
            "不带旗标：扫描同样要全局 fp16 优先"
        );

        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn an_exact_asr_directory_name_never_falls_back_to_another_variant() {
        let root = root_with_all_asr_variants("exact-no-fallback");
        std::fs::remove_dir_all(root.join("models").join(ModelId::Qwen3Asr17BInt8.as_str()))
            .unwrap();
        let mut s = Settings::default();
        apply_app_root_paths(
            &mut s,
            &root,
            &root,
            Some(AsrPick::Exact(ModelId::Qwen3Asr17BInt8)),
            None,
        );
        assert_eq!(
            s.asr_model_dir,
            root.join("models").join(ModelId::Qwen3Asr17BInt8.as_str()),
            "具体目录名只认它自己：宁可报缺，也不能悄悄用同尺寸的 fp16"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_aligner_flag_naming_a_missing_engine_is_not_silently_swapped() {
        let root = env::temp_dir().join(format!("oneasr-align-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("models").join(ModelId::OmniAsrCtc300M.as_str()))
            .unwrap();
        let mut s = Settings::default();
        apply_app_root_paths(&mut s, &root, &root, None, Some(ModelId::QwenAlignUltra));
        assert_eq!(s.aligner_model, ModelId::QwenAlignUltra.as_str());
        assert_eq!(
            s.aligner_model_dir,
            root.join("models").join(ModelId::QwenAlignUltra.as_str()),
            "没装就该指向它自己并报缺，而不是退回已装的 CTC"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn aligner_scan_prefers_the_default_engine_then_falls_back() {
        let root = env::temp_dir().join(format!("oneasr-align-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for id in [ModelId::QwenAlignUltra, ModelId::OmniAsrCtc300M] {
            std::fs::create_dir_all(root.join("models").join(id.as_str())).unwrap();
        }

        let mut both = Settings::default();
        apply_app_root_paths(&mut both, &root, &root, None, None);
        assert_eq!(both.aligner_model, ModelId::QwenAlignUltra.as_str());
        assert_eq!(
            both.aligner_model_dir,
            root.join("models").join(ModelId::QwenAlignUltra.as_str()),
            "两个都装了就该用默认的 Qwen"
        );

        std::fs::remove_dir_all(root.join("models").join(ModelId::QwenAlignUltra.as_str()))
            .unwrap();
        let mut ctc_only = Settings::default();
        apply_app_root_paths(&mut ctc_only, &root, &root, None, None);
        assert_eq!(
            ctc_only.aligner_model,
            ModelId::OmniAsrCtc300M.as_str(),
            "Qwen 没装时才退已装的 CTC"
        );
        assert_eq!(
            ctc_only.aligner_model_dir,
            root.join("models").join(ModelId::OmniAsrCtc300M.as_str())
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_asr_arg_keeps_the_granularity_the_user_typed() {
        assert_eq!(
            parse_asr_arg("1.7b"),
            Some(AsrPick::Size(ModelId::Qwen3Asr17B))
        );
        assert_eq!(
            parse_asr_arg("0.6B"),
            Some(AsrPick::Size(ModelId::Qwen3Asr06B))
        );
        assert_eq!(
            parse_asr_arg(" 1.7B "),
            Some(AsrPick::Size(ModelId::Qwen3Asr17B))
        );

        assert_eq!(
            parse_asr_arg(ModelId::Qwen3Asr17BInt8.as_str()),
            Some(AsrPick::Exact(ModelId::Qwen3Asr17BInt8))
        );
        assert_eq!(
            ModelId::Qwen3Asr17BInt8.as_str(),
            "Qwen3-ASR-1.7B-int8",
            "完整目录名走的是目录级，夹具依赖这个字面名"
        );
        assert_eq!(
            AsrPick::Size(ModelId::Qwen3Asr17B).candidates(),
            vec![ModelId::Qwen3Asr17B, ModelId::Qwen3Asr17BInt8]
        );
        assert_eq!(
            AsrPick::Exact(ModelId::Qwen3Asr17BInt8).candidates(),
            vec![ModelId::Qwen3Asr17BInt8]
        );

        assert_eq!(
            parse_asr_arg("0.6b-int8"),
            Some(AsrPick::Exact(ModelId::Qwen3Asr06BInt8))
        );
        assert_eq!(
            parse_asr_arg("1.7B-INT8"),
            Some(AsrPick::Exact(ModelId::Qwen3Asr17BInt8))
        );
        assert_eq!(
            parse_asr_arg("sensevoice"),
            Some(AsrPick::Exact(ModelId::SenseVoiceSmall))
        );
        assert_eq!(
            parse_asr_arg(" SenseVoiceSmall "),
            Some(AsrPick::Exact(ModelId::SenseVoiceSmall)),
            "安装目录名也能直接当 --asr 的值"
        );
        assert_eq!(parse_asr_arg("ctc"), None, "对齐器的别名不该被认成识别模型");
        assert_eq!(parse_asr_arg("nope"), None);
        assert_eq!(
            parse_asr_arg("cohere"),
            Some(AsrPick::Exact(ModelId::CohereTranscribe2B)),
            "cohere 指标准版"
        );
        assert_eq!(
            parse_asr_arg("nano"),
            Some(AsrPick::Exact(ModelId::CohereTranscribeNano)),
            "nano 是独立的一张卡"
        );
        assert_eq!(
            parse_asr_arg("cohere-nano-int8"),
            Some(AsrPick::Exact(ModelId::CohereTranscribeNanoInt8)),
            "cohere-nano-int8 指 Nano 的量化版"
        );
        assert_eq!(
            parse_asr_arg("cohere-int8"),
            Some(AsrPick::Exact(ModelId::CohereTranscribe2BInt8)),
            "cohere-int8 指 2.0 的量化版"
        );
    }

    #[test]
    fn download_arg_resolves_every_catalog_directory_name() {
        assert_eq!(ModelId::all().count(), MODELS.len(), "catalog 清单只有一处");
        for id in ModelId::all() {
            let pick = parse_download_arg(id.as_str())
                .unwrap_or_else(|| panic!("目录名 {} 必须认得", id.as_str()));
            assert_eq!(pick.target, id, "目录名 {} 必须落到它自己", id.as_str());
            assert_eq!(pick.candidates, vec![id], "目录级写法只有一个候选");
        }
    }

    #[test]
    fn download_arg_resolves_the_friendly_aliases() {
        let size = parse_download_arg(" 0.6B ").expect("0.6b");
        assert_eq!(size.target, ModelId::Qwen3Asr06B);
        assert_eq!(
            size.candidates,
            vec![ModelId::Qwen3Asr06B, ModelId::Qwen3Asr06BInt8],
            "尺寸级别名：同尺寸的 int8 也算这个尺寸已装"
        );

        assert_eq!(
            parse_download_arg("1.7b").unwrap().candidates,
            vec![ModelId::Qwen3Asr17B, ModelId::Qwen3Asr17BInt8]
        );
        for (raw, want) in [
            ("0.6b-int8", ModelId::Qwen3Asr06BInt8),
            ("1.7B-INT8", ModelId::Qwen3Asr17BInt8),
        ] {
            let quantized = parse_download_arg(raw).unwrap_or_else(|| panic!("{raw} 必须认得"));
            assert_eq!(quantized.target, want, "{raw}");
            assert_eq!(
                quantized.candidates,
                vec![want],
                "点名了量化版就只认它，不许换成 fp16"
            );
        }

        assert_eq!(
            parse_download_arg("ctc").unwrap().target,
            ModelId::OmniAsrCtc300M
        );
        assert_eq!(
            parse_download_arg("qwen").unwrap().target,
            ModelId::QwenAlignUltra
        );
        assert_eq!(
            parse_download_arg("qwen-align").unwrap().target,
            ModelId::QwenAlignUltra
        );

        assert_eq!(
            parse_download_arg("sensevoice").unwrap().target,
            ModelId::SenseVoiceSmall
        );
    }

    #[test]
    fn download_arg_refuses_unknown_ids() {
        for raw in ["", "  ", "nope", "0.6", "0.6b-int4", "align", "--model"] {
            assert!(parse_download_arg(raw).is_none(), "raw={raw:?}");
        }

        assert!(parse_asr_arg("ctc").is_none());
    }

    #[test]
    fn download_gate_scans_candidates_before_roots() {
        use std::cell::RefCell;

        let data = env::temp_dir().join("oneasr-dl-gate-data");
        let app = env::temp_dir().join("oneasr-dl-gate-app");
        let roots = [data.as_path(), app.as_path()];
        let candidates = [ModelId::Qwen3Asr17B, ModelId::Qwen3Asr17BInt8];
        let dirs_for = |id: ModelId| -> Vec<PathBuf> {
            roots
                .iter()
                .map(|root| root.join("models").join(id.as_str()))
                .collect()
        };

        let seen = RefCell::new(Vec::new());
        let found = first_ready(&candidates, dirs_for, |id, dir| {
            seen.borrow_mut().push((id, dir.to_path_buf()));
            id == ModelId::Qwen3Asr17BInt8 && dir.starts_with(&data)
        });
        assert_eq!(
            found,
            Some((
                ModelId::Qwen3Asr17BInt8,
                data.join("models").join(ModelId::Qwen3Asr17BInt8.as_str())
            ))
        );
        assert_eq!(
            seen.into_inner(),
            vec![
                (
                    ModelId::Qwen3Asr17B,
                    data.join("models").join(ModelId::Qwen3Asr17B.as_str())
                ),
                (
                    ModelId::Qwen3Asr17B,
                    app.join("models").join(ModelId::Qwen3Asr17B.as_str())
                ),
                (
                    ModelId::Qwen3Asr17BInt8,
                    data.join("models").join(ModelId::Qwen3Asr17BInt8.as_str())
                ),
            ],
            "fp16 的两个根没问完，就不该轮到 int8"
        );
    }

    #[test]
    fn download_gate_uses_each_models_configured_dir() {
        let (root, asr, aligner, sensevoice) = fake_model_dirs("download-dirs");
        let saved = Settings {
            model_dirs: [
                (ModelId::Qwen3Asr06B.as_str().to_string(), asr.clone()),
                (
                    ModelId::QwenAlignUltra.as_str().to_string(),
                    aligner.clone(),
                ),
                (
                    ModelId::SenseVoiceSmall.as_str().to_string(),
                    sensevoice.clone(),
                ),
            ]
            .into_iter()
            .collect(),
            ..Settings::default()
        };
        assert_eq!(
            installed_model(&DownloadPick::one(ModelId::Qwen3Asr06B), |id| vec![
                configured_model_dir(&saved, id)
            ]),
            Some((ModelId::Qwen3Asr06B, asr))
        );
        assert_eq!(
            installed_model(&DownloadPick::one(ModelId::QwenAlignUltra), |id| vec![
                configured_model_dir(&saved, id)
            ]),
            Some((ModelId::QwenAlignUltra, aligner))
        );
        assert_eq!(
            configured_model_dir(&saved, ModelId::SenseVoiceSmall),
            sensevoice
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn hotword_group(id: &str, name: &str, words: &str) -> oneasr_core::HotwordGroup {
        oneasr_core::HotwordGroup {
            id: id.into(),
            name: name.into(),
            words: words.into(),
            language: String::new(),
        }
    }

    fn hotword_store(groups: Vec<oneasr_core::HotwordGroup>) -> HotwordStore {
        HotwordStore {
            groups,
            default_group: None,
            default_group_enabled: false,
            top_k: 7,
            threshold: 0.42,
        }
    }

    #[test]
    fn cli_hotword_group_resolves_by_id() {
        let store = hotword_store(vec![
            hotword_group("default", "", ""),
            hotword_group("terms", "术语表", "甲词, 乙词"),
        ]);
        let run = resolve_cli_hotwords(
            &store,
            ModelId::Qwen3Asr06B,
            Some("terms"),
            None,
            "zh",
            i18n::UiLang::Zh,
        )
        .expect("按 id 必须命中")
        .expect("给了组旗标就该有 run");
        assert_eq!(run.group_id, "terms");
        assert_eq!(run.text, "甲词, 乙词");
        assert_eq!(run.top_k, 7, "调参要沿用库里存的");
        assert_eq!(run.threshold, 0.42);
        assert!(run.is_usable());
    }

    #[test]
    fn cli_hotword_group_language_mismatch_is_refused() {
        let mut store = hotword_store(vec![
            hotword_group("default", "", ""),
            hotword_group("zhg", "中文组", "甲词"),
        ]);
        store.groups[1].language = "zh".into();
        assert_eq!(
            resolve_cli_hotwords(
                &store,
                ModelId::Qwen3Asr06B,
                Some("zhg"),
                None,
                "en",
                i18n::UiLang::Zh
            )
            .unwrap_err(),
            2
        );
    }

    #[test]
    fn cli_hotword_group_resolves_by_name() {
        let store = hotword_store(vec![
            hotword_group("default", "", ""),
            hotword_group("g1", "Glossary", "alpha"),
        ]);
        for query in ["Glossary", "glossary", "GLOSSARY"] {
            let run = resolve_cli_hotwords(
                &store,
                ModelId::Qwen3Asr06B,
                Some(query),
                None,
                "zh",
                i18n::UiLang::Zh,
            )
            .expect("组名必须命中")
            .expect("run");
            assert_eq!(run.group_id, "g1", "query={query}");
        }
    }

    #[test]
    fn cli_hotword_group_name_collision_is_refused() {
        let store = hotword_store(vec![
            hotword_group("default", "", ""),
            hotword_group("g1", "甲", "a"),
            hotword_group("g2", "甲", "b"),
        ]);
        assert_eq!(
            resolve_cli_hotwords(
                &store,
                ModelId::Qwen3Asr06B,
                Some("甲"),
                None,
                "zh",
                i18n::UiLang::Zh
            )
            .unwrap_err(),
            2
        );
    }

    #[test]
    fn cli_hotword_group_unknown_is_refused() {
        let store = hotword_store(vec![hotword_group("default", "", "")]);
        assert_eq!(
            resolve_cli_hotwords(
                &store,
                ModelId::Qwen3Asr06B,
                Some("nope"),
                None,
                "zh",
                i18n::UiLang::Zh
            )
            .unwrap_err(),
            2
        );
    }

    #[test]
    fn cli_hotword_flags_are_mutually_exclusive() {
        let store = hotword_store(vec![hotword_group("default", "", "")]);
        assert_eq!(
            resolve_cli_hotwords(
                &store,
                ModelId::Qwen3Asr06B,
                Some("default"),
                Some("甲"),
                "zh",
                i18n::UiLang::Zh
            )
            .unwrap_err(),
            2
        );
    }

    #[test]
    fn cli_without_hotword_flags_resolves_to_none() {
        let store = hotword_store(vec![hotword_group("default", "", "")]);
        assert_eq!(
            resolve_cli_hotwords(
                &store,
                ModelId::Qwen3Asr06B,
                None,
                None,
                "zh",
                i18n::UiLang::Zh
            )
            .unwrap(),
            None
        );
    }

    #[test]
    fn cli_inline_hotwords_carry_the_store_knobs() {
        let store = hotword_store(vec![hotword_group("default", "", "")]);
        let run = resolve_cli_hotwords(
            &store,
            ModelId::Qwen3Asr06B,
            None,
            Some("窦神归来, 柳宗元"),
            "zh",
            i18n::UiLang::Zh,
        )
        .expect("即席词表必须解析出来")
        .expect("run");
        assert_eq!(run.text, "窦神归来, 柳宗元");
        assert_eq!(run.group_id, "cli");
        assert!(
            !run.group_name.trim().is_empty(),
            "报错与 banner 要有个名字"
        );
        assert_eq!(run.word_count(), 2);
        assert_eq!(run.top_k, 7);
        assert_eq!(run.threshold, 0.42);
    }

    #[test]
    fn cli_inline_hotwords_must_contain_words() {
        let store = hotword_store(vec![hotword_group("default", "", "")]);
        for raw in ["", "   ", ",,,", "，", " , \n , "] {
            assert_eq!(
                resolve_cli_hotwords(
                    &store,
                    ModelId::Qwen3Asr06B,
                    None,
                    Some(raw),
                    "zh",
                    i18n::UiLang::Zh
                )
                .unwrap_err(),
                2,
                "raw={raw:?}"
            );
        }
    }

    #[test]
    fn app_root_paths_also_find_the_sensevoice_model_dir() {
        let root = env::temp_dir().join(format!("oneasr-sensevoice-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("models").join(ModelId::SenseVoiceSmall.as_str());
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Settings::default();
        apply_app_root_paths(&mut s, &root, &root, None, None);
        assert_eq!(s.sensevoice_model_dir, dir);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn sentence(id: usize, text: &str) -> SourceSentence {
        SourceSentence {
            sentence_id: id,
            start_ms: id as u64 * 1000,
            end_ms: id as u64 * 1000 + 900,
            text: text.to_string(),
            word_start: 0,
            word_end: 1,
            chunk_start: 0,
            chunk_end: 1,
        }
    }

    #[test]
    fn rendered_txt_body_keeps_english_sentences_separate() {
        let sentences = [
            sentence(1, "Hello world."),
            sentence(2, "Second sentence."),
            sentence(3, "Third one."),
        ];
        assert_eq!(
            rendered_txt_body(&sentences),
            "Hello world.\nSecond sentence.\nThird one.\n"
        );
    }

    fn fake_model_dirs(tag: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let root = env::temp_dir().join(format!("oneasr-cli-status-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let asr = oneasr_core::model::testing::install_catalog_dir(ModelId::Qwen3Asr06B, &root);
        let aligner =
            oneasr_core::model::testing::install_catalog_dir(ModelId::QwenAlignUltra, &root);
        let sensevoice =
            oneasr_core::model::testing::install_catalog_dir(ModelId::SenseVoiceSmall, &root);
        (root, asr, aligner, sensevoice)
    }

    fn settings_with_all_models(asr: &Path, aligner: &Path, sensevoice: &Path) -> Settings {
        Settings {
            asr_model: ModelId::Qwen3Asr06B.as_str().into(),
            asr_model_dir: asr.to_path_buf(),
            aligner_model_dir: aligner.to_path_buf(),
            sensevoice_model_dir: sensevoice.to_path_buf(),
            ui_language: "zh".into(),
            ..Settings::default()
        }
    }

    fn hotword_run(words: &str) -> HotwordRun {
        HotwordRun {
            group_id: "cli".into(),
            group_name: "测试组".into(),
            text: words.into(),
            top_k: 7,
            threshold: 0.42,
        }
    }

    #[test]
    fn status_json_lists_the_three_slots_and_all_catalog_entries() {
        let (root, asr, aligner, sensevoice) = fake_model_dirs("json");
        let settings = settings_with_all_models(&asr, &aligner, &sensevoice);
        let models_root = root.join("models");

        for id in ModelId::all() {
            std::fs::create_dir_all(models_root.join(id.as_str())).unwrap();
        }
        let report = status_report(&settings, &root, &root, &models_root);
        let value = report.to_json();

        assert_eq!(value["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(value["app_root"], root.display().to_string());
        assert_eq!(value["data_root"], root.display().to_string());
        assert_eq!(value["models_root"], models_root.display().to_string());
        assert_eq!(value["backend"], "auto");
        assert_eq!(value["language"], "zh");

        assert_eq!(value["ui_language"], "zh");

        for (key, dir, id) in [
            ("asr", &asr, ModelId::Qwen3Asr06B),
            ("aligner", &aligner, ModelId::QwenAlignUltra),
            ("sensevoice", &sensevoice, ModelId::SenseVoiceSmall),
        ] {
            assert_eq!(value["models"][key]["id"], id.as_str(), "{key}");
            assert_eq!(
                value["models"][key]["dir"],
                dir.display().to_string(),
                "{key}"
            );
            assert_eq!(value["models"][key]["ready"], true, "{key}");
            assert_eq!(
                value["models"][key]["error"],
                serde_json::Value::Null,
                "{key}: 就绪时 error 必须是 null"
            );
        }
        assert!(report.can_start_ok(), "{:?}", report.can_start_reason);
        assert_eq!(value["can_start"]["ok"], true);
        assert_eq!(value["can_start"]["reason"], serde_json::Value::Null);

        let catalog = value["catalog"].as_array().expect("catalog 必须是数组");
        assert_eq!(catalog.len(), MODELS.len());
        assert_eq!(ModelId::all().count(), MODELS.len(), "catalog 清单只有一处");
        let roles: Vec<Vec<&str>> = catalog
            .iter()
            .map(|entry| {
                entry["roles"]
                    .as_array()
                    .map(|roles| roles.iter().filter_map(|role| role.as_str()).collect())
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(
            roles,
            vec![
                vec!["asr"],
                vec!["asr"],
                vec!["asr"],
                vec!["asr"],
                vec!["asr"],
                vec!["asr"],
                vec!["asr"],
                vec!["asr"],
                vec!["asr"],
                vec!["aligner"],
                vec!["aligner"],
                vec!["asr"],
            ],
            "SenseVoiceSmall 是最后一项，已经当 ASR 就不再按热词模型计"
        );
        for (entry, id) in catalog.iter().zip(ModelId::all()) {
            assert_eq!(entry["id"], id.as_str());
            assert_eq!(
                entry["dir"],
                models_root.join(id.as_str()).display().to_string()
            );

            assert_eq!(entry["ready"], false, "{} 不该就绪", id.as_str());
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn status_lists_sensevoice_once_when_it_is_the_asr() {
        let (root, asr, aligner, sensevoice) = fake_model_dirs("sv-asr");
        let _ = (&asr, &aligner);

        let mut settings = Settings {
            asr_model: ModelId::SenseVoiceSmall.as_str().into(),
            asr_model_dir: sensevoice.clone(),
            sensevoice_model_dir: sensevoice.clone(),
            ui_language: "zh".into(),
            ..Settings::default()
        };
        settings.normalize();
        assert_eq!(
            settings.model_dirs.get(ModelId::SenseVoiceSmall.as_str()),
            Some(&sensevoice),
            "两处目录收敛到同一个键"
        );

        let report = status_report(&settings, &root, &root, &root.join("models"));
        let rows = status_model_rows(&report);
        let sensevoice_rows: Vec<&str> = rows
            .iter()
            .filter(|(_, slot)| slot.id == ModelId::SenseVoiceSmall.as_str())
            .map(|(role, _)| *role)
            .collect();
        assert_eq!(sensevoice_rows, ["asr"], "同一个模型不该在状态里出现两次");
        assert!(
            rows.iter().all(|(role, _)| *role != "sensevoice"),
            "选中它当 ASR 时不再单独报热词行"
        );

        let value = report.to_json();
        assert_eq!(
            value["models"]["asr"]["id"],
            ModelId::SenseVoiceSmall.as_str()
        );
        assert_eq!(
            value["models"]["sensevoice"]["id"],
            ModelId::SenseVoiceSmall.as_str()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn status_json_exposes_core_media_exts() {
        let (root, asr, aligner, sensevoice) = fake_model_dirs("media-exts");
        let settings = settings_with_all_models(&asr, &aligner, &sensevoice);
        let report = status_report(&settings, &root, &root, &root.join("models"));

        let value = report.to_json();
        let exts: Vec<&str> = value["media_exts"]
            .as_array()
            .expect("media_exts 必须是数组")
            .iter()
            .map(|v| v.as_str().expect("扩展名必须是字符串"))
            .collect();
        assert_eq!(exts, oneasr_core::media::supported_exts());
        assert!(exts.contains(&"wav"), "{exts:?}");
        assert!(exts.contains(&"mp4"), "{exts:?}");
        for ext in &exts {
            assert_eq!(*ext, ext.to_ascii_lowercase(), "必须全小写: {ext}");
            assert!(!ext.starts_with('.'), "必须不带点: {ext}");
        }
        let transcript_exts: Vec<&str> = value["transcript_exts"]
            .as_array()
            .expect("transcript_exts 必须是数组")
            .iter()
            .map(|v| v.as_str().expect("扩展名必须是字符串"))
            .collect();
        assert_eq!(
            transcript_exts,
            oneasr_core::transcript::TRANSCRIPT_EXTS,
            "壳的配对 / 过滤器读这张表"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn status_reports_missing_models_with_a_reason_and_can_start_false() {
        let root =
            env::temp_dir().join(format!("oneasr-cli-status-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let settings = Settings {
            asr_model_dir: root.join("no-asr"),
            aligner_model_dir: root.join("no-aligner"),
            sensevoice_model_dir: root.join("no-sensevoice"),
            ui_language: "zh".into(),
            ..Settings::default()
        };
        let report = status_report(&settings, &root, &root, &root.join("models"));
        let value = report.to_json();

        assert_eq!(value["models"]["asr"]["ready"], false);
        let reason = value["models"]["asr"]["error"]
            .as_str()
            .expect("未就绪必须给原因");
        assert!(!reason.trim().is_empty());
        assert_eq!(value["can_start"]["ok"], false);
        assert!(
            value["can_start"]["reason"]
                .as_str()
                .is_some_and(|r| !r.trim().is_empty()),
            "can_start 的 reason 就是它的错误串"
        );
        assert!(!report.can_start_ok());
    }

    #[test]
    fn status_overrides_answer_for_this_row() {
        let (root, asr, aligner, sensevoice) = fake_model_dirs("overrides");
        let _ = (&aligner, &sensevoice);

        let base = Settings {
            asr_model: ModelId::Qwen3Asr06B.as_str().into(),
            asr_model_dir: asr.clone(),
            aligner_model_dir: root.join("no-aligner"),
            sensevoice_model_dir: root.join("no-sensevoice"),
            ui_language: "zh".into(),
            ..Settings::default()
        };
        assert!(base.can_start().is_err(), "默认（SRT 开着）要有对齐模型");

        let mut txt_only = base.clone();
        apply_status_overrides(
            &mut txt_only,
            &["--txt".to_string(), "--no-srt".to_string()],
        )
        .unwrap();
        assert!(txt_only.can_start().is_ok(), "{:?}", txt_only.can_start());

        let mut txt_with_srt = base.clone();
        apply_status_overrides(&mut txt_with_srt, &["--txt".to_string()]).unwrap();
        assert!(txt_with_srt.output_srt, "--txt 不许顺手关掉 SRT");
        assert!(
            txt_with_srt.can_start().is_err(),
            "SRT 还开着就必须有对齐模型，否则门禁会放行一个跑不起来的任务"
        );

        let txt_base = Settings {
            output_srt: false,
            output_txt: true,
            ..base.clone()
        };
        let mut ja = txt_base.clone();
        ja.hotword_run = Some(hotword_run("甲词"));
        apply_status_overrides(&mut ja, &["--language".to_string(), "ja".to_string()]).unwrap();
        assert!(ja.can_start().is_ok(), "{:?}", ja.can_start());
        let mut zh = txt_base.clone();
        zh.hotword_run = Some(hotword_run("甲词"));
        apply_status_overrides(&mut zh, &["--language".to_string(), "zh".to_string()]).unwrap();
        assert!(zh.can_start().is_err(), "中文 + 热词组但缺粗转模型必须拦");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn align_needs_a_timestamped_output() {
        assert!(check_align_outputs(false, false, false, false).is_ok());
        assert!(check_align_outputs(true, false, true, false).is_ok());
        assert!(
            check_align_outputs(false, true, false, false).is_ok(),
            "VTT 也带时间轴"
        );
        assert!(
            check_align_outputs(true, false, false, true).is_ok(),
            "LRC 也带时间轴"
        );

        assert!(check_align_outputs(true, false, false, false).is_err());

        let err = check_align_outputs(true, false, false, false).unwrap_err();
        assert!(
            err.contains("SRT") && err.contains("ASS") && err.contains("LRC"),
            "{err}"
        );
    }

    #[test]
    fn align_rejects_a_txt_only_output_before_anything_else() {
        let dir = env::temp_dir().join("oneasr-cli-align-output-gate");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("clip.mp4");
        let text = dir.join("clip.txt");
        std::fs::write(&audio, b"not really a video").unwrap();
        std::fs::write(&text, "第一行。\n第二行。\n").unwrap();

        let args = |extra: &[&str]| -> Vec<String> {
            let mut v = vec![
                "--audio".to_string(),
                audio.to_string_lossy().to_string(),
                "--text".to_string(),
                text.to_string_lossy().to_string(),
            ];
            v.extend(extra.iter().map(|s| s.to_string()));
            v
        };

        assert_eq!(cmd_align(&args(&["--no-srt", "--txt"])).unwrap_err(), 2);

        assert_eq!(cmd_align(&args(&["--no-srt"])).unwrap_err(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn output_flags_restore_the_gui_output_mode() {
        let dir = env::temp_dir().join("oneasr-cli-output-mode");
        let mut next_to_source = Settings {
            output_dir: env::temp_dir().join("headless-output"),
            save_next_to_source: false,
            ..Settings::default()
        };
        apply_output_flags(&mut next_to_source, Some(dir.clone()), true);
        assert_eq!(next_to_source.output_dir, dir);
        assert!(next_to_source.save_next_to_source);

        let mut fixed_dir = Settings {
            save_next_to_source: false,
            ..Settings::default()
        };
        apply_output_flags(&mut fixed_dir, Some(dir.clone()), false);
        assert_eq!(fixed_dir.output_dir, dir);
        assert!(!fixed_dir.save_next_to_source);
    }

    #[test]
    fn transcript_json_reports_stats_and_rate() {
        let t = oneasr_core::transcript::parse_transcript(
            oneasr_core::transcript::TranscriptKind::Plain,
            "第一行。\n第二行。",
        )
        .unwrap();
        let v = transcript_json(&t, Some(4.0));
        assert_eq!(v["lines"], 2);
        assert_eq!(v["chars"], t.char_count());
        assert_eq!(v["dropped_timecodes"], false);
        assert_eq!(v["speech_rate"]["spaced"], false, "中文按字算");
        assert!(
            v["speech_rate"]["per_second"].as_f64().is_some(),
            "给了时长就必须有语速"
        );
    }

    #[test]
    fn transcript_split_json_keeps_the_source_kind() {
        let t = oneasr_core::transcript::parse_transcript(
            oneasr_core::transcript::TranscriptKind::SubRip,
            "1\n00:00:01,000 --> 00:00:03,000\n第一行。\n第二行。\n",
        )
        .unwrap();
        let text = oneasr_core::sentence_boundary::break_long_lines(&t.text, "zh", "short");
        let v = transcript_text_json(&text, t.kind, None);
        assert_eq!(v["kind"], "subrip");
        assert_eq!(v["dropped_timecodes"], true);
        assert_eq!(v["text"], text);
    }

    #[test]
    fn status_aligner_override_selects_ctc() {
        let mut s = Settings::default();
        apply_status_overrides(&mut s, &["--aligner".into(), "ctc".into()]).unwrap();
        assert_eq!(
            s.aligner_model,
            oneasr_core::ModelId::OmniAsrCtc300M.as_str()
        );
    }

    #[test]
    fn status_transcript_does_not_touch_the_timeline_aligner() {
        let mut s = Settings::default();
        apply_status_overrides(
            &mut s,
            &["--transcript".into(), "--aligner".into(), "qwen".into()],
        )
        .unwrap();
        assert_eq!(
            s.effective_aligner(),
            Some(oneasr_core::ModelId::QwenAlignUltra),
            "--aligner 选的是打轴用的对齐器；文稿路径固定 CTC，不该被它改掉"
        );
    }

    #[test]
    fn resolve_status_paths_keeps_the_selected_models() {
        let root = env::temp_dir().join(format!("oneasr-cli-status-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for id in [
            ModelId::Qwen3Asr06B,
            ModelId::Qwen3Asr17B,
            ModelId::Qwen3Asr17BInt8,
            ModelId::OmniAsrCtc300M,
        ] {
            std::fs::create_dir_all(root.join("models").join(id.as_str())).unwrap();
        }
        let selected = Settings {
            asr_model: ModelId::Qwen3Asr17B.as_str().into(),
            aligner_model: ModelId::OmniAsrCtc300M.as_str().into(),
            ..Settings::default()
        };
        let resolved = resolve_status_paths(selected, &root, &root, None);
        assert_eq!(resolved.asr_model, ModelId::Qwen3Asr17B.as_str());
        assert_eq!(
            resolved.asr_model_dir,
            root.join("models").join(ModelId::Qwen3Asr17B.as_str()),
            "点了 1.7B 就必须是 1.7B，哪怕盘上还躺着 0.6B"
        );
        assert_eq!(resolved.aligner_model, ModelId::OmniAsrCtc300M.as_str());

        let mut scanned = Settings {
            asr_model: ModelId::Qwen3Asr17B.as_str().into(),
            ..Settings::default()
        };
        apply_app_root_paths(&mut scanned, &root, &root, None, None);
        assert_eq!(scanned.asr_model, ModelId::Qwen3Asr06B.as_str());

        let mut with_pick = Settings {
            asr_model: ModelId::Qwen3Asr06B.as_str().into(),
            ..Settings::default()
        };
        with_pick.asr_dirs.insert(
            ModelId::Qwen3Asr06B.as_str().to_string(),
            root.join("picked-elsewhere"),
        );
        let resolved = resolve_status_paths(with_pick, &root, &root, None);
        assert_eq!(
            resolved.asr_model_dir,
            root.join("models").join(ModelId::Qwen3Asr06B.as_str()),
            "手选目录不参与命令行的路径解析"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn saved_model_dirs_are_per_model_and_wysiwyg() {
        let root = env::temp_dir().join(format!("oneasr-saved-dirs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let asr_custom = root.join("my-asr");
        let aligner_custom = root.join("my-aligner");

        let mut saved = Settings {
            asr_model: ModelId::Qwen3Asr17B.as_str().into(),
            aligner_model: ModelId::OmniAsrCtc300M.as_str().into(),
            ..Settings::default()
        };
        saved.asr_dirs.insert(
            ModelId::Qwen3Asr17B.as_str().to_string(),
            asr_custom.clone(),
        );
        saved.aligner_dirs.insert(
            ModelId::OmniAsrCtc300M.as_str().to_string(),
            aligner_custom.clone(),
        );

        let mut run = Settings::default();
        apply_saved_model_config(&mut run, &saved);
        run.normalize();
        pin_saved_active_dirs(&mut run);

        assert_eq!(run.asr_model_dir, asr_custom);
        assert_eq!(run.aligner_model_dir, aligner_custom);
        assert!(
            !run.asr_model_dir.is_dir(),
            "测试前提：自定义目录本来就不存在"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn size_alias_uses_each_variants_saved_dir() {
        let root = env::temp_dir().join(format!("oneasr-size-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fp16 = root.join("fp16-missing");
        let int8 = root.join("int8-present");
        std::fs::create_dir_all(&int8).unwrap();
        let saved = Settings {
            model_dirs: [
                (ModelId::Qwen3Asr06B.as_str().to_string(), fp16),
                (ModelId::Qwen3Asr06BInt8.as_str().to_string(), int8),
            ]
            .into_iter()
            .collect(),
            ..Settings::default()
        };
        assert_eq!(
            choose_saved_asr(&saved, AsrPick::Size(ModelId::Qwen3Asr06B)),
            ModelId::Qwen3Asr06BInt8
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn status_keeps_the_configured_missing_dir() {
        let root = env::temp_dir().join(format!("oneasr-status-custom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let custom = root.join("custom-asr");
        let saved = Settings {
            asr_model: ModelId::Qwen3Asr06B.as_str().into(),
            asr_dirs: [(ModelId::Qwen3Asr06B.as_str().to_string(), custom.clone())]
                .into_iter()
                .collect(),
            ..Settings::default()
        };
        let mut run = saved.clone();
        apply_saved_model_config(&mut run, &saved);
        run.normalize();
        pin_saved_active_dirs(&mut run);
        let report = status_report(&run, &root, &root, &root.join("models"));
        assert_eq!(report.asr.dir, custom);
        assert!(!report.asr.ready);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn data_root_prefers_flag_then_env_then_app_root() {
        let app = PathBuf::from("app");
        let env = PathBuf::from("env-data");
        let flag = PathBuf::from("flag-data");
        assert_eq!(
            choose_data_root(Some(flag.clone()), Some(env.clone()), &app),
            flag
        );
        assert_eq!(choose_data_root(None, Some(env.clone()), &app), env);
        assert_eq!(choose_data_root(None, None, &app), app);
    }

    #[test]
    fn script_arg_accepts_the_three_scripts_and_rejects_unknown() {
        for raw in ["original", "simplified", "traditional"] {
            assert_eq!(
                script_arg(&["--script".into(), raw.into()]).unwrap(),
                Some(raw.to_string())
            );
        }
        assert_eq!(script_arg(&[]).unwrap(), None);
        assert_eq!(
            script_arg(&["--script".into(), "Simplified".into()])
                .unwrap_err()
                .0,
            2
        );
    }

    #[test]
    fn stage_plan_counts_only_the_stages_this_run_will_have() {
        // 以需要外挂对齐器、无原生时间轴的 Qwen 0.6B 为样本。
        let srt = Settings {
            asr_model: ModelId::Qwen3Asr06B.as_str().into(),
            output_srt: true,
            ..Settings::default()
        };
        let plain = transcribe_stage_plan(&srt, &ProcessExportOptions::default());
        assert_eq!(
            plain,
            vec![
                AsrStage::Converting,
                AsrStage::Planning,
                AsrStage::LoadingAsr,
                AsrStage::Transcribing,
                AsrStage::LoadingAligner,
                AsrStage::Aligning,
                AsrStage::Exporting,
            ],
            "没热词组：条件阶段不进计划"
        );
        let progress = stage_progress(&plain, AsrStage::Transcribing).expect("在计划里");
        assert_eq!((progress.index, progress.total, progress.pct), (4, 7, 57));

        let full = Settings {
            asr_model: ModelId::Qwen3Asr06B.as_str().into(),
            language: "zh".into(),
            hotword_run: Some(hotword_run("你好")),
            ..Settings::default()
        };
        let full_plan = transcribe_stage_plan(&full, &ProcessExportOptions::default());
        assert_eq!(full_plan.len(), 8, "{full_plan:?}");
        assert_eq!(full_plan.first(), Some(&AsrStage::Converting));
        assert_eq!(full_plan.last(), Some(&AsrStage::Exporting));
        let progress = stage_progress(&full_plan, AsrStage::Transcribing).expect("在计划里");
        assert_eq!((progress.index, progress.total), (5, 8));
        assert_eq!(progress.pct, 63, "5/8 四舍五入是 63");

        assert_eq!(stage_progress(&plain, AsrStage::RoughTranscribing), None);
        let three = [
            AsrStage::Converting,
            AsrStage::Exporting,
            AsrStage::Planning,
        ];
        assert_eq!(
            stage_progress(&three, AsrStage::Exporting).map(|p| (p.index, p.pct)),
            Some((2, 67))
        );
        assert_eq!(
            stage_progress(&three, AsrStage::Planning).map(|p| (p.index, p.pct)),
            Some((3, 100))
        );

        let with_burn = [
            AsrStage::Transcribing,
            AsrStage::Exporting,
            AsrStage::Burning,
        ];
        assert_eq!(
            stage_progress_for(&with_burn, AsrStage::Burning, None).map(|p| (p.index, p.pct)),
            Some((3, 66)),
            "进入压制首帧无 audio 时也不得误报 100%"
        );
        assert_eq!(
            stage_progress_for(&with_burn, AsrStage::Burning, Some((50.0, 100.0)))
                .map(|p| (p.index, p.pct)),
            Some((3, 83))
        );
        assert_eq!(
            stage_progress_for(&with_burn, AsrStage::Burning, Some((100.0, 100.0)))
                .map(|p| (p.index, p.pct)),
            Some((3, 99)),
            "压制阶段在 done 事件前最高只报 99%"
        );

        let txt_only = Settings {
            asr_model: ModelId::Qwen3Asr06B.as_str().into(),
            output_srt: false,
            output_txt: true,
            ..Settings::default()
        };
        let export = ProcessExportOptions {
            words_json: None,
            timeline_json: false,
            timeline_cache: None,
        };
        let plan = transcribe_stage_plan(&txt_only, &export);
        assert!(!plan.contains(&AsrStage::LoadingAligner));
        assert!(!plan.contains(&AsrStage::Aligning));

        assert_eq!(
            align_stage_plan(),
            vec![
                AsrStage::Converting,
                AsrStage::LoadingAligner,
                AsrStage::Aligning,
                AsrStage::Exporting,
            ]
        );
    }

    #[test]
    fn event_json_shapes_match_the_contract() {
        let stage = stage_event(
            AsrStage::Transcribing,
            StageProgress {
                index: 6,
                total: 9,
                pct: 67,
            },
            None,
            None,
        );
        assert_eq!(stage["event"], "stage");
        assert_eq!(stage["key"], "transcribing");
        assert!(stage["label"].as_str().is_some_and(|l| !l.is_empty()));
        assert_eq!(stage["index"], 6);
        assert_eq!(stage["total"], 9);
        assert_eq!(stage["pct"], 67);

        assert!(stage.get("chunk").is_none());
        assert!(stage.get("chunkTotal").is_none());

        let chunked = stage_event(
            AsrStage::Transcribing,
            StageProgress {
                index: 6,
                total: 9,
                pct: 67,
            },
            Some((2, 5)),
            Some((30.0, 120.0)),
        );
        assert_eq!(chunked["audioDoneSec"], 30.0);
        assert_eq!(chunked["audioTotalSec"], 120.0);
        assert_eq!(chunked["chunk"], 2);
        assert_eq!(chunked["chunkTotal"], 5);

        assert_eq!(chunked["index"], 6);
        assert_eq!(chunked["total"], 9);

        let single = stage_event(
            AsrStage::Aligning,
            StageProgress {
                index: 1,
                total: 1,
                pct: 100,
            },
            Some((1, 1)),
            None,
        );
        assert!(single.get("chunk").is_none());
        assert!(single.get("chunkTotal").is_none());

        let timing = timing_events(&TaskTiming {
            stages: vec![oneasr_core::StageTiming {
                stage: AsrStage::Transcribing,
                elapsed_ms: 587,
            }],
            total_ms: 12_828,
        });
        assert_eq!(timing.len(), 2, "每个阶段一条 + 一条 total");
        assert_eq!(timing[0]["event"], "timing");
        assert_eq!(timing[0]["ms"], 587);
        assert!(timing[0]["label"].as_str().is_some_and(|l| !l.is_empty()));

        assert_eq!(timing[0]["key"], AsrStage::Transcribing.key());
        assert_eq!(timing[0]["key"], "transcribing");
        assert_eq!(timing[1]["event"], "total");
        assert_eq!(timing[1]["ms"], 12_828);

        let output = Path::new("output").join("x.srt");
        let done = done_event(&output, &[]);
        assert_eq!(done["event"], "done");
        assert_eq!(done["output"], output.display().to_string());

        let error = error_event("模型未就绪：…", false);
        assert_eq!(error["event"], "error");
        assert_eq!(error["message"], "模型未就绪：…");
    }

    #[test]
    fn stage_events_repeat_when_the_chunk_changes() {
        let mut plan = vec![
            AsrStage::Converting,
            AsrStage::Transcribing,
            AsrStage::Aligning,
        ];
        let mut last = None;

        let (first, next) = stage_note(
            &mut plan,
            last,
            &StageUpdate::with_chunk(AsrStage::Transcribing, 1, 5),
        );
        let first = first.expect("第一段要发");
        assert_eq!(first["key"], "transcribing");
        assert_eq!(first["chunk"], 1);
        assert_eq!(first["chunkTotal"], 5);

        assert_eq!(first["index"], 2);
        assert_eq!(first["total"], 3);
        last = next;

        let (same, next) = stage_note(
            &mut plan,
            last,
            &StageUpdate::with_chunk(AsrStage::Transcribing, 1, 5),
        );
        assert!(same.is_none(), "同一段同一进度不重复发");
        last = next;

        let (second, next) = stage_note(
            &mut plan,
            last,
            &StageUpdate::with_chunk(AsrStage::Transcribing, 2, 5),
        );
        let second = second.expect("2/5 要再发一条");
        assert_eq!(second["chunk"], 2);
        assert_eq!(second["chunkTotal"], 5);
        assert_eq!(second["key"], "transcribing");
        assert_eq!(second["index"], 2);
        last = next;

        let (one, next) = stage_note(
            &mut plan,
            last,
            &StageUpdate::with_chunk(AsrStage::Aligning, 1, 1),
        );
        let one = one.expect("换阶段要发");
        assert_eq!(one["key"], "aligning");
        assert!(one.get("chunk").is_none());
        assert!(one.get("chunkTotal").is_none());
        let (repeat, _) = stage_note(
            &mut plan,
            next,
            &StageUpdate::with_chunk(AsrStage::Aligning, 1, 1),
        );
        assert!(repeat.is_none(), "只有一段时不发 1/1，也不重复");

        let mut rough_plan = vec![AsrStage::RoughTranscribing];
        let (progress, cursor) = stage_note(
            &mut rough_plan,
            None,
            &StageUpdate::with_chunk(AsrStage::RoughTranscribing, 3, 10),
        );
        assert_eq!(progress.expect("粗转进度要发")["chunk"], 3);
        let (warn, kept) = stage_note(
            &mut rough_plan,
            cursor,
            &StageUpdate::new(AsrStage::RoughTranscribing).with_warning("已改用 CPU"),
        );
        assert!(warn.is_none(), "同阶段没有新分段时不重发");
        assert_eq!(kept, cursor, "游标留在 3/10，下一次分段还能接着比");
    }

    #[test]
    fn events_flag_accepts_only_json() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(!events_json_arg(&args(&["--input", "x.mp4"])).unwrap());
        assert!(events_json_arg(&args(&["--events=json"])).unwrap());
        assert!(events_json_arg(&args(&["--events", "JSON"])).unwrap());
        assert_eq!(events_json_arg(&args(&["--events=xml"])).unwrap_err(), 2);
        assert_eq!(events_json_arg(&args(&["--events"])).unwrap_err(), 2);
    }

    #[test]
    fn equals_form_splits_into_flag_and_value() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            expand_equals(&args(&["--input=x.mp4", "--json", "--hotwords=a=b"])),
            args(&["--input", "x.mp4", "--json", "--hotwords", "a=b"])
        );
        assert_eq!(
            expand_equals(&args(&["plain.mp4", "-h"])),
            args(&["plain.mp4", "-h"]),
            "不带 -- 的 token 原样保留"
        );
    }

    #[test]
    fn unknown_flags_are_refused_instead_of_silently_ignored() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            validate_flags(&args(&["--inpu", "x.mp4"]), &TRANSCRIBE_FLAGS),
            Err(2),
            "拼错的 --input 必须报错，不能静默走默认值"
        );
        assert_eq!(
            validate_flags(
                &args(&["--input", "x.mp4", "--txt", "--events=json"]),
                &TRANSCRIBE_FLAGS
            ),
            Ok(()),
            "已知 flag 与 --events=json 形式放行"
        );
        assert_eq!(
            validate_flags(&args(&["--start", "-5", "--end", "10"]), &ASR_CHUNK_FLAGS),
            Ok(()),
            "flag 的取值可以是负数，不能被当未知 flag"
        );
        assert_eq!(
            validate_flags(&args(&["--jsonn"]), &TRANSCRIPT_INSPECT_FLAGS),
            Err(2)
        );
    }

    #[test]
    fn numeric_flag_values_must_parse_instead_of_falling_back() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            arg_parse::<u32>(&args(&["--chunk-seconds", "abc"]), "--chunk-seconds"),
            Err(2)
        );
        assert_eq!(
            arg_parse::<u32>(&args(&["--chunk-seconds", "90"]), "--chunk-seconds"),
            Ok(Some(90))
        );
        assert_eq!(
            arg_parse::<u32>(&args(&["--input", "x"]), "--chunk-seconds"),
            Ok(None)
        );
    }

    #[test]
    fn backend_flag_only_accepts_auto_cpu_gpu() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(backend_arg(&args(&[])), Ok("auto".to_string()));
        assert_eq!(
            backend_arg(&args(&["--backend", "GPU"])),
            Ok("gpu".to_string())
        );
        assert_eq!(backend_arg(&args(&["--backend", "bogus"])), Err(2));
    }

    #[test]
    fn stage_events_repeat_when_the_audio_progress_changes() {
        let mut plan = vec![AsrStage::Transcribing];
        let (first, next) = stage_note(
            &mut plan,
            None,
            &StageUpdate::with_chunk_and_audio(AsrStage::Transcribing, 1, 5, 12.0, 100.0),
        );
        let first = first.expect("首条要发");
        assert_eq!(first["audioDoneSec"], 12.0);
        assert_eq!(first["audioTotalSec"], 100.0);

        let (same, next) = stage_note(
            &mut plan,
            next,
            &StageUpdate::with_chunk_and_audio(AsrStage::Transcribing, 1, 5, 12.0, 100.0),
        );
        assert!(same.is_none(), "同一分段同一秒数不重复发");

        let (advanced, _) = stage_note(
            &mut plan,
            next,
            &StageUpdate::with_chunk_and_audio(AsrStage::Transcribing, 1, 5, 40.0, 100.0),
        );
        let advanced = advanced.expect("同一分段内秒数推进要再发一条");
        assert_eq!(advanced["audioDoneSec"], 40.0);
        assert_eq!(advanced["chunk"], 1);
    }

    #[test]
    fn done_event_lists_every_output() {
        let primary = Path::new("out").join("x.srt");
        let txt = Path::new("out").join("x.txt");
        let done = done_event(&primary, std::slice::from_ref(&txt));
        assert_eq!(done["output"], primary.display().to_string());
        let outputs = done["outputs"].as_array().expect("outputs 是数组");
        assert_eq!(outputs.len(), 2, "主产物 + txt 都要列出");
        assert_eq!(outputs[1], txt.display().to_string());

        // 纯 LRC 等 --no-srt 单产物场景：done.outputs 绝不能把主产物列两次。
        let lrc = Path::new("out").join("song.lrc");
        let dup_done = done_event(&lrc, &[lrc.clone(), txt.clone(), txt.clone()]);
        let dup_outputs = dup_done["outputs"].as_array().expect("outputs 是数组");
        assert_eq!(dup_outputs.len(), 2, "outputs 必须去重且排除重复主产物");
        assert_eq!(dup_outputs[0], lrc.display().to_string());
        assert_eq!(dup_outputs[1], txt.display().to_string());

        let dir = env::temp_dir().join(format!("oneasr-cli-sib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let lrc_file = dir.join("song.lrc");
        let txt_file = dir.join("song.txt");
        std::fs::write(&lrc_file, "[by:OneAsr]\n[00:01.00]Hi\n").unwrap();
        std::fs::write(&txt_file, "Hi\n").unwrap();
        let settings = Settings {
            output_srt: false,
            output_lrc: true,
            output_txt: true,
            ..Settings::default()
        };
        let siblings = sibling_outputs(&lrc_file, &settings, false, None);
        assert_eq!(
            siblings,
            vec![txt_file],
            "sibling_outputs 不得重复包含 primary"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_reports_size_and_kind_and_errors_on_a_missing_file() {
        let root = env::temp_dir().join(format!("oneasr-cli-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        assert!(
            probe_info(&root.join("nope.mp4")).is_err(),
            "不存在的文件必须走错误分支"
        );

        let audio = root.join("track.mp3");
        std::fs::write(&audio, vec![7u8; 1234]).unwrap();
        let info = probe_info(&audio).expect("普通文件要给 size/kind");
        assert_eq!(info.size_bytes, 1234);
        assert_eq!(info.kind, oneasr_core::MediaKind::Audio);
        assert_eq!(info.to_json()["input"], audio.display().to_string());
        assert_eq!(info.to_json()["size_bytes"], 1234);
        assert_eq!(info.to_json()["kind"], "audio");

        let video = root.join("CLIP.MP4");
        std::fs::write(&video, vec![0u8; 8]).unwrap();
        assert_eq!(
            probe_info(&video).unwrap().kind,
            oneasr_core::MediaKind::Video
        );
        let txt = root.join("notes.txt");
        std::fs::write(&txt, b"not media").unwrap();
        let info = probe_info(&txt).expect("普通文件要给 size/kind");
        assert_eq!(info.kind, oneasr_core::MediaKind::Other);
        assert_eq!(info.to_json()["kind"], "other");
        let no_ext = root.join("plain");
        std::fs::write(&no_ext, b"x").unwrap();
        assert_eq!(
            probe_info(&no_ext).unwrap().kind,
            oneasr_core::MediaKind::Other
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn align_rejects_a_dir_that_is_not_the_ctc_aligner() {
        let root = env::temp_dir().join(format!("oneasr-align-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let ctc = root.join("omniASR-CTC-300M-v2-hf");
        let qwen = root.join("Qwen3-ForcedAligner-Ultra");
        std::fs::create_dir_all(&ctc).unwrap();
        std::fs::create_dir_all(&qwen).unwrap();

        std::fs::write(ctc.join("config.json"), "{}").unwrap();
        std::fs::write(ctc.join("vocab.json"), "{}").unwrap();

        for f in ["config.json", "tokenizer.json", "tokenizer_config.json"] {
            std::fs::write(qwen.join(f), "{}").unwrap();
        }

        assert!(looks_like_ctc_aligner_dir(&ctc));
        assert!(
            !looks_like_ctc_aligner_dir(&qwen),
            "Qwen3-ForcedAligner 目录不该被当作文稿匹配的 CTC 目录放行"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_asr_and_download_accept_fluid_aliases() {
        for raw in ["fluid", "FLUID", "fsp", "FSP", "fluid-speech-pro"] {
            assert_eq!(
                parse_asr_arg(raw),
                Some(AsrPick::Exact(ModelId::FluidSpeechPro)),
                "parse_asr_arg 必须认得 {raw}"
            );
            let dl = parse_download_arg(raw).unwrap_or_else(|| panic!("download 必须认得 {raw}"));
            assert_eq!(dl.target, ModelId::FluidSpeechPro, "{raw}");
            assert_eq!(dl.candidates, vec![ModelId::FluidSpeechPro], "{raw}");
        }
    }

    #[test]
    fn stage_plan_skips_aligner_stages_under_native_timestamps() {
        let mut fluid = Settings {
            asr_model: oneasr_core::model::FLUID_SPEECH_PRO.into(),
            language: "en".into(),
            output_srt: true,
            ..Settings::default()
        };
        let native_plan = transcribe_stage_plan(&fluid, &ProcessExportOptions::default());
        assert!(
            !native_plan.contains(&AsrStage::LoadingAligner)
                && !native_plan.contains(&AsrStage::Aligning),
            "Fluid 开自带时间轴时阶段计划不能含外挂时间轴阶段：{native_plan:?}"
        );

        fluid.set_asr_timing(
            ModelId::FluidSpeechPro,
            oneasr_core::settings::AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
        );
        let aligned_plan = transcribe_stage_plan(&fluid, &ProcessExportOptions::default());
        assert!(
            aligned_plan.contains(&AsrStage::LoadingAligner)
                && aligned_plan.contains(&AsrStage::Aligning),
            "Fluid 关自带时间轴时阶段计划必须含外挂时间轴阶段：{aligned_plan:?}"
        );
    }

    #[test]
    fn saved_model_config_and_status_overrides_carry_the_timing_and_clean_flags() {
        let mut saved = Settings {
            asr_model: oneasr_core::model::FLUID_SPEECH_PRO.into(),
            clean_mode: true,
            ..Settings::default()
        };
        saved.set_asr_timing(
            ModelId::FluidSpeechPro,
            oneasr_core::settings::AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
        );
        let mut target = Settings::default();
        apply_saved_model_config(&mut target, &saved);
        assert_eq!(
            target.asr_timing_of(ModelId::FluidSpeechPro),
            oneasr_core::settings::AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
            "保存的时间轴来源要沿用"
        );
        assert!(target.clean_mode, "保存的清洗开关要沿用");

        let mut from_flags = Settings {
            asr_model: oneasr_core::model::FLUID_SPEECH_PRO.into(),
            language: "nl".into(),
            ..Settings::default()
        };
        assert!(from_flags.uses_native_timestamps());
        apply_status_overrides(
            &mut from_flags,
            &[
                "--clean-mode".to_string(),
                "--no-native-timestamps".to_string(),
            ],
        )
        .unwrap();
        assert!(from_flags.clean_mode_of(oneasr_core::ModelId::FluidSpeechPro));
        assert!(!from_flags.uses_native_timestamps());
    }

    #[test]
    fn app_root_scan_discovers_fluid_when_it_is_the_only_installed_asr() {
        struct Guard(PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let guard =
            Guard(env::temp_dir().join(format!("oneasr-cli-scan-fluid-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&guard.0);
        let fluid_dir = guard
            .0
            .join("models")
            .join(oneasr_core::model::FLUID_SPEECH_PRO);
        std::fs::create_dir_all(&fluid_dir).unwrap();

        let mut settings = Settings::default();
        apply_app_root_paths(&mut settings, &guard.0, &guard.0, None, None);
        assert_eq!(settings.selected_asr_id(), ModelId::FluidSpeechPro);
        assert_eq!(settings.asr_model_dir, fluid_dir);
    }

    #[test]
    fn status_json_reports_native_timestamps_and_available_languages() {
        struct Guard(PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let guard =
            Guard(env::temp_dir().join(format!("oneasr-cli-status-fluid-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&guard.0);
        let asr = oneasr_core::model::testing::install_catalog_dir(
            ModelId::FluidSpeechPro,
            &guard.0.join("models"),
        );

        let mut settings = Settings {
            asr_model: oneasr_core::model::FLUID_SPEECH_PRO.into(),
            asr_model_dir: asr,
            aligner_model: oneasr_core::model::QWEN_ALIGN_ULTRA.into(),
            aligner_model_dir: guard.0.join("models").join("no-aligner"),
            language: "nl".into(),
            output_srt: true,
            ..Settings::default()
        };
        let native_json =
            status_report(&settings, &guard.0, &guard.0, &guard.0.join("models")).to_json();
        assert_eq!(native_json["uses_native_timestamps"], true);
        assert_eq!(native_json["available_languages"]["supports_auto"], true);
        assert_eq!(
            native_json["available_languages"]["ids"]
                .as_array()
                .unwrap()
                .len(),
            25
        );
        assert_eq!(native_json["can_start"]["ok"], true);

        settings.set_asr_timing(
            ModelId::FluidSpeechPro,
            oneasr_core::settings::AsrTiming::Aligner(ModelId::QwenAlignUltra),
        );
        let external_json =
            status_report(&settings, &guard.0, &guard.0, &guard.0.join("models")).to_json();
        assert_eq!(external_json["uses_native_timestamps"], false);
        assert_eq!(external_json["available_languages"]["supports_auto"], false);
        assert_eq!(
            external_json["available_languages"]["ids"]
                .as_array()
                .unwrap()
                .len(),
            7
        );
        assert_eq!(external_json["can_start"]["ok"], false);
    }
}
