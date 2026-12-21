//! 评分明细浮层的状态：跟着光标走的那张小纸条。
//!
//! 刻度行只管上报「鼠标在我这儿」和「鼠标在哪儿」；什么时候显示、显示什么、
//! 什么时候收起来，都由这里统一管——一次决策只住一处。

use std::rc::Rc;

use gpui_kit::*;

use oneasr_core::ModelId;

use crate::app::OneAsrApp;
use crate::design::motion;
use crate::ui::score_tip::ScoreTip;
use crate::ui::scores;

/// 评分浮层状态。
#[derive(Default)]
pub(crate) struct ScoreTipState {
    /// 当前悬停的模型与光标位置（窗口坐标）。
    at: Option<(ModelId, Point<Pixels>)>,
    /// 明细文本：跟着当前悬停的模型走。
    pub(crate) text: String,
    /// 已经显示出来的浮层。
    pub(crate) shown: Option<Entity<ScoreTip>>,
    /// 延时打开的任务：鼠标扫过一排卡不该一路弹提示。
    open: Option<Task<()>>,
}

impl OneAsrApp {
    /// 刻度行用的回调：把悬停与光标位置报给应用状态。
    pub(crate) fn score_tip_handler(cx: &mut Context<Self>) -> scores::TipHandler {
        let app = cx.entity().downgrade();
        Rc::new(move |id, pos, cx| {
            let _ = app.update(cx, |app, cx| app.score_tip_report(id, pos, cx));
        })
    }

    /// 刻度行上报悬停。`pos` 为 `None` 表示鼠标已经离开。
    fn score_tip_report(
        &mut self,
        id: ModelId,
        pos: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        match pos {
            None => self.score_tip_close(cx),
            Some(pos) => self.score_tip_hover(id, pos, cx),
        }
    }

    /// 鼠标停在刻度上：记住位置，到点把浮层摆出来。
    fn score_tip_hover(&mut self, id: ModelId, pos: Point<Pixels>, cx: &mut Context<Self>) {
        // 换模型才换文字。**第一次悬停也算换**：那时还没有「上一个模型」，
        // 少了这一句，明细就永远写不进去，浮层成了看不见的空壳。
        let changed = match self.score_tip.at.as_ref() {
            Some((cur, _)) => *cur != id,
            None => true,
        };
        self.score_tip.at = Some((id, pos));
        if changed {
            // 换了一张卡：明细换掉，延时也重新算。
            self.score_tip.text = scores::tip(id);
            self.score_tip.open = None;
        }
        if let Some(tip) = self.score_tip.shown.clone() {
            // 已经在显示：跟着光标走。借明细串传过去即可——follow 同步执行，
            // update 调用期间借用不越界，不必为一次鼠标移动拷一遍字符串。
            let text = &self.score_tip.text;
            tip.update(cx, |tip, cx| tip.follow(text, pos, cx));
            return;
        }
        if self.score_tip.open.is_none() {
            self.score_tip_open(cx);
        }
    }

    /// 鼠标离开了：浮层收起来，没到点的延时也作废。
    pub(crate) fn score_tip_close(&mut self, cx: &mut Context<Self>) {
        self.score_tip.open = None;
        self.score_tip.at = None;
        if self.score_tip.shown.take().is_some() {
            cx.notify();
        }
    }

    /// 起延时任务：鼠标扫过一排卡不该一路弹提示。
    fn score_tip_open(&mut self, cx: &mut Context<Self>) {
        self.score_tip.open = Some(cx.spawn(async move |app, cx| {
            cx.background_executor()
                .timer(motion::DELAY_HOVER_OPEN)
                .await;
            let _ = app.update(cx, |app, cx| app.score_tip_show(cx));
        }));
    }

    /// 延时到了：把浮层摆在鼠标当时所在的位置。
    fn score_tip_show(&mut self, cx: &mut Context<Self>) {
        let Some((_, pos)) = self.score_tip.at else {
            return;
        };
        if self.score_tip.shown.is_some() {
            return;
        }
        let text = self.score_tip.text.clone();
        self.score_tip.shown = Some(cx.new(|_cx| ScoreTip::new(text, pos)));
        cx.notify();
    }
}
