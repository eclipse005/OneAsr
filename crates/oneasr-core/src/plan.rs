//! 管线计划：把「选了什么模型 + 开了什么属性 + 要什么输出」一次性推成流程。
//!
//! 这里是策略层**唯一**推导流程的地方。管线的阶段分支、开始前的预检、CLI 的
//! 进度阶段表、GUI 的指示灯与可选项都读同一个计划，不再各自判断一遍——
//! 判断散在多处时，每加一个模型就要重新对一遍，漏一处就是假绿或假红。
//!
//! 计划是纯函数：只吃 `Settings` 与导出选项，不碰文件系统、不加载模型，
//! 因此可以脱离环境单测。

use crate::asr::{AsrStage, ProcessExportOptions};
use crate::hotword::HotwordIndex;
use crate::model::ModelId;
use crate::settings::{AsrTiming, Settings};

/// 文稿对齐（字幕 Tab：用户给文稿 + 音视频，只出字幕）固定用 CTC。
///
/// 这条路径把**整篇**音频一次性喂给对齐器，没有分段边界。只有 CTC 内部自己
/// 开窗（30 s + 2 s 上下文），显存才随时长线性增长；其它对齐器单次吃不下
/// 整篇，所以这里钉死，而不是让每个调用方各自记得去改全局设置。
pub const TRANSCRIPT_ALIGNER: ModelId = ModelId::OmniAsrCtc300M;

/// 时间轴从哪里来。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimingSource {
    /// 转写模型自带词级时间戳，全程不加载对齐模型。
    Native,
    /// 用外挂对齐模型给转写结果打轴。
    Aligner(ModelId),
}

/// 一次任务实际要跑的流程。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelinePlan {
    stages: Vec<AsrStage>,
    timing: TimingSource,
    wants_timed: bool,
    rough: bool,
}

impl PipelinePlan {
    /// 转写任务：VAD 分段 → 逐块转写 →（需要时）打轴 → 导出。
    pub fn for_transcribe(settings: &Settings, export: &ProcessExportOptions) -> Self {
        let wants_timed = wants_timed_output(settings, export);
        let timing = timing_source(settings);
        let rough = rough_will_run(settings);

        let mut stages = vec![AsrStage::Converting, AsrStage::Planning];
        if rough {
            stages.push(AsrStage::RoughTranscribing);
        }
        stages.push(AsrStage::LoadingAsr);
        stages.push(AsrStage::Transcribing);
        if wants_timed && matches!(timing, TimingSource::Aligner(_)) {
            stages.push(AsrStage::LoadingAligner);
            stages.push(AsrStage::Aligning);
        }
        stages.push(AsrStage::Exporting);
        if settings.output_burn_mp4 && wants_timed {
            stages.push(AsrStage::Burning);
        }

        Self {
            stages,
            timing,
            wants_timed,
            rough,
        }
    }

    /// 文稿任务：不转写，整篇音频 + 整篇文稿直接打轴。
    pub fn for_transcript() -> Self {
        Self::for_transcript_with(&Settings::default())
    }

    pub fn for_transcript_with(settings: &Settings) -> Self {
        let mut stages = vec![
            AsrStage::Converting,
            AsrStage::LoadingAligner,
            AsrStage::Aligning,
            AsrStage::Exporting,
        ];
        if settings.output_burn_mp4 {
            stages.push(AsrStage::Burning);
        }
        Self {
            stages,
            timing: TimingSource::Aligner(TRANSCRIPT_ALIGNER),
            wants_timed: true,
            rough: false,
        }
    }

    /// 阶段序列，按实际执行顺序。
    pub fn stages(&self) -> &[AsrStage] {
        &self.stages
    }

    pub fn timing(&self) -> TimingSource {
        self.timing
    }

    /// 这次任务要不要带时间轴的产物（SRT / VTT / ASS / LRC / JSON / 词表）。
    pub fn wants_timed_output(&self) -> bool {
        self.wants_timed
    }

