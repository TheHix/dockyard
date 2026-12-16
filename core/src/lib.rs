use std::collections::VecDeque;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Name(String);
impl Name {
    pub fn parse(raw: &str) -> Result<Self, Problem> {
        if matches!(raw, "" | "." | "..")
            || raw.contains(['/', '\\', ':'])
            || raw.chars().any(char::is_control)
            || raw.starts_with(".dockyard-")
        {
            return Err(Problem::Name);
        }
        Ok(Self(raw.into()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Id(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    Name,
    Full,
    Duplicate,
    RetryBlocked,
    QueueOccupied,
    Io,
    Conflict,
    HostKey,
    Profile,
    Authentication,
    Journal,
    Unsupported,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Queued,
    Running,
    Skipped,
    Cancelled,
    Failed(Problem),
    Unconfirmed,
    Completed,
}
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn request(&self) {
        self.0.store(true, Ordering::Release)
    }
    pub fn requested(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
pub struct Job {
    id: Id,
    name: Name,
    state: State,
    cancel: Cancel,
}
impl Job {
    pub fn new(id: Id, name: Name) -> Self {
        Self {
            id,
            name,
            state: State::Queued,
            cancel: Cancel::default(),
        }
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn name(&self) -> &Name {
        &self.name
    }
    pub fn cancellation(&self) -> Cancel {
        self.cancel.clone()
    }
    pub fn run(
        &mut self,
        transfer: impl FnOnce(&Name, &Cancel) -> Outcome,
    ) -> Result<State, Problem> {
        if self.state != State::Queued {
            return Err(Problem::RetryBlocked);
        }
        self.state = State::Running;
        self.state = if self.cancel.requested() {
            State::Cancelled
        } else {
            match transfer(&self.name, &self.cancel) {
                Outcome::Published => State::Completed,
                Outcome::Exists => State::Skipped,
                Outcome::LostReply => State::Unconfirmed,
                Outcome::Cancelled => State::Cancelled,
                Outcome::Failed(e) => State::Failed(e),
            }
        };
        Ok(self.state)
    }
    pub fn retry(&mut self) -> Result<(), Problem> {
        if self.state == State::Failed(Problem::RetryBlocked)
            || !matches!(self.state, State::Failed(_) | State::Cancelled)
        {
            return Err(Problem::RetryBlocked);
        }
        self.state = State::Queued;
        self.cancel = Cancel::default();
        Ok(())
    }
}
pub enum Outcome {
    Published,
    Exists,
    LostReply,
    Cancelled,
    Failed(Problem),
}
#[derive(Default)]
pub struct Queue(VecDeque<Job>);
impl Queue {
    pub const LIMIT: usize = 64;
    pub fn push(&mut self, job: Job) -> Result<(), Problem> {
        if self.0.len() >= Self::LIMIT {
            return Err(Problem::Full);
        }
        if self.0.iter().any(|j| j.id == job.id) {
            return Err(Problem::Duplicate);
        }
        self.0.push_back(job);
        Ok(())
    }
    pub fn pop(&mut self) -> Option<Job> {
        self.0.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn job() -> Job {
        Job::new(Id(1), Name::parse("photo.jpg").unwrap())
    }
    #[test]
    fn lost_reply_blocks_retry() {
        let mut j = job();

        let state = j.run(|_, _| Outcome::LostReply);

        assert_eq!(state, Ok(State::Unconfirmed));
        assert_eq!(j.retry(), Err(Problem::RetryBlocked));
        assert_eq!(j.run(|_, _| panic!()), Err(Problem::RetryBlocked));
    }
    #[test]
    fn failure_preserves_identity_on_retry() {
        let mut j = job();
        j.run(|_, _| Outcome::Failed(Problem::Io)).unwrap();

        j.retry().unwrap();

        assert_eq!(j.id(), Id(1));
        assert_eq!(j.state(), State::Queued);
    }
    #[test]
    fn cancel_before_dispatch() {
        let mut j = job();
        j.cancellation().request();

        let state = j.run(|_, _| panic!());

        assert_eq!(state, Ok(State::Cancelled));
    }
    #[test]
    fn reject_paths() {
        let invalid = ["..", "a/b", "a\\b", "x\0", ""];

        let results = invalid.map(Name::parse);

        assert_eq!(results, [const { Err(Problem::Name) }; 5]);
    }
}
