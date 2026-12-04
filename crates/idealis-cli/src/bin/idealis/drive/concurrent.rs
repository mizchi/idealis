//! `idealis drive --concurrent`: the host asks the driver to run one action list per logical
//! process at the same time, reads back the invoke / return events it recorded, and checks the
//! history for linearizability with idealis-core's `check_concurrent`. See docs/stdio-driver.md.

use super::{Checker, Driver, Options};
use crate::Result;
use idealis_core::{
    ConcurrentHistory, ConcurrentResult, ConcurrentStatus, FiniteModel, HistoryEvent, Value,
};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const MAX_PROCESSES: usize = 64;

/// Actions of the model's reachable part, deduplicated by canonical JSON, in first-seen order.
/// Every reachable state must enable every one of them: the processes run without looking at the
/// state, so an action the model disables somewhere would make a correct SUT look wrong.
fn alphabet(model: &FiniteModel) -> Result<Vec<Value>> {
    let canonical = |v: &Value| -> Result<String> {
        let v = v
            .clone()
            .normalize()
            .map_err(|e| (2, format!("model action is not a portable value: {e}")))?;
        Ok(serde_json::to_string(&v).expect("serializable"))
    };
    let index: BTreeMap<&str, usize> = model
        .states
        .iter()
        .enumerate()
        .map(|(i, s)| (s.key.as_str(), i))
        .collect();
    let mut seen = BTreeSet::new();
    let mut queue: Vec<&str> = vec![];
    for initial in &model.initial {
        if seen.insert(initial.key.as_str()) {
            queue.push(&initial.key);
        }
    }
    let mut reachable = vec![];
    while let Some(key) = queue.pop() {
        let Some(&i) = index.get(key) else { continue };
        reachable.push(i);
        for edge in &model.states[i].transitions {
            if seen.insert(edge.target.as_str()) {
                queue.push(&edge.target);
            }
        }
    }
    reachable.sort_unstable();
    let mut actions: Vec<(String, Value)> = vec![];
    for &i in &reachable {
        for edge in &model.states[i].transitions {
            let key = canonical(&edge.action)?;
            if !actions.iter().any(|(k, _)| *k == key) {
                actions.push((key, edge.action.clone()));
            }
        }
    }
    if actions.is_empty() {
        return Err((
            2,
            "--concurrent needs a model with at least one reachable transition".into(),
        ));
    }
    for &i in &reachable {
        let state = &model.states[i];
        let enabled: BTreeSet<String> = state
            .transitions
            .iter()
            .map(|e| canonical(&e.action))
            .collect::<Result<_>>()?;
        if let Some((key, _)) = actions.iter().find(|(k, _)| !enabled.contains(k)) {
            return Err((
                2,
                format!(
                    "--concurrent needs every action enabled in every reachable state, but state {:?} does not enable {key}",
                    state.key
                ),
            ));
        }
    }
    Ok(actions.into_iter().map(|(_, v)| v).collect())
}

/// xorshift32 (13, 17, 5): a seeded, platform-independent action picker.
struct Rng(u32);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as usize) % n
    }
}

fn id(process: usize, index: usize) -> String {
    format!("p{process}.{index}")
}

/// One event as the driver reported it, before sorting.
struct Raw {
    process: usize,
    index: usize,
    at: i128,
    observation: Option<Value>,
}

fn field_usize(event: &Json, name: &str, n: usize) -> Result<usize> {
    let v = event.get(name).and_then(Json::as_u64).ok_or_else(|| {
        (
            2,
            format!("run event has no non-negative integer {name}: {event}"),
        )
    })?;
    usize::try_from(v)
        .ok()
        .filter(|v| *v < n)
        .ok_or_else(|| (2, format!("run event {name} is out of range: {event}")))
}

fn parse_at(event: &Json) -> Result<i128> {
    let text = event
        .get("at")
        .and_then(Json::as_str)
        .ok_or_else(|| (2, format!("run event has no string at: {event}")))?;
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err((2, format!("run event at is not a decimal integer: {event}")));
    }
    text.parse()
        .map_err(|_| (2, format!("run event at is out of range: {event}")))
}