    /// 会不会跑热词粗转写（SenseVoice 召回热词）。
    pub fn runs_rough_transcribe(&self) -> bool {
        self.rough
    }

    /// 会不会加载并运行对齐模型。
    pub fn needs_aligner(&self) -> bool {
        self.wants_timed && matches!(self.timing, TimingSource::Aligner(_))
    }
}

fn wants_timed_output(settings: &Settings, export: &ProcessExportOptions) -> bool {
    settings.output_srt
        || settings.output_vtt
        || settings.output_ass
        || settings.output_lrc
        || settings.output_json
        || export.words_json.is_some()
        || export.timeline_json
}

/// 时间轴来源只从「每张 ASR 卡记的时间轴」推导。
fn timing_source(settings: &Settings) -> TimingSource {
    match settings.asr_timing_of(settings.selected_asr_id()) {
        AsrTiming::Builtin => TimingSource::Native,
        AsrTiming::Aligner(id) => TimingSource::Aligner(id),
    }
}

fn rough_will_run(settings: &Settings) -> bool {
    if !settings.needs_sensevoice_for(&settings.language) {
        return false;
    }
    let Some(run) = settings.hotword_run.as_ref().filter(|run| run.is_usable()) else {
        return false;
    };
    !HotwordIndex::new(&run.text, run.threshold).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ModelId;

    fn base() -> Settings {
        Settings {
            language: "zh".into(),
            ..Settings::default()
        }
    }

    #[test]
    fn txt_only_never_loads_an_aligner() {
        let mut s = base();
        s.output_srt = false;
        s.output_txt = true;
        let plan = PipelinePlan::for_transcribe(&s, &ProcessExportOptions::default());
        assert!(!plan.wants_timed_output());
        assert!(!plan.needs_aligner());
        assert!(!plan.stages().contains(&AsrStage::LoadingAligner));
        assert!(!plan.stages().contains(&AsrStage::Aligning));
    }

    #[test]
    fn a_model_without_native_timestamps_always_goes_through_the_aligner() {
        let mut s = base();
        s.asr_model = ModelId::Qwen3Asr06B.as_str().into();
        let plan = PipelinePlan::for_transcribe(&s, &ProcessExportOptions::default());
        assert_eq!(
            plan.timing(),
            TimingSource::Aligner(ModelId::default_aligner())
        );
        assert!(plan.needs_aligner());
        assert_eq!(
            plan.stages(),
            [
                AsrStage::Converting,
                AsrStage::Planning,
                AsrStage::LoadingAsr,
                AsrStage::Transcribing,
                AsrStage::LoadingAligner,
                AsrStage::Aligning,
                AsrStage::Exporting,
            ]
        );
    }

    #[test]
    fn a_native_timestamps_model_skips_the_aligner_stages() {
        let mut s = base();
        s.asr_model = ModelId::FluidSpeechPro.as_str().into();
        s.language = "en".into();
        let plan = PipelinePlan::for_transcribe(&s, &ProcessExportOptions::default());
        assert_eq!(plan.timing(), TimingSource::Native);
        assert!(!plan.needs_aligner());
        assert!(!plan.stages().contains(&AsrStage::LoadingAligner));
    }

    #[test]
    fn the_same_model_can_be_told_to_use_an_external_aligner() {
        let mut s = base();
        s.asr_model = ModelId::FluidSpeechPro.as_str().into();
        s.language = "en".into();
        s.set_asr_timing(
            ModelId::FluidSpeechPro,
            AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
        );
        let plan = PipelinePlan::for_transcribe(&s, &ProcessExportOptions::default());
        assert_eq!(
            plan.timing(),
            TimingSource::Aligner(ModelId::OmniAsrCtc300M)
        );
        assert!(plan.needs_aligner());
    }

    #[test]
    fn words_json_alone_pulls_in_the_aligner() {
        let mut s = base();
        s.asr_model = ModelId::Qwen3Asr06B.as_str().into();
        s.output_srt = false;
        let export = ProcessExportOptions {
            words_json: Some(std::path::PathBuf::from("w.json")),
            timeline_json: false,
            timeline_cache: None,
        };
        let plan = PipelinePlan::for_transcribe(&s, &export);
        assert!(plan.wants_timed_output());
        assert!(plan.needs_aligner());
    }

    #[test]
    fn a_usable_hotword_group_adds_the_rough_stage() {
        let mut s = base();
        s.asr_model = ModelId::Qwen3Asr06B.as_str().into();
        s.hotword_run = Some(crate::hotword::HotwordRun {
            group_id: "default".into(),
            group_name: "默认".into(),
            text: "甲词".into(),
            top_k: 20,
            threshold: 0.85,
        });
        let plan = PipelinePlan::for_transcribe(&s, &ProcessExportOptions::default());
        assert!(plan.runs_rough_transcribe());
        assert!(plan.stages().contains(&AsrStage::RoughTranscribing));

        // 空组等于没开热词：不该多跑一遍粗转写。
        s.hotword_run = Some(crate::hotword::HotwordRun {
            group_id: "default".into(),
            group_name: "默认".into(),
            text: "   ".into(),
            top_k: 20,
            threshold: 0.85,
        });
        assert!(
            !PipelinePlan::for_transcribe(&s, &ProcessExportOptions::default())
                .runs_rough_transcribe()
        );
    }

    #[test]
    fn output_burn_mp4_adds_burning_stage_for_timed_plans_only() {
        let mut s = base();
        s.output_burn_mp4 = true;
        let timed = PipelinePlan::for_transcribe(&s, &ProcessExportOptions::default());
        assert_eq!(timed.stages().last(), Some(&AsrStage::Burning));

        let tx_plan = PipelinePlan::for_transcript_with(&s);
        assert_eq!(tx_plan.stages().last(), Some(&AsrStage::Burning));

        s.output_srt = false;
        s.output_vtt = false;
        s.output_ass = false;
        s.output_lrc = false;
        s.output_json = false;
        s.output_txt = true;
        let txt_only = PipelinePlan::for_transcribe(&s, &ProcessExportOptions::default());
        assert!(!txt_only.stages().contains(&AsrStage::Burning));
    }

    #[test]
    fn lrc_only_still_requires_timing_and_aligner() {
        let mut s = base();
        s.output_srt = false;
        s.output_vtt = false;
        s.output_ass = false;
        s.output_json = false;
        s.output_txt = false;
        s.output_lrc = true;
        s.select_asr_model(ModelId::Qwen3Asr06B);
        let plan = PipelinePlan::for_transcribe(&s, &ProcessExportOptions::default());
        assert!(plan.wants_timed_output(), "仅选 LRC 仍属于带时间轴产物");
        assert!(
            plan.needs_aligner(),
            "无内置时间轴模型时仅选 LRC 必须跑对齐器"
        );
    }

    #[test]
    fn the_transcript_plan_is_pinned_to_ctc_and_never_transcribes() {
        let plan = PipelinePlan::for_transcript();
        assert_eq!(
            plan.timing(),
            TimingSource::Aligner(ModelId::OmniAsrCtc300M),
            "文稿对齐必须钉死 CTC，不能跟着打轴用的对齐器走"
        );
        assert!(plan.needs_aligner());
        assert!(!plan.runs_rough_transcribe());
        assert!(!plan.stages().contains(&AsrStage::LoadingAsr));
        assert!(!plan.stages().contains(&AsrStage::Transcribing));
        assert!(!plan.stages().contains(&AsrStage::Planning));
    }

    #[test]
    fn exporting_is_always_the_last_stage() {
        for plan in [
            PipelinePlan::for_transcribe(&base(), &ProcessExportOptions::default()),
            PipelinePlan::for_transcript(),
        ] {
            assert_eq!(plan.stages().last(), Some(&AsrStage::Exporting));
            assert_eq!(plan.stages().first(), Some(&AsrStage::Converting));
        }
    }
}
