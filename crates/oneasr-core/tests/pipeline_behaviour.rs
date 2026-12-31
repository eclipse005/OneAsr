#![cfg(debug_assertions)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use oneasr_core::engine::AlignedToken;
use oneasr_core::engine::testing::{
    FAKE_DEGENERATE_RETRY_TEXT, FAKE_DEGENERATE_TEXT, FakeDegeneration, FakeProvider,
};
use oneasr_core::{ProcessExportOptions, Settings, StageUpdate, process_media_file_with_provider};
use oneasr_core::{TranscriptInput, process_media_file_with_transcript};

struct ScratchRoot(PathBuf);

impl std::ops::Deref for ScratchRoot {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scratch_root(label: &str) -> ScratchRoot {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir =
        std::env::temp_dir().join(format!("oneasr_pipe_{}_{}_{n}", label, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch root");
    ScratchRoot(dir)
}

fn write_master_wav(path: &Path, seconds: f32) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).expect("create wav");
    for i in 0..(seconds * 16_000.0) as usize {
        let v = ((i as f32 * 0.01).sin() * 200.0) as i16;
        writer.write_sample(v).expect("write sample");
    }
    writer.finalize().expect("finalize wav");
}

fn install_fake_models(root: &Path) -> (PathBuf, PathBuf) {
    let models = root.join("models");
    let asr = oneasr_core::model::testing::install_catalog_dir(
        oneasr_core::ModelId::Qwen3Asr06B,
        &models,
    );
    let align = oneasr_core::model::testing::install_catalog_dir(
        oneasr_core::ModelId::QwenAlignUltra,
        &models,
    );
    (asr, align)
}

struct Run {
    settings: Settings,
    input: PathBuf,
    app_root: ScratchRoot,
}

impl Run {
    fn new(label: &str, _with_demucs: bool) -> Self {
        let app_root = scratch_root(label);
        let (asr, align) = install_fake_models(&app_root);
        let ctc = oneasr_core::model::testing::install_catalog_dir(
            oneasr_core::ModelId::OmniAsrCtc300M,
            &app_root.join("models"),
        );
        let input = app_root.join("sample.wav");
        write_master_wav(&input, 4.0);

        let mut settings = Settings {
            // 夹具装的假模型是 Qwen 0.6B + Ultra，显式选中，不押默认 ASR。
            asr_model: oneasr_core::QWEN3_ASR_06B.into(),
            asr_model_dir: asr.clone(),

            output_dir: app_root.join("output"),
            save_next_to_source: false,
            language: "zh".into(),
            ..Settings::default()
        };
        // 目录记进「每模型一张表」：管线与预检读的是表，不是运行期缓存。
        settings.set_model_dir(oneasr_core::ModelId::Qwen3Asr06B, asr);
        settings.set_model_dir(oneasr_core::ModelId::QwenAlignUltra, align);
        // 文稿对齐固定 CTC，得给它一个自己的目录。
        settings.set_model_dir(oneasr_core::ModelId::OmniAsrCtc300M, ctc);
        Self {
            settings,
            input,
            app_root,
        }
    }

    fn run(&self, provider: &FakeProvider) -> (Vec<StageUpdate>, Result<PathBuf, String>) {
        self.run_with_export(provider, ProcessExportOptions::default())
    }

    fn run_with_cancel(
        &self,
        provider: &FakeProvider,
        cancel: &oneasr_core::asr::CancelToken,
    ) -> (Vec<StageUpdate>, Result<PathBuf, String>) {
        let mut stages = Vec::new();
        let result = oneasr_core::asr::process_media_file_with_provider_cancel(
            &self.input,
            "sample.wav",
            &self.settings,
            &self.app_root,
            provider,
            |update: StageUpdate| stages.push(update),
            ProcessExportOptions::default(),
            cancel,
        )
        .map_err(|e| e.to_string());
        (stages, result)
    }

    fn run_with_export(
        &self,
        provider: &FakeProvider,
        export: ProcessExportOptions,
    ) -> (Vec<StageUpdate>, Result<PathBuf, String>) {
        let mut stages = Vec::new();
        let result = process_media_file_with_provider(
            &self.input,
            "sample.wav",
            &self.settings,
            &self.app_root,
            provider,
            |update: StageUpdate| stages.push(update),
            export,
        )
        .map_err(|e| e.to_string());
        (stages, result)
    }

