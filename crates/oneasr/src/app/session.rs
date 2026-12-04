use oneasr_core::asr::CancelToken;

use crate::app::worker::RunEvent;

/// 谁在跑。
///
/// 以前这件事由子进程的生命周期保证：`kill()` 之后旧进程不可能再发事件。
/// 改成进程内执行以后，取消只是置一个原子位，任务还要再跑一会儿才收尾，
/// 这段时间里下一条任务已经可能起来了——所以执行位必须自己守住。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum JobState {
    #[default]
    Idle,
    Running {
        job_id: u64,
        task_id: String,
    },
    Cancelling {
        job_id: u64,
        task_id: String,
    },
}

pub struct StartedJob {
    pub job_id: u64,
    pub cancel: CancelToken,
}

/// `on_job_event` 的裁定：只有这两种才允许落到任务行上。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventDecision {
    /// 过期任务的事件，或者当前根本没在跑——直接丢。
    Ignore,
    Progress {
        task_id: String,
    },
    /// 终态事件，执行位已归还。
    Finished {
        task_id: String,
    },
}

#[derive(Debug, Default)]
pub struct JobSession {
    next_job_id: u64,
    state: JobState,
    cancel: Option<CancelToken>,
}

impl JobSession {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub fn state(&self) -> &JobState {
        &self.state
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.state, JobState::Idle)
    }

    #[cfg(test)]
    pub fn active_task_id(&self) -> Option<&str> {
        match &self.state {
            JobState::Idle => None,
            JobState::Running { task_id, .. } | JobState::Cancelling { task_id, .. } => {
                Some(task_id)
            }
        }
    }

    /// 只有 Idle 时才放行；Running / Cancelling 下一律返回 None，从根上杜绝抢跑。
    pub fn try_start(&mut self, task_id: impl Into<String>) -> Option<StartedJob> {
        if !self.is_idle() {
            return None;
        }
        self.next_job_id += 1;
        let job_id = self.next_job_id;
        let cancel = CancelToken::new();
        self.cancel = Some(cancel.clone());
        self.state = JobState::Running {
            job_id,
            task_id: task_id.into(),
        };
        Some(StartedJob { job_id, cancel })
    }

    /// 只置取消位并把状态切到 `Cancelling`，不阻塞调用方，也不释放执行位。
    pub fn request_cancel(&mut self) -> bool {
        match &self.state {
            JobState::Running { job_id, task_id } => {
                if let Some(token) = &self.cancel {
                    token.cancel();
                }
                self.state = JobState::Cancelling {
                    job_id: *job_id,
                    task_id: task_id.clone(),
                };
                true
            }
            JobState::Idle | JobState::Cancelling { .. } => false,
        }
    }

    /// 事件判别的唯一入口：先比 `job_id`，再决定是进度还是终态。
    pub fn on_job_event(&mut self, job_id: u64, event: &RunEvent) -> EventDecision {
        let (active, task_id) = match &self.state {
            JobState::Idle => return EventDecision::Ignore,
            JobState::Running { job_id, task_id } | JobState::Cancelling { job_id, task_id } => {
                (*job_id, task_id.clone())
            }
        };
        if active != job_id {
            return EventDecision::Ignore;
        }
        if matches!(event, RunEvent::Done { .. } | RunEvent::Failed { .. }) {
            self.state = JobState::Idle;
            self.cancel = None;
            return EventDecision::Finished { task_id };
        }
        EventDecision::Progress { task_id }
    }

    /// 引擎线程没了，执行位跟着作废。
    pub fn reset(&mut self) {
        self.state = JobState::Idle;
        self.cancel = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{EventDecision, JobSession, JobState};
    use crate::app::worker::RunEvent;

    fn failed(cancelled: bool) -> RunEvent {
        RunEvent::Failed {
            message: "x".into(),
            cancelled,
        }
    }

    fn stage() -> RunEvent {
        RunEvent::Stage {
            stage: oneasr_core::AsrStage::Transcribing.key(),
            label: "转写".into(),
            chunk: Some((1, 2)),
        }
    }

    #[test]
    fn a_second_start_is_refused_while_one_is_running() {
        let mut session = JobSession::new();
        assert!(session.try_start("a").is_some());

        assert!(
            session.try_start("b").is_none(),
            "同一条执行位上不许再起第二条任务"
        );
        assert_eq!(session.active_task_id(), Some("a"));
    }

    #[test]
    fn a_second_start_is_refused_while_cancelling() {
        let mut session = JobSession::new();
        session.try_start("a").expect("start");
        assert!(session.request_cancel());
        assert!(!session.is_idle(), "取消不等于已经收尾");
        assert!(session.try_start("b").is_none());
    }

    #[test]
    fn events_from_a_previous_job_are_ignored() {
        let mut session = JobSession::new();
        let first = session.try_start("a").expect("start");
        assert_eq!(
            session.on_job_event(first.job_id, &failed(true)),
            EventDecision::Finished {
                task_id: "a".into()
            }
        );

        let second = session.try_start("b").expect("start");
        assert_eq!(
            session.on_job_event(first.job_id, &failed(true)),
            EventDecision::Ignore,
            "旧任务迟到的事件不许打到新任务上"
        );
        assert_eq!(
            session.on_job_event(second.job_id, &stage()),
            EventDecision::Progress {
                task_id: "b".into()
            }
        );
    }

    #[test]
    fn cancelling_keeps_the_slot_until_the_job_reports_back() {
        let mut session = JobSession::new();
        let job = session.try_start("a").expect("start");
        assert!(session.request_cancel());
        assert_eq!(
            *session.state(),
            JobState::Cancelling {
                job_id: job.job_id,
                task_id: "a".into()
            }
        );

        let decision = session.on_job_event(job.job_id, &failed(true));
        assert_eq!(
            decision,
            EventDecision::Finished {
                task_id: "a".into()
            }
        );
        assert!(session.is_idle(), "终态事件之后执行位才归还");
        assert!(session.try_start("b").is_some());
    }

    #[test]
    fn events_are_ignored_when_nothing_is_running() {
        let mut session = JobSession::new();
        assert_eq!(session.on_job_event(1, &stage()), EventDecision::Ignore);
        assert!(!session.request_cancel());
    }
}
