use serde_json::Value;
use sosie_core::github::Instant;
use sosie_resolve::{
    resolve_any, resolve_url, Accept, Answer, AnySpec, Clock, Fetch, FetchError, Method, NoCache,
    Request, ResolveError, Response, Target, API,
};
use std::cell::{Cell, RefCell};
use std::fmt::Write;

pub const FAILURES: [&str; 5] = [
    "fetch-refused",
    "fetch-timeout",
    "response-too-large",
    "budget-exceeded",
    "fetch-failed",
];
const PENDING: &str = "replay-pending";

pub enum Input {
    Link(Target),
    Spec(AnySpec),
    Calls(u32),
}

pub enum Step {
    Need(Request),
    Done(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: String,
    pub message: String,
    pub wait_seconds: Option<u32>,
    pub remaining: Option<u32>,
    pub reset: Option<u32>,
}

fn saturated(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Refusal {
    fn plain(code: &str, message: impl Into<String>) -> Refusal {
        Refusal {
            code: code.to_string(),
            message: message.into(),
            wait_seconds: None,
            remaining: None,
            reset: None,
        }
    }

    pub fn of(error: &ResolveError, now_ms: u64) -> Refusal {
        let answer = match error {
            ResolveError::Answered { answer, .. } => Some(*answer),
            _ => None,
        };
        let wait = answer.and_then(Answer::wait_seconds);
        Refusal {
            wait_seconds: wait.map(saturated),
            remaining: match answer {
                Some(Answer::RateLimited { remaining, .. }) => Some(saturated(remaining)),
                _ => None,
            },
            reset: wait.map(|w| saturated((now_ms / 1000).saturating_add(w))),
            ..Refusal::plain(error.code(), error.to_string())
        }
    }

    pub fn fields_json(&self) -> String {
        let mut out = format!("{{\"code\":{}", Value::from(self.code.as_str()));
        for (name, value) in [
            ("waitSeconds", self.wait_seconds),
            ("remaining", self.remaining),
            ("reset", self.reset),
        ] {
            if let Some(v) = value {
                let _ = write!(out, ",\"{name}\":{v}");
            }
        }
        out.push('}');
        out
    }
}

struct Served {
    result: Result<Response, FetchError>,
    ms: u64,
}

pub struct Replay {
    input: Input,
    now_ms: u64,
    needs: Vec<Request>,
    served: Vec<Served>,
}

struct Tape<'a> {
    needs: &'a [Request],
    served: &'a [Served],
    now: Instant,
    next: Cell<usize>,
    pending: RefCell<Option<Request>>,
    diverged: RefCell<Option<Refusal>>,
}

impl Fetch for Tape<'_> {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        let stop = || {
            Err(FetchError {
                code: PENDING,
                reason: String::new(),
            })
        };
        if self.pending.borrow().is_some() || self.diverged.borrow().is_some() {
            return stop();
        }
        let i = self.next.get();
        match (self.needs.get(i), self.served.get(i)) {
            (Some(need), Some(served)) if need == request => {
                self.next.set(i + 1);
                served.result.clone()
            }
            (Some(need), _) => {
                *self.diverged.borrow_mut() = Some(Refusal::plain(
                    "replay-diverged",
                    format!("request {} was {need:?} and is now {request:?}", i + 1),
                ));
                stop()
            }
            (None, _) => {
                *self.pending.borrow_mut() = Some(request.clone());
                stop()
            }
        }
    }
}

impl Clock for Tape<'_> {
    fn now(&self) -> Instant {
        self.now
    }

    fn millis(&self) -> u64 {
        self.next
            .get()
            .checked_sub(1)
            .map_or(0, |last| self.served[last].ms)
    }
}

fn calls(count: u32, fetch: &dyn Fetch) -> Result<String, ResolveError> {
    let mut bytes = 0;
    for i in 1..=count {
        let url = format!("{API}/sosie-replay/{i}");
        let response = fetch
            .fetch(&Request {
                method: Method::Get,
                url: url.clone(),
                body: None,
                accept: Accept::Json,
            })
            .map_err(ResolveError::Fetch)?;
        serde_json::from_slice::<Value>(&response.body).map_err(|e| ResolveError::Answer {
            url,
            reason: e.to_string(),
        })?;
        bytes += response.body.len();
    }
    Ok(format!("{{\"calls\":{count},\"bytes\":{bytes}}}"))
}

