use std::time::{Duration, Instant};

use ai_translator::{
    settings::{Optimization, Protocol, Settings},
    translation::CancellationToken,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) source: String,
    provider: String,
    model: String,
    target: String,
    addition: String,
    endpoint: String,
    protocol: Protocol,
    optimization: Option<Optimization>,
    template: String,
}

impl Snapshot {
    pub(crate) fn new(source: &str, settings: &Settings) -> Option<Self> {
        if source.trim().is_empty() {
            return None;
        }
        let (provider, model) = settings.selected_model()?;
        let (target, addition) = settings.selected_mappings()?;
        Some(Self {
            source: source.into(),
            provider: provider.id.clone(),
            model: model.name.clone(),
            target: target.value.clone(),
            addition: addition.value.clone(),
            endpoint: provider.base_url.clone(),
            protocol: provider.protocol,
            optimization: provider.optimize.then_some(provider.optimization),
            template: settings.prompt_template.clone(),
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Countdown {
    pub(crate) id: u64,
    pub(crate) starts: Instant,
    pub(crate) ends: Instant,
}

impl Countdown {
    pub(crate) fn remaining_fraction(self, now: Instant) -> Option<f32> {
        (now >= self.starts).then(|| {
            self.ends.saturating_duration_since(now).as_secs_f32()
                / (self.ends - self.starts).as_secs_f32()
        })
    }
}

struct Job {
    id: u64,
    snapshot: Snapshot,
    cancellation: CancellationToken,
    received_text: bool,
}

#[derive(Default)]
pub(crate) struct Workflow {
    generation: u64,
    input: Option<Snapshot>,
    pub(crate) countdown: Option<Countdown>,
    active: Option<Job>,
    result: String,
    completed: Option<Snapshot>,
    auto_blocked: Option<Snapshot>,
}

impl Workflow {
    pub(crate) fn change(&mut self, snapshot: Option<Snapshot>) -> bool {
        if self.input == snapshot {
            return false;
        }
        self.cancel_countdown();
        self.stop();
        self.input = snapshot;
        self.auto_blocked = None;
        true
    }

    pub(crate) fn can_start(&self) -> bool {
        self.active.is_none() && self.input.is_some() && self.input != self.completed
    }

    pub(crate) fn arm(
        &mut self,
        now: Instant,
        quiet: Duration,
        countdown: Duration,
    ) -> Option<Countdown> {
        if !self.can_start() || self.input == self.auto_blocked {
            return None;
        }
        let starts = now + quiet;
        let countdown = Countdown {
            id: self.next_id(),
            starts,
            ends: starts + countdown,
        };
        self.countdown = Some(countdown);
        Some(countdown)
    }

    pub(crate) fn cancel_countdown(&mut self) {
        self.countdown = None;
    }

    pub(crate) fn due(&self, id: u64, now: Instant) -> bool {
        self.countdown
            .is_some_and(|countdown| countdown.id == id && now >= countdown.ends)
    }

    pub(crate) fn start(&mut self) -> Option<(u64, CancellationToken)> {
        if !self.can_start() {
            return None;
        }
        self.cancel_countdown();
        let id = self.next_id();
        let cancellation = CancellationToken::new();
        self.active = Some(Job {
            id,
            snapshot: self.input.clone().expect("start requires input"),
            cancellation: cancellation.clone(),
            received_text: false,
        });
        Some((id, cancellation))
    }

    pub(crate) fn active_id(&self) -> Option<u64> {
        self.active.as_ref().map(|job| job.id)
    }

    pub(crate) fn append(&mut self, id: u64, text: &str) -> bool {
        let Some(job) = self.active.as_mut().filter(|job| job.id == id) else {
            return false;
        };
        if text.is_empty() {
            return false;
        }
        if !job.received_text {
            self.result.clear();
            self.completed = None;
            job.received_text = true;
        }
        self.result.push_str(text);
        true
    }

    pub(crate) fn finish(&mut self, id: u64, completed: bool) -> bool {
        if self.active_id() != Some(id) {
            return false;
        }
        let job = self.active.take().expect("matched an active request");
        if completed && job.received_text {
            self.completed = Some(job.snapshot);
            self.auto_blocked = None;
        } else {
            self.auto_blocked = Some(job.snapshot);
        }
        true
    }

    pub(crate) fn stop(&mut self) -> bool {
        let Some(job) = self.active.take() else {
            return false;
        };
        job.cancellation.cancel();
        self.auto_blocked = Some(job.snapshot);
        true
    }

    pub(crate) fn clear(&mut self) {
        self.change(None);
        self.result.clear();
        self.completed = None;
    }

    pub(crate) fn result(&self) -> &str {
        &self.result
    }

    pub(crate) fn streaming(&self) -> bool {
        self.active.as_ref().is_some_and(|job| job.received_text)
    }

    pub(crate) fn can_copy(&self) -> bool {
        !self.result.trim().is_empty() && !self.streaming()
    }

    fn next_id(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(source: &str) -> Snapshot {
        Snapshot {
            source: source.into(),
            provider: "selected".into(),
            model: "test/model.1".into(),
            target: "English".into(),
            addition: String::new(),
            endpoint: "http://127.0.0.1/v1".into(),
            protocol: Protocol::ChatCompletions,
            optimization: None,
            template: String::new(),
        }
    }

    fn arm(flow: &mut Workflow, now: Instant) -> Countdown {
        flow.arm(now, Duration::from_secs(2), Duration::from_secs(5))
            .unwrap()
    }

    #[test]
    fn one_request_claims_the_deadline_and_manual_submission() {
        let mut flow = Workflow::default();
        let now = Instant::now();
        flow.change(Some(snapshot("原文")));
        let timer = arm(&mut flow, now);
        assert!(timer.remaining_fraction(now).is_none());
        assert_eq!(timer.remaining_fraction(timer.starts), Some(1.));
        assert!(!flow.due(timer.id, timer.starts));
        assert!(flow.due(timer.id, timer.ends));
        let (id, _) = flow.start().unwrap();
        assert!(!flow.due(timer.id, timer.ends));
        assert!(flow.start().is_none());
        assert!(flow.append(id, "译文"));
        assert!(!flow.can_copy());
        assert!(flow.finish(id, true));
        assert!(flow.can_copy());
        assert!(!flow.can_start());
    }

    #[test]
    fn cancelled_timers_and_late_fragments_cannot_change_newer_state() {
        let mut flow = Workflow::default();
        let now = Instant::now();
        flow.change(Some(snapshot("first")));
        let first = arm(&mut flow, now);
        flow.cancel_countdown();
        assert!(!flow.due(first.id, first.ends));
        let next = arm(&mut flow, now);
        assert!(!flow.due(first.id, next.ends));
        let (job, token) = flow.start().unwrap();
        assert!(flow.append(job, "first partial"));
        assert!(flow.stop());
        assert!(token.is_cancelled());
        assert!(flow.can_copy());
        assert!(
            flow.arm(now, Duration::from_secs(2), Duration::from_secs(5))
                .is_none()
        );
        assert!(flow.change(Some(snapshot("second"))));
        let (new_job, _) = flow.start().unwrap();
        assert_eq!(flow.result(), "first partial");
        assert!(!flow.append(job, "obsolete"));
        assert!(!flow.finish(job, true));
        assert!(flow.append(new_job, "second partial"));
        assert_eq!(flow.result(), "second partial");
        flow.clear();
        assert!(!flow.append(new_job, "obsolete"));
        assert!(!flow.can_copy());
    }

    #[test]
    fn stale_complete_result_can_be_copied_until_the_new_stream_replaces_it() {
        let mut flow = Workflow::default();
        flow.change(Some(snapshot("first")));
        let (job, _) = flow.start().unwrap();
        flow.append(job, "first result");
        flow.finish(job, true);
        flow.change(Some(snapshot("second")));
        let (job, _) = flow.start().unwrap();
        assert!(flow.can_copy());
        assert_eq!(flow.result(), "first result");
        flow.append(job, "second result");
        assert!(!flow.can_copy());
        flow.finish(job, false);
        assert!(flow.can_copy());
        assert!(flow.can_start());
    }
}