    fn run_with_transcript(
        &self,
        provider: &FakeProvider,
        transcript: &str,
    ) -> (Vec<StageUpdate>, Result<PathBuf, String>) {
        let mut stages = Vec::new();
        let input = TranscriptInput {
            text: transcript.to_string(),
            path: None,
        };
        let result = process_media_file_with_transcript(
            &self.input,
            "sample.wav",
            &input,
            &self.settings,
            &self.app_root,
            provider,
            |update: StageUpdate| stages.push(update),
            ProcessExportOptions::default(),
        )
        .map_err(|e| e.to_string());
        (stages, result)
    }
}

/// 预置一份单块精修计划：整文件 30s、唯一块被首尾静音裁成 [3.0, 28.4]、
/// 语音 [3.4, 28.0]（垫边后正好盖满块 → 压缩映射返回 None）。块不等于
/// [0, duration]，管线必须切片喂引擎——拿整文件喂、再加块起点偏移，
/// 就是时间轴整体后移的那个 bug。数值特意选 f32 舍入不会把映射变成
/// Some 的一组（起点 3.0 可精确表示），否则映射非 None、走压缩路，
/// bug 分支根本走不到、测试会在坏代码上假绿。
/// 计划直接落盘，是为了不依赖真 VAD 对合成正弦的检测结果（那会假绿）。
fn seed_single_refine_chunk(run: &Run, duration: f64, chunk: (f32, f32), speech: (f64, f64)) {
    let mut store = oneasr_core::task::WorkStore::open(
        &run.app_root,
        &run.input,
        oneasr_core::task::TaskKind::Transcribe,
        &run.settings,
    )
    .expect("open work store");
    store.set_duration(duration);
    store.save_plan(&oneasr_core::task::PlanRecord {
        duration_secs: duration,
        chunk_sec: run
            .settings
            .chunk_target_seconds_of(run.settings.selected_asr_id()),
        chunks: vec![chunk],
        speech_segments: vec![speech],
        multi_chunk: false,
        vad_refine: true,
    });
}

fn tokens() -> Vec<AlignedToken> {
    vec![
        AlignedToken {
            text: "你好".into(),
            start_sec: 0.20,
            end_sec: 1.10,
        },
        AlignedToken {
            text: "世界".into(),
            start_sec: 1.20,
            end_sec: 2.40,
        },
    ]
}

fn long_tokens(text: &str) -> Vec<AlignedToken> {
    text.chars()
        .enumerate()
        .map(|(i, c)| AlignedToken {
            text: c.to_string(),
            start_sec: i as f64 * 0.30,
            end_sec: i as f64 * 0.30 + 0.25,
        })
        .collect()
}

#[test]
fn engines_are_used_one_at_a_time() {
    let run = Run::new("one_at_a_time", false);
    let provider = FakeProvider::new("你好世界。", tokens());
    let (stages, result) = run.run(&provider);
    let srt = result.expect("pipeline should succeed");

    assert!(srt.ends_with("sample.srt"), "got {}", srt.display());
    let body = std::fs::read_to_string(&srt).unwrap();
    assert!(body.contains("你好世界。"), "SRT body: {body}");
    assert!(
        !run.settings
            .output_dir
            .join("sample.timeline.json")
            .exists(),
        "GUI-style default exports must not leave an internal timeline sidecar"
    );

    let log = provider.log().entries();
    assert_eq!(
        log,
        vec![
            "asr.load",
            "asr.transcribe",
            "asr.drop",
            "aligner.load",
            "aligner.align",
            "aligner.drop",
        ],
        "engine lifecycle changed"
    );

    let labels: Vec<String> = stages
        .iter()
        .map(|s| s.label(oneasr_core::i18n::UiLang::Zh))
        .collect();
    assert!(labels.iter().any(|l| l == "转码音频"));
    assert!(labels.iter().any(|l| l == "加载识别模型"));
    assert!(labels.iter().any(|l| l == "加载时间轴模型"));
}

#[test]
fn asr_batch_groups_pending_chunks_into_one_decode() {
    let mut run = Run::new("asr_batch", false);
    write_master_wav(&run.input, 70.0);
    run.settings.chunk_target_seconds = 30;
    run.settings.asr_batch = 32;
    let provider = FakeProvider::new("你好世界。", tokens());
    let (_, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    let log = provider.log().entries();
    let batches: Vec<&String> = log.iter().filter(|e| e.starts_with("asr.batch ")).collect();
    assert_eq!(
        batches.len(),
        1,
        "pending chunks should share one decode: {log:?}"
    );
    let n: usize = batches[0]
        .trim_start_matches("asr.batch ")
        .parse()
        .expect("batch size");
    assert!(n >= 2, "a 70s file at 30s chunks must batch: {log:?}");
    let transcribed = log.iter().filter(|e| *e == "asr.transcribe").count();
    assert_eq!(
        transcribed, n,
        "each segment in the group is still decoded once: {log:?}"
    );
}

fn batch_sizes(entries: &[String]) -> Vec<usize> {
    entries
        .iter()
        .filter_map(|e| e.strip_prefix("asr.batch "))
        .filter_map(|n| n.parse().ok())
        .collect()
}

#[test]
fn one_failing_chunk_does_not_lose_the_others() {
    let mut run = Run::new("asr_partial_fail", false);
    write_master_wav(&run.input, 70.0);
    run.settings.chunk_target_seconds = 30;
    run.settings.asr_batch = 4;

    let failing = FakeProvider::new("你好世界。", tokens()).with_failing_chunk(1);
    let (stages, first) = run.run(&failing);
    let srt = first.expect("non-fatal single chunk failure should skip and finish");
    let body = std::fs::read_to_string(&srt).unwrap();
    assert!(
        body.contains("你好世界。"),
        "healthy chunks survive: {body}"
    );
    assert!(
        stages.iter().any(|s| s.warning.is_some()),
        "skipped chunk must emit a warning: {stages:?}"
    );
    let sent = batch_sizes(&failing.log().entries());
    assert_eq!(sent.len(), 1, "one call per pending group: {sent:?}");
    let n = sent[0];
    assert!(n >= 3, "the whole group shares one decode: {n}");
    assert!(
        stages
            .iter()
            .any(|s| s.chunk == Some((n, n)) && s.stage == oneasr_core::AsrStage::Transcribing),
        "the healthy chunks still report progress: {stages:?}"
    );
}

#[test]
fn gpu_fatal_chunk_aborts_and_preserves_settled_chunks() {
    let mut run = Run::new("asr_gpu_fatal_fail", false);
    write_master_wav(&run.input, 70.0);
    run.settings.chunk_target_seconds = 30;
    run.settings.asr_batch = 4;
    run.settings.backend = "gpu".into();

    let failing =
        FakeProvider::new("你好世界。", tokens()).with_fail_transcribe_at(1, "gpu device lost");
    let (_stages, first) = run.run(&failing);
    let err = first.expect_err("gpu fatal chunk must abort under explicit gpu backend");
    assert!(err.contains("gpu device lost"), "{err}");
    assert!(
        err.contains('2'),
        "the error names the failing chunk: {err}"
    );

    let clean = FakeProvider::new("你好世界。", tokens());
    let (_, second) = run.run(&clean);
    second.expect("the retry only has the failed chunk left");
    let again = clean.log().entries();
    assert!(
        batch_sizes(&again).is_empty(),
        "nothing left to batch: {again:?}"
    );
    assert_eq!(
        again.iter().filter(|e| *e == "asr.transcribe").count(),
        1,
        "only the chunk that never settled is decoded again: {again:?}"
    );
}

#[test]
fn gpu_fatal_chunk_retries_on_cpu_in_auto_mode() {
    let mut run = Run::new("asr_gpu_auto_retry", false);
    write_master_wav(&run.input, 70.0);
    run.settings.chunk_target_seconds = 30;
    run.settings.asr_batch = 4;
    run.settings.backend = "auto".into();

    let provider =
        FakeProvider::new("你好世界。", tokens()).with_fail_transcribe_at(1, "gpu device lost");
    let attempts = std::cell::Cell::new(0usize);
    let backends = std::cell::RefCell::new(Vec::new());
    let srt = oneasr_core::retry_on_cpu(&run.settings, |effective| {
        attempts.set(attempts.get() + 1);
        backends.borrow_mut().push(effective.backend.clone());
        let cancel = oneasr_core::asr::CancelToken::new();
        oneasr_core::asr::process_media_file_with_provider_cancel(
            &run.input,
            "sample.wav",
            effective,
            &run.app_root,
            &provider,
            |_| {},
            oneasr_core::asr::ProcessExportOptions::default(),
            &cancel,
        )
    })
    .expect("auto backend retries gpu fatal error on CPU");
    assert_eq!(
        attempts.get(),
        2,
        "must fail once on auto then retry on cpu"
    );
    assert_eq!(&*backends.borrow(), &["auto", "cpu"]);
    assert!(
        std::fs::read_to_string(&srt)
            .unwrap()
            .contains("你好世界。")
    );
}

#[test]
fn all_failed_chunks_emit_summary_warning_before_empty_transcribe() {
    let mut run = Run::new("asr_all_fail", false);
    write_master_wav(&run.input, 100.0);
    run.settings.chunk_target_seconds = 30;
    run.settings.asr_batch = 4;

    let provider = FakeProvider::new("你好世界。", tokens()).with_fail_all_chunks("decoder boom");
    let (stages, result) = run.run(&provider);
    assert!(result.is_err(), "zero surviving text must still return Err");
    let calls = provider
        .log()
        .entries()
        .iter()
        .filter(|e| *e == "asr.transcribe")
        .count();
    assert!(
        calls >= 4,
        "expected >=4 failing chunks to test warning cap: {calls}"
    );
    let warnings: Vec<&str> = stages.iter().filter_map(|s| s.warning.as_deref()).collect();
    assert!(
        !warnings
            .iter()
            .any(|w| w.contains("另有") || w.contains("additional transcription")),
        "全失败时只允许一条汇总告警，不得再吐 skipped_more: {warnings:?}"
    );
    let summary = warnings
        .iter()
        .rev()
        .find(|w| w.contains("decoder boom") && (w.contains("全部") || w.contains("across")))
        .expect("must emit summary warning with first engine error before EmptyTranscribe");
    assert!(
        summary.contains(&calls.to_string()),
        "summary warning should report failure count {calls}: {summary}"
    );
    assert_eq!(warnings.len(), 4, "3 条明细 + 1 条终端汇总: {warnings:?}");
}

#[test]
fn skipped_chunk_is_retried_after_later_cancel_on_resume() {
    let mut run = Run::new("asr_skip_cancel_resume", false);
    write_master_wav(&run.input, 100.0);
    run.settings.chunk_target_seconds = 30;
    run.settings.asr_batch = 4;

    let cancel = oneasr_core::asr::CancelToken::new();
    let failing = FakeProvider::new("你好世界。", tokens()).with_failing_chunk(1);
    let mut saw_skip_warning = false;
    let result = oneasr_core::asr::process_media_file_with_provider_cancel(
        &run.input,
        "sample.wav",
        &run.settings,
        &run.app_root,
        &failing,
        |update: StageUpdate| {
            if update.warning.is_some() {
                saw_skip_warning = true;
            }
            if update.stage == oneasr_core::AsrStage::LoadingAligner {
                cancel.cancel();
            }
        },
        oneasr_core::asr::ProcessExportOptions::default(),
        &cancel,
    );
    assert!(matches!(result, Err(oneasr_core::AsrError::Cancelled)));
    assert!(
        saw_skip_warning,
        "必须先走完跳过分支并观察到告警，再于 LoadingAligner 触发取消"
    );

    let clean = FakeProvider::new("你好世界。", tokens());
    let (_, resumed) = run.run(&clean);
    let srt = resumed.expect("resume should finish");
    let entries = clean.log().entries();
    assert!(
        batch_sizes(&entries).is_empty(),
        "续跑应只剩跳过未落盘的 1 块: {entries:?}"
    );
    assert_eq!(
        entries.iter().filter(|e| *e == "asr.transcribe").count(),
        1,
        "仅未落盘的 chunk 1 应被重跑: {entries:?}"
    );
    let expected_segments = failing
        .log()
        .entries()
        .iter()
        .filter(|e| *e == "asr.transcribe")
        .count()
        + 1;
    let body = std::fs::read_to_string(&srt).unwrap();
    assert_eq!(
        body.matches("你好世界。").count(),
        expected_segments,
        "所有分块文本均应保留: {body}"
    );
}

#[test]
fn align_error_and_empty_tokens_fall_back_to_whole_span() {
    // 1. 非致命对齐错误：回落整段粗时间并告警，不中断任务，且不得剥掉前缀符号（如 -12°C）。
    let run_err = Run::new("align_recoverable_err", false);
    write_master_wav(&run_err.input, 10.0);
    let p_err = FakeProvider::new("-12°C 降温。", tokens()).with_fail_align_at(0, "alignment oops");
    let (stages_err, res_err) = run_err.run(&p_err);
    let srt_err = res_err.expect("recoverable align error should fall back");
    let body_err = std::fs::read_to_string(&srt_err).unwrap();
    assert!(
        body_err.contains("-12°C 降温。"),
        "whole_span_fallback 必须跳过标点恢复以保留前导符号: {body_err}"
    );
    assert!(stages_err.iter().any(|s| s.warning.is_some()));

    // 2. 对齐仅返回空白 token：过滤为空后同样回落整段粗时间，不得丢文本。
    let run_empty = Run::new("align_blank_tokens", false);
    write_master_wav(&run_empty.input, 10.0);
    let p_empty = FakeProvider::new("你好世界。", tokens()).with_align_tokens_at(
        0,
        vec![AlignedToken {
            text: "   ".into(),
            start_sec: 0.0,
            end_sec: 0.5,
        }],
    );
    let (stages_empty, res_empty) = run_empty.run(&p_empty);
    let srt_empty = res_empty.expect("blank align output should fall back");
    assert!(
        std::fs::read_to_string(&srt_empty)
            .unwrap()
            .contains("你好世界。")
    );
    assert!(stages_empty.iter().any(|s| s.warning.is_some()));

    // 3. 显式 GPU 后端下对齐遇到 GPU 致命错误：必须如实报错。
    let mut run_gpu = Run::new("align_gpu_fatal", false);
    write_master_wav(&run_gpu.input, 10.0);
    run_gpu.settings.backend = "gpu".into();
    let p_gpu = FakeProvider::new("你好世界。", tokens()).with_fail_align_at(0, "gpu device lost");
    let (_, res_gpu) = run_gpu.run(&p_gpu);
    let err = res_gpu.expect_err("gpu fatal align error must propagate");
    assert!(err.contains("gpu device lost"), "{err}");
}

#[test]
fn cached_empty_align_record_is_rejected_on_resume() {
    let run = Run::new("align_reject_empty_cache", false);
    write_master_wav(&run.input, 10.0);
    let duration = 10.0;
    {
        let mut store = oneasr_core::task::WorkStore::open(
            &run.app_root,
            &run.input,
            oneasr_core::task::TaskKind::Transcribe,
            &run.settings,
        )
        .unwrap();
        let src_wav = store.wav();
        std::fs::copy(&run.input, &src_wav).unwrap();
        store.set_duration(duration);
        store.save_plan(&oneasr_core::task::PlanRecord {
            duration_secs: duration,
            chunk_sec: run
                .settings
                .chunk_target_seconds_of(run.settings.selected_asr_id()),
            chunks: vec![(0.0, duration as f32)],
            speech_segments: vec![(0.0, duration)],
            multi_chunk: false,
            vad_refine: false,
        });
        let producer = oneasr_core::task::Producer::default();
        assert!(store.commit_bytes(
            oneasr_core::task::StageKey::chunk(0),
            &oneasr_core::task::ChunkRecord {
                i: 0,
                segments: vec![oneasr_core::task::ChunkSegment {
                    start: 0.0,
                    end: duration,
                    text: "必须保留。".into(),
                    lang: "zh".into(),
                    words: None,
                }],
            },
            &producer,
        ));
        assert!(store.commit_bytes(
            oneasr_core::task::StageKey::align(0),
            &oneasr_core::task::AlignRecord {
                i: 0,
                tokens: Vec::new(),
                whole_span_fallback: false,
            },
            &producer,
        ));
    }

    let provider = FakeProvider::new(
        "不会用到",
        vec![AlignedToken {
            text: "必须保留。".into(),
            start_sec: 0.2,
            end_sec: 1.2,
        }],
    );
    let (_, result) = run.run(&provider);
    let srt = result.expect("resume should realign empty cached record");
    assert!(
        std::fs::read_to_string(&srt)
            .unwrap()
            .contains("必须保留。")
    );
    assert!(
        provider
            .log()
            .entries()
            .iter()
            .any(|e| e == "aligner.align"),
        "cached empty align record for nonempty text must trigger aligner"
    );
}

#[test]
fn stopping_keeps_the_chunks_already_settled() {
    let mut run = Run::new("asr_stop", false);
    write_master_wav(&run.input, 70.0);
    run.settings.chunk_target_seconds = 30;
    run.settings.asr_batch = 4;

    let cancel = oneasr_core::asr::CancelToken::new();
    let stopper = FakeProvider::new("你好世界。", tokens()).with_cancel_after(cancel.clone(), 1);
    let (_, stopped) = run.run_with_cancel(&stopper, &cancel);
    let err = stopped.expect_err("stopping ends the task");
    assert!(
        err.contains("取消"),
        "a stop is reported as cancelled: {err}"
    );
    let n = batch_sizes(&stopper.log().entries())[0];

    let clean = FakeProvider::new("你好世界。", tokens());
    let (_, second) = run.run(&clean);
    second.expect("the resume finishes the task");
    assert_eq!(
        batch_sizes(&clean.log().entries()),
        vec![n - 1],
        "the settled chunk is not decoded again: {clean_log:?}",
        clean_log = clean.log().entries()
    );
}

#[test]
fn cpu_backend_decodes_one_chunk_at_a_time() {
    let mut run = Run::new("asr_batch_cpu", false);
    write_master_wav(&run.input, 70.0);
    run.settings.chunk_target_seconds = 30;
    run.settings.asr_batch = 32;
    run.settings.backend = "cpu".into();
    let provider = FakeProvider::new("你好世界。", tokens());
    let (_, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    let log = provider.log().entries();
    assert!(
        log.iter().all(|e| !e.starts_with("asr.batch")),
        "CPU stays on the single-segment path: {log:?}"
    );
    let transcribed = log.iter().filter(|e| *e == "asr.transcribe").count();
    assert!(
        transcribed >= 2,
        "the file still has more than one chunk: {log:?}"
    );
}

#[test]
fn timeline_sidecar_is_written_only_when_explicitly_requested() {
    let run = Run::new("timeline_opt_in", false);
    let provider = FakeProvider::new("你好世界。", tokens());
    let (_, result) = run.run_with_export(
        &provider,
        ProcessExportOptions {
            words_json: None,
            timeline_json: true,
            timeline_cache: None,
        },
    );
    result.expect("pipeline should succeed");
    assert!(
        run.settings
            .output_dir
            .join("sample.timeline.json")
            .is_file()
    );
}

#[test]
fn transcript_matching_rejects_txt_only_before_touching_the_pipeline() {
    let mut run = Run::new("transcript_txt_only", false);
    run.settings.output_srt = false;
    run.settings.output_ass = false;
    run.settings.output_txt = true;
    let provider = FakeProvider::new("unused", tokens());
    let (stages, result) = run.run_with_transcript(&provider, "你好世界。");
    assert!(
        result.is_err(),
        "a TXT-only match has no timestamped deliverable"
    );
    assert!(
        stages.is_empty(),
        "reject before conversion or model loading"
    );
    assert!(
        provider.log().entries().is_empty(),
        "no engine should be touched"
    );
}

#[test]
fn txt_only_writes_no_srt() {
    let mut run = Run::new("txt_only", false);
    run.settings.output_srt = false;
    run.settings.output_txt = true;
    let provider = FakeProvider::new("你好世界。", tokens());
    let (_stages, result) = run.run(&provider);

    let txt = result.expect("pipeline should succeed");
    assert!(txt.ends_with("sample.txt"), "got {}", txt.display());
    let body = std::fs::read_to_string(&txt).unwrap();
    assert_eq!(body, "你好世界。\n");
    assert!(
        !run.app_root.join("output/sample.srt").exists(),
        "SRT must not be written when it is switched off"
    );
}

#[test]
fn txt_only_applies_the_same_beautify_as_subtitles() {
    let mut run = Run::new("txt_only_beautify", false);
    run.settings.output_srt = false;
    run.settings.output_txt = true;
    run.settings.subtitle_beautify = true;
    let spoken = "价格３５元大家同意吗。";
    let provider = FakeProvider::new(spoken, long_tokens(spoken));
    let (stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");
    assert!(
        !stages
            .iter()
            .any(|s| s.stage == oneasr_core::AsrStage::Aligning),
        "纯转录模式不该走打轴"
    );

    let txt = std::fs::read_to_string(run.app_root.join("output/sample.txt")).unwrap();
    assert!(
        txt.contains('3') && !txt.contains('３'),
        "纯转录的 txt 也要按美化折半全角：{txt}"
    );
}

#[test]
fn txt_only_never_touches_the_aligner() {
    let mut run = Run::new("txt_no_align", false);
    run.settings.output_srt = false;
    run.settings.output_txt = true;
    let provider = FakeProvider::new("你好世界。", tokens());
    let (stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    assert_eq!(
        provider.log().entries(),
        vec!["asr.load", "asr.transcribe", "asr.drop"],
        "TXT-only must not load or run the aligner"
    );
    assert!(
        provider.align_inputs().is_empty(),
        "nothing should have been aligned: {:?}",
        provider.align_inputs()
    );
    for stage in [
        oneasr_core::AsrStage::LoadingAligner,
        oneasr_core::AsrStage::Aligning,
    ] {
        assert!(
            !stages.iter().any(|s| s.stage == stage),
            "{stage:?} must not be reported on a TXT-only run"
        );
    }
}

#[test]
fn txt_only_does_not_require_the_aligner_model() {
    let mut run = Run::new("txt_no_align_model", false);
    run.settings.output_srt = false;
    run.settings.output_txt = true;

    let bogus = run.app_root.join("models").join("aligner-absent");
    std::fs::create_dir_all(&bogus).unwrap();
    run.settings
        .set_model_dir(oneasr_core::ModelId::QwenAlignUltra, bogus);
    assert!(
        run.settings.can_start().is_ok(),
        "TXT-only must not require the aligner model"
    );

    let provider = FakeProvider::new("你好世界。", tokens());
    let (_stages, result) = run.run(&provider);
    let txt = result.expect("pipeline should succeed without an aligner model");
    assert_eq!(std::fs::read_to_string(&txt).unwrap(), "你好世界。\n");
}

#[test]
fn txt_with_timeline_checks_the_aligner_before_any_stage() {
    let mut run = Run::new("txt_timeline_no_aligner", false);
    run.settings.output_srt = false;
    run.settings.output_txt = true;
    let bogus = run.app_root.join("models").join("aligner-absent");
    std::fs::create_dir_all(&bogus).unwrap();
    run.settings
        .set_model_dir(oneasr_core::ModelId::QwenAlignUltra, bogus);

    let provider = FakeProvider::new("你好世界。", tokens());
    let (stages, result) = run.run_with_export(
        &provider,
        ProcessExportOptions {
            words_json: None,
            timeline_json: true,
            timeline_cache: None,
        },
    );

    let err = result.expect_err("缺对齐模型必须立即失败");
    assert!(err.contains("不完整"), "{err}");
    assert!(
        provider.log().entries().is_empty(),
        "失败必须发生在任何引擎加载之前: {:?}",
        provider.log().entries()
    );
    assert!(stages.is_empty(), "失败必须发生在任何阶段之前: {stages:?}");
}

#[test]
fn transcript_matching_checks_the_aligner_before_any_stage() {
    let mut run = Run::new("transcript_no_aligner", false);
    let bogus = run.app_root.join("models").join("aligner-absent");
    std::fs::create_dir_all(&bogus).unwrap();
    // 文稿路径固定用 CTC，缺的是 CTC 的目录。
    run.settings
        .set_model_dir(oneasr_core::ModelId::OmniAsrCtc300M, bogus);

    let provider = FakeProvider::new("你好世界。", tokens());
    let (stages, result) = run.run_with_transcript(&provider, "你好世界。");

    let err = result.expect_err("缺对齐模型必须立即失败");
    assert!(err.contains("不完整"), "{err}");
    assert!(
        provider.log().entries().is_empty(),
        "失败必须发生在任何引擎加载之前: {:?}",
        provider.log().entries()
    );
    assert!(stages.is_empty(), "失败必须发生在任何阶段之前: {stages:?}");
}

#[test]
fn txt_lines_are_sentences_not_subtitle_cues() {
    let spoken = "这是一个很长的句子里面一个标点都没有所以字幕会把它切成好几段但是纯文本只要一行";
    assert!(
        spoken.chars().count() > 22,
        "样本要长过字幕行长上限才有意义"
    );

    let mut run = Run::new("txt_vs_cue", false);
    run.settings.output_srt = true;
    run.settings.output_txt = true;
    let provider = FakeProvider::new(spoken, long_tokens(spoken));
    let (_stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    let txt = std::fs::read_to_string(run.app_root.join("output/sample.txt")).unwrap();
    assert_eq!(
        txt.lines().count(),
        1,
        "无标点的长句在 TXT 里必须只有一行：{txt}"
    );
    assert_eq!(txt, format!("{spoken}\n"));

    let srt = std::fs::read_to_string(run.app_root.join("output/sample.srt")).unwrap();
    assert!(
        srt.matches("-->").count() > 1,
        "字幕应当切成多条 cue：{srt}"
    );
}

#[test]
fn txt_keeps_punctuation_split_alongside_srt() {
    let mut run = Run::new("txt_with_srt", false);
    run.settings.output_srt = true;
    run.settings.output_txt = true;
    let spoken = "第一句。第二句。";
    // 词表必须和 ASR 文本对得上：txt 现在也从词流取文本，喂一份不相干的词表
    // 会让两边各说各话（这是本测试早先掩盖掉的夹具问题）。CTC 会吞掉标点，
    // 所以令牌里不放标点，由 attach_transcript_punctuation 按 ASR 文本补回。
    let provider = FakeProvider::new(spoken, long_tokens(&spoken.replace('。', "")));
    let (_stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    let txt = std::fs::read_to_string(run.app_root.join("output/sample.txt")).unwrap();
    assert_eq!(txt, "第一句。\n第二句。\n");
}

#[test]
fn txt_carries_the_same_text_as_the_subtitles() {
    // 一份文本：字幕怎么切句、怎么美化（全角折半、CJK 加空格），txt 都跟着走；
    // 精修删掉的词也就同时在两边消失。
    let mut run = Run::new("txt_same_text", false);
    run.settings.output_srt = true;
    run.settings.output_txt = true;
    run.settings.output_json = true;
    run.settings.subtitle_beautify = true;
    let spoken = "价格３５元大家同意吗";
    let provider = FakeProvider::new(spoken, long_tokens(spoken));
    let (_stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    let txt = std::fs::read_to_string(run.app_root.join("output/sample.txt")).unwrap();
    let srt = std::fs::read_to_string(run.app_root.join("output/sample.srt")).unwrap();
    let json: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(run.app_root.join("output/sample.json")).unwrap(),
    )
    .unwrap();
    let json_text = json["text"].as_str().unwrap().to_owned();

    assert!(txt.contains('3'), "美化（全角折半）必须同样落到 txt：{txt}");
    // JSON 文本是逐条 cue 的原文，与 txt 只差换行：字符必须一模一样。
    let no_newlines = |s: &str| s.chars().filter(|c| *c != '\n').collect::<String>();
    assert_eq!(
        no_newlines(&txt),
        no_newlines(&json_text),
        "txt 与字幕文本必须是同一份"
    );
    // SRT 会把长条折行（折在空格处），所以只比非空白字符。
    let srt_text: String = srt
        .lines()
        .filter(|line| !line.contains("-->") && line.trim().parse::<usize>().is_err())
        .collect::<Vec<_>>()
        .join(" ");
    let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    assert_eq!(
        squash(&txt),
        squash(&srt_text),
        "txt 与 SRT 文本必须一致\n{txt}\n---\n{srt}"
    );
}

#[test]
fn script_conversion_happens_after_alignment() {
    let mut run = Run::new("script", false);
    run.settings.text_script = "traditional".into();
    run.settings.output_txt = true;

    let provider = FakeProvider::new(
        "我们测试。",
        vec![
            AlignedToken {
                text: "我们".into(),
                start_sec: 0.20,
                end_sec: 1.10,
            },
            AlignedToken {
                text: "测试".into(),
                start_sec: 1.20,
                end_sec: 2.40,
            },
        ],
    );
    let (_stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    let srt = std::fs::read_to_string(run.app_root.join("output/sample.srt")).unwrap();
    assert!(
        srt.contains("我們測試。"),
        "SRT must carry the converted sentence: {srt}"
    );

    assert_eq!(provider.align_inputs(), vec!["我们测试。".to_string()]);
}

#[test]
fn transcript_matching_only_adds_timing_and_never_reflows_text() {
    let mut run = Run::new("transcript_verbatim", false);
    run.settings.output_srt = true;
    run.settings.output_txt = true;
    run.settings.subtitle_beautify = true;
    // 一行里两句、中间空行、末尾没有标点：原稿怎么排，产物就怎么写。
    let manuscript = "第一句。第二句。\n\n第三段没有结尾标点";
    let spoken: String = manuscript.chars().filter(|c| !c.is_whitespace()).collect();
    let provider = FakeProvider::new("unused", long_tokens(&spoken));
    let (_stages, result) = run.run_with_transcript(&provider, manuscript);
    let output = result.expect("transcript pipeline should succeed");
    assert!(
        output.ends_with("sample.aligned.srt"),
        "got {}",
        output.display()
    );

    let txt = std::fs::read_to_string(run.app_root.join("output/sample.aligned.txt")).unwrap();
    assert_eq!(
        txt,
        format!("{manuscript}\n"),
        "文稿匹配的正文必须原稿原样（不重排、不套美化）"
    );

    let srt = std::fs::read_to_string(&output).unwrap();
    let cue_text: Vec<&str> = srt
        .lines()
        .filter(|line| !line.contains("-->") && line.trim().parse::<usize>().is_err())
        .collect();
    assert!(
        cue_text
            .iter()
            .any(|line| line.trim() == "第一句。第二句。"),
        "一行两句仍是同一条字幕，不许在句末标点处再切：{srt}"
    );
}

#[test]
fn transcript_matching_supports_lrc_only_output() {
    let mut run = Run::new("transcript_lrc_only", false);
    run.settings.output_srt = false;
    run.settings.output_vtt = false;
    run.settings.output_ass = false;
    run.settings.output_txt = false;
    run.settings.output_json = false;
    run.settings.output_lrc = true;
    let manuscript = "第一行歌词\n第二行歌词";
    let spoken: String = manuscript.chars().filter(|c| !c.is_whitespace()).collect();
    let provider = FakeProvider::new("unused", long_tokens(&spoken));
    let (_stages, result) = run.run_with_transcript(&provider, manuscript);
    let output = result.expect("LRC-only transcript pipeline should succeed");
    assert!(
        output.ends_with("sample.aligned.lrc"),
        "got {}",
        output.display()
    );
    let lrc = std::fs::read_to_string(&output).unwrap();
    assert!(lrc.starts_with("[by:OneAsr]\n"), "{lrc}");
    assert!(lrc.contains("[length:"), "应写入实际音频时长标签：{lrc}");
    assert!(lrc.contains("]第一行歌词\n"), "{lrc}");
    assert!(lrc.contains("]第二行歌词\n"), "{lrc}");
}

#[test]
fn transcribe_supports_lrc_only_output() {
    let mut run = Run::new("transcribe_lrc_only", false);
    run.settings.output_srt = false;
    run.settings.output_vtt = false;
    run.settings.output_ass = false;
    run.settings.output_txt = false;
    run.settings.output_json = false;
    run.settings.output_lrc = true;
    let provider = FakeProvider::new("你好世界。", tokens());
    let (_stages, result) = run.run(&provider);
    let output = result.expect("LRC-only transcribe pipeline should succeed");
    assert!(output.ends_with("sample.lrc"), "got {}", output.display());
    let lrc = std::fs::read_to_string(&output).unwrap();
    assert!(lrc.starts_with("[by:OneAsr]\n"), "{lrc}");
    assert!(lrc.contains("[length:"), "应写入实际音频时长标签：{lrc}");
    assert!(lrc.contains("]你好世界。"), "{lrc}");
}

#[test]
fn transcript_alignment_surfaces_the_aligners_own_progress() {
    let run = Run::new("align_progress", false);
    let provider = FakeProvider::new(
        "unused",
        vec![AlignedToken {
            text: "你好".into(),
            start_sec: 0.10,
            end_sec: 1.00,
        }],
    )
    .with_align_progress(4);
    let (stages, result) = run.run_with_transcript(&provider, "你好世界。");
    let output = result.expect("transcript pipeline should succeed");
    assert!(
        output.ends_with("sample.aligned.srt"),
        "got {}",
        output.display()
    );
    assert_eq!(
        provider.aligner_ids(),
        vec![oneasr_core::ModelId::OmniAsrCtc300M.as_str().to_owned()],
        "文稿对齐必须真的加载 CTC——门禁查的和真跑的得是同一个模型"
    );

    let align_chunks: Vec<(usize, usize)> = stages
        .iter()
        .filter(|s| s.stage == oneasr_core::AsrStage::Aligning)
        .filter_map(|s| s.chunk)
        .collect();
    assert_eq!(
        align_chunks,
        vec![(1, 4), (2, 4), (3, 4), (4, 4)],
        "every tick must reach the UI stage, in order"
    );
}

#[test]
fn a_denominator_less_stage_keeps_its_chunk_empty() {
    let run = Run::new("align_no_progress", false);
    let provider = FakeProvider::new(
        "unused",
        vec![AlignedToken {
            text: "你好".into(),
            start_sec: 0.10,
            end_sec: 1.00,
        }],
    );
    let (stages, result) = run.run_with_transcript(&provider, "你好世界。");
    result.expect("transcript pipeline should succeed");

    for stage in &stages {
        if matches!(
            stage.stage,
            oneasr_core::AsrStage::LoadingAligner | oneasr_core::AsrStage::Exporting
        ) {
            assert_eq!(
                stage.chunk, None,
                "{:?} has no denominator and must not claim one",
                stage.stage
            );
        }
    }
}

#[test]
fn a_scratch_root_is_removed_when_it_goes_out_of_scope() {
    let dir = {
        let s = scratch_root("cleanup_scope");
        assert!(s.is_dir(), "夹具根应当先被建出来");
        s.0.clone()
    };
    assert!(!dir.exists(), "离开作用域后临时目录必须已被删除：{dir:?}");
}

#[test]
fn a_scratch_root_is_removed_even_when_the_test_panics() {
    let kept = std::sync::Arc::new(std::sync::Mutex::new(PathBuf::new()));
    let sink = kept.clone();
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let s = scratch_root("cleanup_panic");
        *sink.lock().unwrap() = s.0.clone();
        panic!("测试中途炸了");
    }));
    std::panic::set_hook(prev);

    assert!(outcome.is_err(), "应当真的 panic 了才对");
    let dir = kept.lock().unwrap().clone();
    assert!(!dir.exists(), "panic 也必须把临时目录清掉：{dir:?}");
}

fn install_fake_sensevoice(root: &Path) -> PathBuf {
    oneasr_core::model::testing::install_catalog_dir(
        oneasr_core::ModelId::SenseVoiceSmall,
        &root.join("models"),
    )
}

#[test]
fn a_selected_hotword_group_runs_the_rough_pass_and_injects_context() {
    let mut run = Run::new("hotword_on", false);
    run.settings.sensevoice_model_dir = install_fake_sensevoice(&run.app_root);

    run.settings.hotword_run = Some(oneasr_core::HotwordRun {
        group_id: "default".into(),
        group_name: "测试".into(),
        text: "窦神归来\n".into(),
        top_k: 20,
        threshold: 0.85,
    });

    let provider = FakeProvider::new("今天讲窦神归来的故事。", tokens())
        .with_rough_text("今天讲逗神归来的故事");
    let (stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    assert!(
        provider
            .log()
            .entries()
            .iter()
            .any(|entry| entry == "rough.load"),
        "必须真的加载了粗转引擎：{:?}",
        provider.log().entries()
    );
    assert!(
        stages
            .iter()
            .any(|s| s.stage == oneasr_core::AsrStage::RoughTranscribing),
        "阶段列表里要有「热词提取」：{stages:?}"
    );
    let contexts = provider.asr_contexts();
    assert!(
        contexts
            .iter()
            .any(|c| c.as_deref().is_some_and(|c| c.contains("窦神归来"))),
        "召回的热词必须拼进 context：{contexts:?}"
    );
    assert!(
        contexts.iter().flatten().all(|c| !c.is_empty()),
        "给了提示就不能是空串（空串等于没给）：{contexts:?}"
    );
}

#[test]
fn a_degenerate_hotword_decode_is_retried_without_context() {
    let mut run = Run::new("hotword_selfheal", false);
    run.settings.output_srt = false;
    run.settings.output_txt = true;
    run.settings.sensevoice_model_dir = install_fake_sensevoice(&run.app_root);
    run.settings.hotword_run = Some(oneasr_core::HotwordRun {
        group_id: "default".into(),
        group_name: "测试".into(),
        text: "窦神归来\n".into(),
        top_k: 20,
        threshold: 0.85,
    });

    let provider = FakeProvider::new("今天讲窦神归来的故事。", tokens())
        .with_rough_text("今天讲逗神归来的故事")
        .with_degenerate_asr(FakeDegeneration::WithContext);
    let (_stages, result) = run.run(&provider);
    let txt = result.expect("pipeline should succeed");

    let text = std::fs::read_to_string(&txt).unwrap();
    assert!(
        text.contains("今天讲窦神归来的故事"),
        "应该采用去掉 context 的干净结果：{text}"
    );
    assert!(
        !text.contains(FAKE_DEGENERATE_TEXT),
        "退化结果不许进正文：{text}"
    );

    let contexts = provider.asr_contexts();
    assert_eq!(contexts.len(), 2, "必须恰好重试一次：{contexts:?}");
    assert!(
        contexts[0]
            .as_deref()
            .is_some_and(|c| c.contains("窦神归来")),
        "第一跑必须带热词提示：{contexts:?}"
    );
    assert_eq!(contexts[1], None, "重试必须不带 context：{contexts:?}");
}

#[test]
fn a_degeneration_that_survives_the_retry_keeps_the_first_result() {
    let mut run = Run::new("hotword_selfheal_fail", false);
    run.settings.output_srt = false;
    run.settings.output_txt = true;
    run.settings.sensevoice_model_dir = install_fake_sensevoice(&run.app_root);
    run.settings.hotword_run = Some(oneasr_core::HotwordRun {
        group_id: "default".into(),
        group_name: "测试".into(),
        text: "窦神归来\n".into(),
        top_k: 20,
        threshold: 0.85,
    });

    let provider = FakeProvider::new("不会用到的干净文本", tokens())
        .with_rough_text("今天讲逗神归来的故事")
        .with_degenerate_asr(FakeDegeneration::Always);
    let (_stages, result) = run.run(&provider);
    let txt = result.expect("pipeline should still succeed");

    let text = std::fs::read_to_string(&txt).unwrap();
    assert!(
        text.contains(FAKE_DEGENERATE_TEXT),
        "救不回来时要保留第一次的结果：{text}"
    );
    assert!(
        !text.contains(FAKE_DEGENERATE_RETRY_TEXT),
        "不许把重试结果当正文：{text}"
    );
    assert_eq!(provider.asr_contexts().len(), 2, "还是只重试一次");
}

#[test]
fn a_degenerate_hotword_retry_error_is_propagated_not_swallowed() {
    let mut run = Run::new("hotword_retry_err", false);
    run.settings.sensevoice_model_dir = install_fake_sensevoice(&run.app_root);
    run.settings.hotword_run = Some(oneasr_core::HotwordRun {
        group_id: "default".into(),
        group_name: "测试".into(),
        text: "窦神归来\n".into(),
        top_k: 20,
        threshold: 0.85,
    });

    let provider = FakeProvider::new("不会用到", tokens())
        .with_rough_text("今天讲逗神归来的故事")
        .with_degenerate_asr(FakeDegeneration::WithContext)
        .with_fail_transcribe_at(1, "gpu device lost");
    let (_stages, result) = run.run(&provider);
    let err = result.expect_err("去热词重试遇到真实引擎错误必须上抛，不得静默提交退化结果");
    assert!(err.contains("gpu device lost"), "{err}");
    assert_eq!(provider.asr_contexts().len(), 2);
}

#[test]
fn cancel_in_progress_callback_stops_degenerate_retry_before_transcribe() {
    let mut run = Run::new("hotword_retry_cancel_cb", false);
    run.settings.sensevoice_model_dir = install_fake_sensevoice(&run.app_root);
    run.settings.hotword_run = Some(oneasr_core::HotwordRun {
        group_id: "default".into(),
        group_name: "测试".into(),
        text: "窦神归来\n".into(),
        top_k: 20,
        threshold: 0.85,
    });

    let cancel = oneasr_core::asr::CancelToken::new();
    let provider = FakeProvider::new("不会用到", tokens())
        .with_rough_text("今天讲逗神归来的故事")
        .with_degenerate_asr(FakeDegeneration::WithContext);
    let result = oneasr_core::asr::process_media_file_with_provider_cancel(
        &run.input,
        "sample.wav",
        &run.settings,
        &run.app_root,
        &provider,
        |update: StageUpdate| {
            if update.stage == oneasr_core::AsrStage::Transcribing
                && !provider.asr_contexts().is_empty()
            {
                cancel.cancel();
            }
        },
        ProcessExportOptions::default(),
        &cancel,
    )
    .map_err(|e| e.to_string());
    let err = result.expect_err("进度回调触发取消后必须立刻中止");
    assert!(err.contains("cancel") || err.contains("取消"), "{err}");
    assert_eq!(
        provider.asr_contexts().len(),
        1,
        "进度回调取消后不得再启动去热词重试推理"
    );
}

#[test]
fn an_unsupported_language_never_runs_the_rough_pass() {
    let mut run = Run::new("hotword_ja", false);
    run.settings.language = "ja".into();
    run.settings.sensevoice_model_dir = install_fake_sensevoice(&run.app_root);
    run.settings.hotword_run = Some(oneasr_core::HotwordRun {
        group_id: "default".into(),
        group_name: "测试".into(),
        text: "窦神归来\n".into(),
        top_k: 20,
        threshold: 0.85,
    });

    let provider =
        FakeProvider::new("日本語のテスト。", tokens()).with_rough_text("今天讲逗神归来的故事");
    let (stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    assert!(
        !provider
            .log()
            .entries()
            .iter()
            .any(|entry| entry.starts_with("rough.")),
        "非中英语言不该碰粗转引擎：{:?}",
        provider.log().entries()
    );
    assert!(
        !stages
            .iter()
            .any(|s| s.stage == oneasr_core::AsrStage::RoughTranscribing),
        "阶段列表里不该有「热词提取」：{stages:?}"
    );
    assert!(
        provider.asr_contexts().iter().all(Option::is_none),
        "非中英语言不该有 context：{:?}",
        provider.asr_contexts()
    );
}

#[test]
fn without_a_hotword_group_the_rough_pass_never_runs() {
    let run = Run::new("hotword_off", false);
    let provider = FakeProvider::new("今天讲窦神归来的故事。", tokens());
    let (stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    assert!(
        !provider
            .log()
            .entries()
            .iter()
            .any(|entry| entry.starts_with("rough.")),
        "不该加载 / 运行粗转：{:?}",
        provider.log().entries()
    );
    assert!(
        provider.asr_contexts().iter().all(Option::is_none),
        "没选热词就不该有 context：{:?}",
        provider.asr_contexts()
    );
    assert!(
        !stages
            .iter()
            .any(|s| s.stage == oneasr_core::AsrStage::RoughTranscribing),
        "不该报告「热词提取」：{stages:?}"
    );
}

#[test]
fn an_empty_hotword_group_is_refused_before_starting() {
    let mut run = Run::new("hotword_empty", false);
    run.settings.sensevoice_model_dir = install_fake_sensevoice(&run.app_root);
    run.settings.hotword_run = Some(oneasr_core::HotwordRun {
        group_id: "default".into(),
        group_name: "空组".into(),
        text: "   \n".into(),
        top_k: 20,
        threshold: 0.85,
    });
    let err = run.settings.can_start().expect_err("空组必须报错");
    assert!(err.contains("空组"), "报错要带上是哪个组：{err}");
}

#[test]
fn a_hotword_row_without_usable_words_runs_as_if_there_were_none() {
    let mut run = Run::new("hotword_gone", false);
    run.settings.sensevoice_model_dir = missing_sensevoice_dir(&run.app_root);
    run.settings.hotword_run = None;
    let provider = FakeProvider::new("今天讲窦神归来的故事。", tokens());
    let (_, result) = run.run(&provider);
    result.expect("组没了不等于跑不了：这一行显示的就是「无热词」");

    let mut run = Run::new("hotword_blank", false);
    run.settings.sensevoice_model_dir = missing_sensevoice_dir(&run.app_root);
    run.settings.hotword_run = Some(oneasr_core::HotwordRun {
        group_id: "default".into(),
        group_name: "空组".into(),
        text: "  \n ".into(),
        top_k: 20,
        threshold: 0.85,
    });
    let provider = FakeProvider::new("今天讲窦神归来的故事。", tokens());
    let (stages, result) = run.run(&provider);
    result.expect("空组不会跑粗转，也就不该被粗转模型挡住");

    assert!(
        !provider
            .log()
            .entries()
            .iter()
            .any(|entry| entry.starts_with("rough.")),
        "不该碰粗转引擎：{:?}",
        provider.log().entries()
    );
    assert!(
        !stages
            .iter()
            .any(|s| s.stage == oneasr_core::AsrStage::RoughTranscribing),
        "不该报告「热词提取」：{stages:?}"
    );
}

fn missing_sensevoice_dir(app_root: &Path) -> std::path::PathBuf {
    app_root.join("models").join("sensevoice-absent")
}

fn install_fake_fluid_asr(root: &Path) -> PathBuf {
    oneasr_core::model::testing::install_catalog_dir(
        oneasr_core::ModelId::FluidSpeechPro,
        &root.join("models"),
    )
}

fn english_tokens() -> Vec<AlignedToken> {
    vec![
        AlignedToken {
            text: "Hello".into(),
            start_sec: 0.20,
            end_sec: 1.10,
        },
        AlignedToken {
            text: "world.".into(),
            start_sec: 1.20,
            end_sec: 2.40,
        },
    ]
}

fn fluid_run(label: &str) -> Run {
    let mut run = Run::new(label, false);
    run.settings.asr_model = oneasr_core::model::FLUID_SPEECH_PRO.into();
    run.settings.asr_model_dir = install_fake_fluid_asr(&run.app_root);
    run.settings.language = "en".into();
    run
}

/// 让 Fluid 改用外挂对齐器（默认它自带时间戳）。
fn fluid_run_with_external_aligner(label: &str) -> Run {
    let mut run = fluid_run(label);
    run.settings.set_asr_timing(
        oneasr_core::ModelId::FluidSpeechPro,
        oneasr_core::settings::AsrTiming::Aligner(oneasr_core::ModelId::QwenAlignUltra),
    );
    run
}

fn absent_aligner_dir(root: &Path) -> PathBuf {
    let dir = root.join("models").join("aligner-absent");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn native_timestamps_write_subtitles_without_the_aligner() {
    let mut run = fluid_run("fluid_native");
    let absent = absent_aligner_dir(&run.app_root);
    run.settings
        .set_model_dir(oneasr_core::ModelId::QwenAlignUltra, absent.clone());
    run.settings
        .set_model_dir(oneasr_core::ModelId::OmniAsrCtc300M, absent);
    let words_path = run.app_root.join("output").join("sample.words.json");

    let provider =
        FakeProvider::new("Hello world.", english_tokens()).with_native_words(english_tokens());
    let (stages, result) = run.run_with_export(
        &provider,
        ProcessExportOptions {
            words_json: Some(words_path.clone()),
            timeline_json: false,
            timeline_cache: None,
        },
    );
    let srt = result.expect("自带时间轴不该需要对齐模型");

    assert_eq!(
        provider.log().entries(),
        vec!["asr.load", "asr.transcribe", "asr.drop"],
        "全程不许加载或运行对齐模型"
    );
    for stage in [
        oneasr_core::AsrStage::LoadingAligner,
        oneasr_core::AsrStage::Aligning,
    ] {
        assert!(
            !stages.iter().any(|s| s.stage == stage),
            "{stage:?} 不该出现在原生时间轴的运行里"
        );
    }

    let body = std::fs::read_to_string(&srt).expect("SRT 必须写出来");
    assert!(body.contains("Hello"), "{body}");
    assert!(
        body.contains("00:00:00,200"),
        "时间轴必须来自 ASR 自报的词边界：{body}"
    );
    assert!(
        body.contains("00:00:02,400"),
        "词边界要一路走到导出：{body}"
    );

    let words: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&words_path).unwrap()).unwrap();
    assert_eq!(words["unit"], "asr_word", "{words}");
    assert_eq!(
        words["note"],
        "Native ASR word timestamps after normalize_word_tokens; not sentence cues"
    );

    run.settings
        .can_start()
        .expect("原生时间轴下 aligner_model_dir 不应参与门禁");
}

#[test]
fn native_words_that_miss_part_of_the_text_fall_back_to_the_whole_span() {
    let run = fluid_run("fluid_partial_words");
    let words_path = run.app_root.join("output").join("sample.words.json");
    // 引擎只对齐上第一个词：第二个词在文本里、却不在词里。
    let partial = vec![english_tokens()[0].clone()];

    let provider = FakeProvider::new("Hello world.", english_tokens()).with_native_words(partial);
    let (_, result) = run.run_with_export(
        &provider,
        ProcessExportOptions {
            words_json: Some(words_path.clone()),
            timeline_json: false,
            timeline_cache: None,
        },
    );
    let srt = result.expect("词没盖住文本也要出字幕");
    let body = std::fs::read_to_string(&srt).expect("SRT 必须写出来");
    assert!(body.contains("Hello world."), "整段文本必须还在：{body}");
    assert!(
        !body.contains("00:00:00,200"),
        "残缺的词级边界不许用：{body}"
    );

    let words: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&words_path).unwrap()).unwrap();
    assert_eq!(words["word_count"], 1, "{words}");
    assert_eq!(words["words"][0]["text"], "Hello world.", "{words}");
}

#[test]
fn native_timestamps_off_falls_back_to_the_external_aligner() {
    let run = fluid_run_with_external_aligner("fluid_aligner");
    let words_path = run.app_root.join("output").join("sample.words.json");

    let provider = FakeProvider::new("Hello world.", tokens());
    let (stages, result) = run.run_with_export(
        &provider,
        ProcessExportOptions {
            words_json: Some(words_path.clone()),
            timeline_json: false,
            timeline_cache: None,
        },
    );
    result.expect("关掉原生时间轴就得靠对齐模型");

    let log = provider.log().entries();
    assert!(
        log.contains(&"aligner.load".to_string()) && log.contains(&"aligner.align".to_string()),
        "关掉原生时间轴必须回到外挂对齐：{log:?}"
    );
    assert!(
        stages
            .iter()
            .any(|s| s.stage == oneasr_core::AsrStage::LoadingAligner),
        "阶段列表里要有「加载时间轴模型」：{stages:?}"
    );

    let words: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&words_path).unwrap()).unwrap();
    assert_eq!(words["unit"], "aligner_token", "{words}");
}

#[test]
fn a_missing_aligner_model_blocks_the_native_timestamps_off_path() {
    let mut run = fluid_run_with_external_aligner("fluid_aligner_absent");
    run.settings.set_model_dir(
        oneasr_core::ModelId::QwenAlignUltra,
        absent_aligner_dir(&run.app_root),
    );

    let provider = FakeProvider::new("Hello world.", tokens());
    let (stages, result) = run.run(&provider);
    assert!(result.is_err(), "缺对齐模型必须失败");
    assert!(
        provider.log().entries().is_empty(),
        "失败要发生在任何引擎加载之前：{:?}",
        provider.log().entries()
    );
    assert!(stages.is_empty(), "{stages:?}");
}

#[test]
fn resuming_a_native_timestamps_task_keeps_the_native_words() {
    let mut run = fluid_run("fluid_resume");
    write_master_wav(&run.input, 70.0);
    run.settings.chunk_target_seconds = 30;

    let cancel = oneasr_core::asr::CancelToken::new();
    let stopper = FakeProvider::new("Hello world.", english_tokens())
        .with_native_words(english_tokens())
        .with_cancel_after(cancel.clone(), 1);
    let (_, stopped) = run.run_with_cancel(&stopper, &cancel);
    assert!(stopped.is_err(), "取消要中止任务");
    assert_eq!(
        stopper
            .log()
            .entries()
            .iter()
            .filter(|e| *e == "asr.transcribe")
            .count(),
        1,
        "只有一段解完：{:?}",
        stopper.log().entries()
    );

    let store = oneasr_core::task::WorkStore::open(
        &run.app_root,
        &run.input,
        oneasr_core::task::TaskKind::Transcribe,
        &run.settings,
    )
    .expect("断点目录应该还在");
    let record: oneasr_core::task::ChunkRecord = store
        .read_committed(oneasr_core::task::StageKey::chunk(0))
        .expect("第 1 段必须已落盘");
    let words = record.segments[0]
        .words
        .as_ref()
        .expect("原生时间轴必须随段落一起落盘");
    assert_eq!(words.len(), 2, "{words:?}");
    assert_eq!(words[0].t, "Hello");
    assert!((words[0].s - 0.20).abs() < 1e-6, "{:?}", words[0]);
    assert!((words[0].e - 1.10).abs() < 1e-6, "{:?}", words[0]);
    assert_eq!(words[1].t, "world.");
    assert!((words[1].s - 1.20).abs() < 1e-6, "{:?}", words[1]);

    let clean =
        FakeProvider::new("Hello world.", english_tokens()).with_native_words(english_tokens());
    let (_, second) = run.run(&clean);
    let srt = second.expect("续跑要把整条任务跑完");
    assert!(
        !clean.log().entries().iter().any(|e| e == "aligner.load"),
        "续跑同样不该碰对齐模型：{:?}",
        clean.log().entries()
    );

    let body = std::fs::read_to_string(&srt).unwrap();
    assert!(
        body.starts_with("1\n00:00:00,200 --> 00:00:02,400\nHello world.\n"),
        "第 1 段的字幕必须直接用断点里的词级时间轴：{body}"
    );
    let cues = body.matches(" --> ").count();
    assert!(cues >= 2, "样本应当被切成多段：{body}");
    assert_eq!(
        clean
            .log()
            .entries()
            .iter()
            .filter(|e| *e == "asr.transcribe")
            .count(),
        cues - 1,
        "续跑只该解还没落盘的段：{:?}",
        clean.log().entries()
    );
}

#[test]
fn auto_detection_hands_the_detected_language_to_the_aligner() {
    let mut run = Run::new("auto_handoff", false);
    run.settings.language = "auto".into();

    let provider = FakeProvider::new("日本語のテスト。", tokens()).with_detected_language("ja");
    let (_stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    assert_eq!(
        provider.align_languages(),
        vec!["ja".to_string()],
        "auto 模式下必须把模型自报的语种换成规范语种键交给对齐器，而不是把 \"auto\" 交给它"
    );
}

#[test]
fn auto_without_a_detected_language_stays_auto_for_the_aligner() {
    let mut run = Run::new("auto_no_detect", false);
    run.settings.language = "auto".into();

    let provider = FakeProvider::new("hello world", tokens());
    let (_stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    assert_eq!(provider.align_languages(), vec!["auto".to_string()]);
}

#[test]
fn a_concrete_language_is_passed_through_without_detection() {
    let mut run = Run::new("forced_language", false);
    run.settings.language = "zh".into();

    let provider = FakeProvider::new("你好世界。", tokens()).with_detected_language("ja");
    let (_stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");

    assert_eq!(
        provider.align_languages(),
        vec!["zh".to_string()],
        "指名语种时以用户的选择为准"
    );
}

#[test]
fn vad_refine_single_chunk_with_leading_silence_is_sliced_not_fed_whole_file() {
    // 单块 + 开头静音：块 [3.0, 28.4] 不等于整文件时，ASR 与对齐器必须拿到
    // 25.4s 的切片。修之前两边都拿 30s 整文件，词时间却仍加 3.0s 块起点，
    // 整条时间轴后移——这里断言喂料的时长，坏代码上必红。
    let mut run = Run::new("refine_single_leading_silence", false);
    run.settings.vad_refine = true;
    write_master_wav(&run.input, 30.0);
    seed_single_refine_chunk(&run, 30.0, (3.0, 28.4), (3.4, 28.0));

    let provider = FakeProvider::new("你好世界。", tokens());
    let (_, result) = run.run(&provider);
    let srt = result.expect("pipeline should succeed");

    let asr_durs = provider.asr_wav_durations();
    assert_eq!(asr_durs.len(), 1, "{asr_durs:?}");
    assert!(
        (asr_durs[0] - 25.4).abs() < 0.01,
        "ASR 应拿到块切片而不是整文件: {asr_durs:?}"
    );
    let align_durs = provider.align_wav_durations();
    assert_eq!(align_durs.len(), 1, "{align_durs:?}");
    assert!(
        (align_durs[0] - 25.4).abs() < 0.01,
        "对齐器应拿到块切片而不是整文件: {align_durs:?}"
    );

    let body = std::fs::read_to_string(&srt).unwrap();
    assert!(
        body.contains("00:00:03,200"),
        "首词应落在块起点+0.2s: {body}"
    );
    assert!(
        body.contains("00:00:05,400"),
        "末词应落在块起点+2.4s: {body}"
    );
}

#[test]
fn vad_refine_single_chunk_with_leading_silence_native_words_are_sliced_too() {
    // ASR 自带时间戳走同一条 settle_chunk：喂整文件时原生词时间同样被加块起点。
    let mut run = fluid_run("refine_native_leading_silence");
    run.settings.vad_refine = true;
    write_master_wav(&run.input, 30.0);
    seed_single_refine_chunk(&run, 30.0, (3.0, 28.4), (3.4, 28.0));

    let provider =
        FakeProvider::new("Hello world.", english_tokens()).with_native_words(english_tokens());
    let (_, result) = run.run(&provider);
    let srt = result.expect("pipeline should succeed");

    let asr_durs = provider.asr_wav_durations();
    assert_eq!(asr_durs.len(), 1, "{asr_durs:?}");
    assert!(
        (asr_durs[0] - 25.4).abs() < 0.01,
        "Native 路径也应拿到块切片: {asr_durs:?}"
    );

    let body = std::fs::read_to_string(&srt).unwrap();
    assert!(
        body.contains("00:00:03,200"),
        "原生首词应落在块起点+0.2s: {body}"
    );
}

#[test]
fn aligning_progress_reports_completed_segments_only() {
    // 对齐进度只能报已完成数：段还没算完不能先报满，否则剩余时间会被
    // 外推成 0（「还没算就说剩余不到 1 分钟」）。单段时旧发射点为 (1, 1)。
    let run = Run::new("align_reports_completed_only", false);
    let provider = FakeProvider::new("你好世界。", tokens());
    let (stages, result) = run.run(&provider);
    result.expect("pipeline should succeed");
    let aligning: Vec<(usize, usize)> = stages
        .iter()
        .filter(|s| s.stage == oneasr_core::AsrStage::Aligning)
        .filter_map(|s| s.chunk)
        .collect();
    assert!(!aligning.is_empty(), "应有对齐进度事件");
    for (done, total) in &aligning {
        assert!(done < total, "对齐进度不能在段完成前先报满：{aligning:?}");
    }
}

#[test]
fn all_zero_audio_skips_asr_and_returns_empty_transcribe() {
    let run = Run::new("all_zero_skips_asr", false);
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&run.input, spec).expect("create wav");
    for _ in 0..32_000 {
        writer.write_sample(0i16).expect("write zero");
    }
    writer.finalize().expect("finalize wav");

    let provider = FakeProvider::new("不应被调用", tokens());
    let (_, result) = run.run(&provider);
    let err = result.expect_err("全零音频应诚实返回 EmptyTranscribe");
    assert_eq!(
        err,
        oneasr_core::asr::AsrError::EmptyTranscribe(1).to_string(),
        "unexpected error: {err}"
    );
    assert!(
        !provider
            .log()
            .entries()
            .iter()
            .any(|e| e == "asr.transcribe"),
        "全零音频不得送进 asr.transcribe：{:?}",
        provider.log().entries()
    );
}

#[test]
fn fully_resumed_transcribe_and_align_skip_loading_engines() {
    let run = Run::new("fully_resumed_skips_engine_loads", false);
    {
        let mut store = oneasr_core::task::WorkStore::open(
            &run.app_root,
            &run.input,
            oneasr_core::task::TaskKind::Transcribe,
            &run.settings,
        )
        .expect("open work store");
        store.set_duration(4.0);
        store.save_plan(&oneasr_core::task::PlanRecord {
            duration_secs: 4.0,
            chunk_sec: run
                .settings
                .chunk_target_seconds_of(run.settings.selected_asr_id()),
            chunks: vec![(0.0, 4.0)],
            speech_segments: vec![(0.0, 4.0)],
            multi_chunk: false,
            vad_refine: false,
        });
        let producer = oneasr_core::task::Producer::default();
        assert!(store.commit_bytes(
            oneasr_core::task::StageKey::chunk(0),
            &oneasr_core::task::ChunkRecord {
                i: 0,
                segments: vec![oneasr_core::task::ChunkSegment {
                    start: 0.0,
                    end: 4.0,
                    text: "你好世界。".into(),
                    lang: "zh".into(),
                    words: None,
                }],
            },
            &producer,
        ));
        assert!(store.commit_bytes(
            oneasr_core::task::StageKey::align(0),
            &oneasr_core::task::AlignRecord {
                i: 0,
                tokens: vec![
                    oneasr_core::task::AlignToken {
                        t: "你好".into(),
                        s: 0.2,
                        e: 0.8,
                    },
                    oneasr_core::task::AlignToken {
                        t: "世界。".into(),
                        s: 0.8,
                        e: 1.5,
                    },
                ],
                whole_span_fallback: false,
            },
            &producer,
        ));
    }

    let provider = FakeProvider::new("不应调用", tokens());
    let (_, result) = run.run(&provider);
    result.expect("fully resumed pipeline should succeed without loading engines");
    let entries = provider.log().entries();
    assert!(
        entries.is_empty(),
        "全部断点已完成时不应加载任何引擎：{entries:?}"
    );
}

#[test]
fn recomputing_corrupt_earlier_chunk_invalidates_stale_alignment() {
    // 复现 Codex P1 #2：旧跑给静音 chunk 0 提交了幻觉，给 chunk 1 提交了真实语音，并缓存了 align 0。
    // 当 chunk 0 损坏并在续跑时被重算为空块，chunk 1 会前移到下标 0；旧 align 0 必须作废。
    let run = Run::new("invalidate_stale_align", false);
    write_master_wav(&run.input, 8.0);
    // 让第 0 块（0..4s）是全零静音，第 1 块（4..8s）是正弦音。
    {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&run.input, spec).unwrap();
        for _ in 0..(16_000 * 4) {
            w.write_sample(0i16).unwrap();
        }
        for i in 0..(16_000 * 4) {
            w.write_sample(((i as f32 * 0.01).sin() * 200.0) as i16)
                .unwrap();
        }
        w.finalize().unwrap();
    }
    let work_dir = {
        let mut store = oneasr_core::task::WorkStore::open(
            &run.app_root,
            &run.input,
            oneasr_core::task::TaskKind::Transcribe,
            &run.settings,
        )
        .unwrap();
        store.set_duration(8.0);
        store.save_plan(&oneasr_core::task::PlanRecord {
            duration_secs: 8.0,
            chunk_sec: run
                .settings
                .chunk_target_seconds_of(run.settings.selected_asr_id()),
            chunks: vec![(0.0, 4.0), (4.0, 8.0)],
            speech_segments: vec![(0.0, 8.0)],
            multi_chunk: true,
            vad_refine: false,
        });
        let producer = oneasr_core::task::Producer::default();
        assert!(store.commit_bytes(
            oneasr_core::task::StageKey::chunk(0),
            &oneasr_core::task::ChunkRecord {
                i: 0,
                segments: vec![oneasr_core::task::ChunkSegment {
                    start: 0.0,
                    end: 4.0,
                    text: "旧幻觉".into(),
                    lang: "zh".into(),
                    words: None,
                }],
            },
            &producer,
        ));
        assert!(store.commit_bytes(
            oneasr_core::task::StageKey::chunk(1),
            &oneasr_core::task::ChunkRecord {
                i: 1,
                segments: vec![oneasr_core::task::ChunkSegment {
                    start: 4.0,
                    end: 8.0,
                    text: "真实语音。".into(),
                    lang: "zh".into(),
                    words: None,
                }],
            },
            &producer,
        ));
        assert!(store.commit_bytes(
            oneasr_core::task::StageKey::align(0),
            &oneasr_core::task::AlignRecord {
                i: 0,
                tokens: vec![oneasr_core::task::AlignToken {
                    t: "旧幻觉".into(),
                    s: 0.1,
                    e: 1.0,
                }],
                whole_span_fallback: false,
            },
            &producer,
        ));
        store.dir().to_path_buf()
    };
    // 破坏 chunk 0 产物触发重算。
    std::fs::write(work_dir.join("chunks").join("0000.json"), b"corrupt").unwrap();
    let provider = FakeProvider::new(
        "真实语音。",
        vec![AlignedToken {
            text: "真实语音。".into(),
            start_sec: 0.2,
            end_sec: 1.2,
        }],
    );
    let (_, result) = run.run(&provider);
    let srt = result.expect("resume should succeed");
    let body = std::fs::read_to_string(&srt).unwrap();
    assert!(
        !body.contains("旧幻觉"),
        "重算 chunk 0 后不得复用旧的 align 0：{body}"
    );
    assert!(body.contains("真实语音"), "真实语音必须保留：{body}");
}