impl Replay {
    pub fn new(input: Input, now_ms: u64) -> Replay {
        Replay {
            input,
            now_ms,
            needs: Vec::new(),
            served: Vec::new(),
        }
    }

    pub fn link(url: &str, now_ms: u64) -> Result<Replay, Refusal> {
        Target::parse(url)
            .map(|target| Replay::new(Input::Link(target), now_ms))
            .map_err(|e| Refusal::of(&e, now_ms))
    }

    pub fn spec(bytes: &[u8], now_ms: u64) -> Result<Replay, Refusal> {
        AnySpec::parse(bytes)
            .map(|spec| Replay::new(Input::Spec(spec), now_ms))
            .map_err(|e| Refusal::of(&e, now_ms))
    }

    pub fn budget(&self) -> Option<u32> {
        match &self.input {
            Input::Link(target) => Some(target.item.budget()),
            Input::Spec(_) | Input::Calls(_) => None,
        }
    }

    pub fn step(&mut self) -> Result<Step, Refusal> {
        if self.needs.len() > self.served.len() {
            return Ok(Step::Need(self.needs[self.served.len()].clone()));
        }
        let tape = Tape {
            needs: &self.needs,
            served: &self.served,
            now: Instant::from_unix_ms(i64::try_from(self.now_ms).unwrap_or(i64::MAX)),
            next: Cell::new(0),
            pending: RefCell::new(None),
            diverged: RefCell::new(None),
        };
        let result = match &self.input {
            Input::Link(target) => resolve_url(target, &tape, &NoCache, &tape).map(|r| r.to_json()),
            Input::Spec(spec) => resolve_any(spec, &tape, &NoCache, &tape).map(|r| r.to_json()),
            Input::Calls(count) => calls(*count, &tape),
        };
        if let Some(diverged) = tape.diverged.take() {
            return Err(diverged);
        }
        if let Some(request) = tape.pending.take() {
            self.needs.push(request.clone());
            return Ok(Step::Need(request));
        }
        if tape.next.get() != self.served.len() {
            return Err(Refusal::plain(
                "replay-diverged",
                format!(
                    "the resolver read {} of {} answers",
                    tape.next.get(),
                    self.served.len()
                ),
            ));
        }
        result
            .map(Step::Done)
            .map_err(|e| Refusal::of(&e, self.now_ms))
    }

    fn serve(&mut self, result: Result<Response, FetchError>, ms: u64) -> Result<(), Refusal> {
        if self.needs.len() == self.served.len() {
            return Err(Refusal::plain(
                "replay-order",
                "an answer arrived while no request was open",
            ));
        }
        self.served.push(Served { result, ms });
        Ok(())
    }

    pub fn answer(&mut self, response: Response, ms: u64) -> Result<(), Refusal> {
        self.serve(Ok(response), ms)
    }

    pub fn fail(&mut self, code: &str, reason: String, ms: u64) -> Result<(), Refusal> {
        let code = FAILURES
            .iter()
            .find(|&&c| c == code)
            .copied()
            .unwrap_or("fetch-failed");
        self.serve(Err(FetchError { code, reason }), ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sosie_resolve::Rate;

    #[test]
    fn a_rerun_that_asks_for_another_request_than_before_is_refused() {
        let mut replay = Replay::link("https://github.com/o/r/issues/1", 0).unwrap();
        assert!(matches!(replay.step(), Ok(Step::Need(_))));
        replay.needs[0].url.push_str("?changed");
        replay
            .answer(
                Response {
                    status: 200,
                    body: b"{}".to_vec(),
                    rate: Rate::default(),
                },
                0,
            )
            .unwrap();
        assert_eq!(replay.step().err().unwrap().code, "replay-diverged");
    }
}