/// Turns the driver's events into a `modelt.concurrent-history`. Events are ordered by `at`;
/// at equal `at` an invoke goes before a return, so that operations whose times tie are taken
/// as overlapping (the checker then allows either order). Every action must have exactly one
/// invoke and one return, no return before its invoke, and each process must run its actions
/// in order, one at a time.
fn history(
    model: &str,
    initial: Value,
    processes: &[Vec<Value>],
    reply: &Json,
) -> Result<ConcurrentHistory> {
    let events = reply
        .get("events")
        .and_then(Json::as_array)
        .ok_or_else(|| (2, "driver reply to run has no events array".to_string()))?;
    let mut invokes: BTreeMap<(usize, usize), i128> = BTreeMap::new();
    let mut returns: BTreeMap<(usize, usize), i128> = BTreeMap::new();
    let mut raw = vec![];
    for event in events {
        let process = field_usize(event, "process", processes.len())?;
        let index = field_usize(event, "index", processes[process].len())?;
        let at = parse_at(event)?;
        let kind = event.get("kind").and_then(Json::as_str);
        let (table, observation) = match kind {
            Some("invoke") => (&mut invokes, None),
            Some("return") => {
                let obs = event
                    .get("observation")
                    .cloned()
                    .ok_or_else(|| (2, format!("run return event has no observation: {event}")))?;
                let obs: Value = serde_json::from_value(obs).map_err(|e| {
                    (
                        2,
                        format!("run observation is not a portable value ({e}): {event}"),
                    )
                })?;
                (&mut returns, Some(obs))
            }
            _ => {
                return Err((
                    2,
                    format!("run event kind must be invoke or return: {event}"),
                ));
            }
        };
        if table.insert((process, index), at).is_some() {
            return Err((
                2,
                format!(
                    "run events have two {} events for process {process} index {index}",
                    kind.unwrap_or("?")
                ),
            ));
        }
        raw.push(Raw {
            process,
            index,
            at,
            observation,
        });
    }
    for (p, actions) in processes.iter().enumerate() {
        let mut previous_return = None;
        for i in 0..actions.len() {
            let (Some(&invoke), Some(&ret)) = (invokes.get(&(p, i)), returns.get(&(p, i))) else {
                return Err((
                    2,
                    format!("run events miss the invoke or return of process {p} index {i}"),
                ));
            };
            if ret < invoke {
                return Err((
                    2,
                    format!("run event for process {p} index {i} returns before it is invoked"),
                ));
            }
            if previous_return.is_some_and(|prev| invoke < prev) {
                return Err((
                    2,
                    format!(
                        "process {p} invokes index {i} before index {} returned",
                        i - 1
                    ),
                ));
            }
            previous_return = Some(ret);
        }
    }
    raw.sort_by_key(|e| (e.at, e.observation.is_some()));
    let events = raw
        .into_iter()
        .map(|e| match e.observation {
            None => HistoryEvent::Invoke {
                id: id(e.process, e.index),
                action: processes[e.process][e.index].clone(),
            },
            Some(observation) => HistoryEvent::Return {
                id: id(e.process, e.index),
                observation,
            },
        })
        .collect();
    Ok(ConcurrentHistory {
        format: "modelt.concurrent-history".into(),
        version: 1,
        model: model.into(),
        initial,
        events,
    })
}

fn status_name(status: &ConcurrentStatus) -> &'static str {
    match status {
        ConcurrentStatus::Linearizable => "linearizable",
        ConcurrentStatus::NotLinearizable => "not-linearizable",
        ConcurrentStatus::Inconclusive => "inconclusive",
        ConcurrentStatus::Empty => "empty",
    }
}

/// Runs one concurrent case: reset, run, end. Returns the recorded history.
fn run_case(
    checker: &mut Checker,
    model: &str,
    processes: &[Vec<Value>],
) -> Result<ConcurrentHistory> {
    let case = checker.next_case;
    checker.next_case += 1;
    let reply = checker
        .driver
        .request(json!({"op": "reset", "case": case}))?;
    let initial = Driver::observation(reply, "reset")?;
    let reply = checker
        .driver
        .request(json!({"op": "run", "case": case, "processes": processes}))?;
    let history = history(model, initial, processes, &reply)?;
    checker.driver.request(json!({"op": "end", "case": case}))?;
    Ok(history)
}

pub(super) fn run(checker: &mut Checker, model: &FiniteModel, o: &Options) -> Result<(u8, Json)> {
    let alphabet = alphabet(model)?;
    let mut rng = Rng(o.seed);
    let mut report = json!({
        "mode": "concurrent", "model": model.name, "seed": o.seed,
        "processes": o.processes, "length": o.length, "cases": 0,
    });
    for n in 0..o.cases {
        let processes: Vec<Vec<Value>> = (0..o.processes)
            .map(|_| {
                (0..o.length)
                    .map(|_| alphabet[rng.below(alphabet.len())].clone())
                    .collect()
            })
            .collect();
        let history = run_case(checker, &model.name, &processes)?;
        let result: ConcurrentResult = checker
            .model
            .check_concurrent(history.clone(), o.max_nodes)
            .map_err(|e| (2, format!("concurrent history check failed: {e}")))?;
        report["cases"] = json!(n + 1);
        let code = match result.status {
            ConcurrentStatus::Linearizable | ConcurrentStatus::Empty => continue,
            ConcurrentStatus::NotLinearizable => 1,
            ConcurrentStatus::Inconclusive => 2,
        };
        report["status"] = json!(status_name(&result.status));
        report["counterexample"] = json!({
            "case": n, "processes": processes, "history": history,
            "explored": result.explored,
        });
        return Ok((code, report));
    }
    report["status"] = json!("linearizable");
    Ok((0, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Value {
        Value::String(v.into())
    }

    fn event(process: usize, index: usize, kind: &str, at: &str) -> Json {
        let mut e = json!({"process": process, "index": index, "kind": kind, "at": at});
        if kind == "return" {
            e["observation"] = json!({"type": "string", "value": "ok"});
        }
        e
    }

    #[test]
    fn events_are_sorted_by_time_with_invokes_first_on_ties() {
        let processes = vec![vec![s("a")], vec![s("b")]];
        let reply = json!({"events": [
            event(0, 0, "return", "5"),
            event(1, 0, "return", "9"),
            event(1, 0, "invoke", "5"),
            event(0, 0, "invoke", "1"),
        ]});
        let h = history("m", Value::Null, &processes, &reply).unwrap();
        let order: Vec<String> = h
            .events
            .iter()
            .map(|e| match e {
                HistoryEvent::Invoke { id, .. } => format!("i:{id}"),
                HistoryEvent::Return { id, .. } => format!("r:{id}"),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(order, ["i:p0.0", "i:p1.0", "r:p0.0", "r:p1.0"]);
    }

    #[test]
    fn malformed_events_are_driver_failures() {
        let processes = vec![vec![s("a"), s("b")]];
        let cases = [
            json!({"events": [event(0, 0, "invoke", "1")]}),
            json!({"events": [event(0, 0, "invoke", "3"), event(0, 0, "return", "2"),
                              event(0, 1, "invoke", "4"), event(0, 1, "return", "5")]}),
            json!({"events": [event(0, 0, "invoke", "1"), event(0, 0, "return", "5"),
                              event(0, 1, "invoke", "4"), event(0, 1, "return", "6")]}),
            json!({"events": [event(0, 2, "invoke", "1")]}),
            json!({"events": [event(0, 0, "invoke", "1.5")]}),
            json!({"events": [event(0, 0, "start", "1")]}),
            json!({"events": [event(0, 0, "invoke", "1"), event(0, 0, "invoke", "1")]}),
            json!({}),
        ];
        for reply in cases {
            let e = history("m", Value::Null, &processes, &reply).unwrap_err();
            assert_eq!(e.0, 2, "{reply}: {}", e.1);
        }
    }

    #[test]
    fn negative_times_are_allowed() {
        let processes = vec![vec![s("a")]];
        let reply = json!({"events": [event(0, 0, "invoke", "-10"), event(0, 0, "return", "-3")]});
        assert!(history("m", Value::Null, &processes, &reply).is_ok());
    }
}
