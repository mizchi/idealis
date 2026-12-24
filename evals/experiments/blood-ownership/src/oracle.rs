//! The model as an oracle: one statement is one operation of `ownership.ideal`.
use crate::{crate_dir, read};
use idealis_semantics::reference::{Data, Machine, Next, Snapshot};
use idealis_syntax::Model;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// What the model says about a whole program, over both values of the branch
/// condition and every number of turns of its loops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// The rule that refused the program.
    pub refused: Option<String>,
    /// The program is accepted, and some path does something dangerous.
    pub hazard: bool,
    /// The most passes the checker made over the body of a loop.
    pub passes: usize,
}

type Relations = Vec<(String, Vec<Vec<Data>>)>;

struct State {
    snapshot: Arc<Snapshot>,
    stopped: bool,
    refused: Option<String>,
    hazard: bool,
    /// The successors asked for so far, by statement.
    next: BTreeMap<usize, Option<usize>>,
}

/// One operation with its arguments.
struct Statement {
    label: String,
    action: String,
    args: Vec<(String, Data)>,
}

/// The paths with one value of the branch condition.
struct Path {
    configuration: Snapshot,
    initial: usize,
    states: Vec<State>,
    ids: BTreeMap<Arc<Snapshot>, usize>,
}

pub struct Oracle {
    machine: Machine<'static>,
    statements: Vec<Statement>,
    index: BTreeMap<String, usize>,
    paths: Vec<Path>,
}

/// States kept for one value of the branch condition.
const KEPT_STATES: usize = 20_000;

/// Which real paths to follow besides the checker's own passes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Real {
    Every,
    One,
}

const FINISH: &str = "finish";
/// How a program writes `for i in 0..m {` and `}`.
pub const LOOP: &str = "loop";
pub const END: &str = "end";
const ENTER: [&str; 2] = ["enterLoop true", "enterLoop false"];
const NEXT: [&str; 2] = ["nextTurn true", "nextTurn false"];
const LEAVE: &str = "leaveLoop";
const CONTROL: [&str; 6] = [FINISH, ENTER[0], ENTER[1], NEXT[0], NEXT[1], LEAVE];
const CHECKER: [&str; 7] = [
    "origins",
    "stale",
    "moved",
    "wholeMoved",
    "lost",
    "keepMoved",
    "refused",
];

fn relation<'a>(data: &'a Relations, name: &str) -> &'a [Vec<Data>] {
    let found = data.iter().find(|(relation, _)| relation == name);
    found.map_or(&[], |(_, rows)| rows)
}

fn atom(data: &Data) -> String {
    match data {
        Data::Atom(name) => name.clone(),
        other => format!("{other:?}"),
    }
}

fn single(data: &Relations, name: &str) -> Option<String> {
    relation(data, name).first().map(|row| atom(&row[0]))
}

fn label(action: &str, args: &[(String, Data)]) -> String {
    let mut words = vec![action.to_string()];
    words.extend(args.iter().map(|(_, value)| atom(value)));
    words.join(" ")
}

impl Oracle {
    /// The model with one of its `config` blocks.
    pub fn new(config: &str) -> Result<Self, String> {
        let source = read(&crate_dir().join("ownership.ideal"))?;
        let model = idealis_syntax::parse(&source).map_err(|e| format!("ownership.ideal: {e}"))?;
        let model = model
            .configured(config)
            .ok_or(format!("no config {config}"))?;
        // One machine per configuration lives as long as the process.
        let model: &'static Model = Box::leak(Box::new(model));
        let machine = Machine::new(model)?;
        let mut oracle = Self {
            machine,
            statements: Vec::new(),
            index: BTreeMap::new(),
            paths: Vec::new(),
        };
        let configurations: Vec<_> = oracle.machine.configurations().collect();
        if configurations.len() != 2 {
            return Err(format!("{} values of `c`", configurations.len()));
        }
        for configuration in configurations {
            let initial = oracle.machine.initial(&configuration);
            let [first] = initial.as_slice() else {
                return Err(format!("{} initial states", initial.len()));
            };
            if oracle.statements.is_empty() {
                for step in oracle.machine.steps(&configuration, first) {
                    oracle.statements.push(Statement {
                        label: label(&step.action, &step.args),
                        action: step.action,
                        args: step.args,
                    });
                }
            }
            let mut path = Path {
                configuration,
                initial: 0,
                states: Vec::new(),
                ids: BTreeMap::new(),
            };
            path.initial = oracle.state(&mut path, first.clone());
            oracle.paths.push(path);
        }
        let named = oracle.statements.iter().map(|s| s.label.clone()).zip(0..);
        oracle.index = named.collect();
        Ok(oracle)
    }

    /// Every statement that can stand outside a loop.
    pub fn alphabet(&mut self) -> Result<Vec<String>, String> {
        self.with_paths(|oracle, paths| oracle.enabled(&mut paths[0], |path| path.initial))
    }

    /// Every statement that can stand in the body of a loop.
    pub fn body_alphabet(&mut self) -> Result<Vec<String>, String> {
        self.with_paths(|oracle, paths| {
            let path = &mut paths[0];
            let entered = oracle.step(path, path.initial, oracle.index[ENTER[0]])?;
            let entered = entered.ok_or("this configuration has no loops")?;
            oracle.enabled(path, |_| entered)
        })
    }

    fn with_paths<T>(
        &mut self,
        work: impl FnOnce(&Self, &mut Vec<Path>) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut paths = std::mem::take(&mut self.paths);
        let result = work(self, &mut paths);
        self.paths = paths;
        result
    }

    fn enabled(
        &self,
        path: &mut Path,
        state: impl Fn(&Path) -> usize,
    ) -> Result<Vec<String>, String> {
        let state = state(path);
        let mut enabled = Vec::new();
        for (id, statement) in self.statements.iter().enumerate() {
            let control = CONTROL.contains(&statement.label.as_str());
            if !control && self.step(path, state, id)?.is_some() {
                enabled.push(statement.label.clone());
            }
        }
        Ok(enabled)
    }

    fn state(&self, path: &mut Path, snapshot: Snapshot) -> usize {
        if let Some(&id) = path.ids.get(&snapshot) {
            return id;
        }
        let data = self.machine.state_data(&snapshot);
        let refused = single(&data, "refused");
        let hazard = single(&data, "hazard").is_some();
        let done = single(&data, "done").as_deref() == Some("true");
        let id = path.states.len();
        let snapshot = Arc::new(snapshot);
        path.ids.insert(snapshot.clone(), id);
        path.states.push(State {
            snapshot,
            stopped: refused.is_some() || done,
            // A refused program never runs.
            hazard: hazard && refused.is_none(),
            refused,
            next: BTreeMap::new(),
        });
        id
    }

    /// The checker's side of a state, which the real path must not change.
    fn checker(&self, state: &State) -> Relations {
        let mut data = self.machine.state_data(&state.snapshot);
        data.retain(|(name, _)| CHECKER.contains(&name.as_str()));
        data
    }

    /// Forgets the states met so far when there are too many to keep.
    fn trim(&self, path: &mut Path) {
        if path.states.len() > KEPT_STATES {
            let initial = path.states[path.initial].snapshot.clone();
            path.states.clear();
            path.ids.clear();
            path.initial = self.state(path, Arc::unwrap_or_clone(initial));
        }
    }

    /// The state after a statement, or `None` when the model does not allow it.
    fn step(
        &self,
        path: &mut Path,
        state: usize,
        statement: usize,
    ) -> Result<Option<usize>, String> {
        if path.states[state].stopped {
            return Ok(Some(state));
        }
        if let Some(&next) = path.states[state].next.get(&statement) {
            return Ok(next);
        }
        let Statement {
            label,
            action,
            args,
        } = &self.statements[statement];
        let given = |name: &str, value: Data| args.iter().any(|(n, v)| n == name && *v == value);
        let snapshot = &path.states[state].snapshot;
        let after = self
            .machine
            .match_step(&path.configuration, snapshot, action, given);
        if let Some(error) = self.machine.evaluation_error() {
            return Err(error);
        }
        let next = match after {
            Some(Some(Next::State(after))) => Some(self.state(path, after)),
            Some(None) => None,
            other => return Err(format!("{label}: {other:?}")),
        };
        path.states[state].next.insert(statement, next);
        Ok(next)
    }

    /// The states after a statement that the program has there.
    fn all(
        &self,
        path: &mut Path,
        states: &BTreeSet<usize>,
        statement: &str,
    ) -> Result<BTreeSet<usize>, String> {
        let known = self.index.get(statement);
        let id = *known.ok_or(format!("unknown statement `{statement}`"))?;
        states
            .iter()
            .map(|&state| {
                let next = self.step(path, state, id)?;
                next.ok_or(format!("`{statement}` is not allowed there"))
            })
            .collect()
    }

    /// Runs the body again and again, as the model asks, with every number of
    /// real turns. What the states join to, and when that is stable, is the
    /// model's to say. Returns the states after the loop and the passes made.
    fn repeat(
        &self,
        path: &mut Path,
        states: BTreeSet<usize>,
        body: &[String],
        real: Real,
    ) -> Result<(BTreeSet<usize>, usize), String> {
        let mut frontier = BTreeSet::new();
        // The last choice of `ENTER` and of `NEXT` leaves the loop at once.
        let skip = if real == Real::Every { 0 } else { 1 };
        for enter in &ENTER[skip..] {
            frontier.extend(self.all(path, &states, enter)?);
        }
        let (mut seen, mut left) = (BTreeSet::new(), BTreeSet::new());
        let mut passes = 0;
        while !frontier.is_empty() {
            passes += 1;
            let mut ends = frontier;
            for statement in body {
                ends = self.all(path, &ends, statement)?;
            }
            frontier = BTreeSet::new();
            for end in ends {
                if path.states[end].stopped {
                    left.insert(end);
                    continue;
                }
                for next in &NEXT[skip..] {
                    let Some(head) = self.step(path, end, self.index[*next])? else {
                        continue;
                    };
                    left.extend(self.step(path, head, self.index[LEAVE])?);
                    if seen.insert(head) {
                        frontier.insert(head);
                    }
                }
            }
        }
        Ok((left, passes))
    }

    fn run(
        &self,
        path: &mut Path,
        program: &[String],
        real: Real,
    ) -> Result<(BTreeSet<usize>, usize), String> {
        // The rendering repeats every loop `m` times, and `repeat` chooses the
        // turns of one loop alone: two could take turns that no `m` gives.
        if program.iter().filter(|s| *s == LOOP).count() > 1 {
            return Err(format!("{program:?}: more than one loop"));
        }
        let mut states = BTreeSet::from([path.initial]);
        let mut passes = 0;
        let mut rest = program;
        while let Some((statement, after)) = rest.split_first() {
            rest = after;
            if statement == LOOP {
                let end = rest.iter().position(|s| s == END);
                let end = end.ok_or("a loop without its end")?;
                let turns;
                (states, turns) = self.repeat(path, states, &rest[..end], real)?;
                passes = passes.max(turns);
                rest = &rest[end + 1..];
            } else if CONTROL.contains(&statement.as_str()) {
                return Err(format!("unknown statement `{statement}`"));
            } else {
                states = self.all(path, &states, statement)?;
            }
        }
        Ok((self.all(path, &states, FINISH)?, passes))
    }

    /// The verdict of a program, its end included.
    pub fn judge(&mut self, program: &[String]) -> Result<Verdict, String> {
        self.with_paths(|oracle, paths| {
            let mut verdicts = BTreeSet::new();
            let mut passes = 0;
            for path in paths {
                oracle.trim(path);
                let (ends, turns) = oracle.run(path, program, Real::Every)?;
                passes = passes.max(turns);
                for end in ends {
                    let end = &path.states[end];
                    verdicts.insert((end.refused.clone(), end.hazard));
                }
            }
            let hazard = verdicts.iter().any(|(_, hazard)| *hazard);
            let refused: BTreeSet<_> = verdicts.into_iter().map(|(refused, _)| refused).collect();
            // The checker knows neither the condition nor the number of turns.
            let [refused] = Vec::from_iter(refused).try_into().map_err(|all| {
                format!("{program:?}: the real path changed the checker's answer: {all:?}")
            })?;
            Ok(Verdict {
                refused,
                hazard,
                passes,
            })
        })
    }

    /// Only whether the checker refuses a program, along one real path. The
    /// real path must not matter, as [`Oracle::judge`] checks.
    pub fn refusal(&mut self, program: &[String]) -> Result<Option<String>, String> {
        self.with_paths(|oracle, paths| {
            let path = &mut paths[0];
            oracle.trim(path);
            let (ends, _) = oracle.run(path, program, Real::One)?;
            let refused = ends.iter().map(|end| path.states[*end].refused.clone());
            match Vec::from_iter(refused.collect::<BTreeSet<_>>()).as_slice() {
                [refused] => Ok(refused.clone()),
                all => Err(format!("{program:?}: {all:?}")),
            }
        })
    }

    /// A shortest program without loops to each state of the checker's side
    /// that is still running after at most `length` statements, in the order
    /// of discovery.
    pub fn state_cover(&mut self, length: usize) -> Result<Vec<Vec<String>>, String> {
        let alphabet = self.alphabet()?;
        self.with_paths(|oracle, paths| {
            let path = &mut paths[0];
            let mut seen = BTreeSet::from([oracle.checker(&path.states[path.initial])]);
            let mut programs = vec![Vec::new()];
            let mut queue = VecDeque::from([(path.initial, Vec::<String>::new())]);
            while let Some((state, program)) = queue.pop_front() {
                if program.len() == length {
                    continue;
                }
                for statement in &alphabet {
                    let next = oracle.step(path, state, oracle.index[statement])?;
                    let next = next.ok_or(format!("`{statement}` is not allowed there"))?;
                    let end = &path.states[next];
                    if !end.stopped && seen.insert(oracle.checker(end)) {
                        let mut longer = program.clone();
                        longer.push(statement.clone());
                        programs.push(longer.clone());
                        queue.push_back((next, longer));
                    }
                }
            }
            Ok(programs)
        })
    }

    /// Visits every reachable state. Returns how many there are and how many
    /// of them are dangerous without a refusal.
    pub fn reachable(&mut self) -> Result<(usize, usize), String> {
        self.with_paths(|oracle, paths| {
            let (mut states, mut hazards) = (0, 0);
            for path in paths {
                // The successors of a state are numbered after it is.
                let mut state = 0;
                while state < path.states.len() {
                    hazards += usize::from(path.states[state].hazard);
                    for statement in 0..oracle.statements.len() {
                        oracle.step(path, state, statement)?;
                    }
                    state += 1;
                }
                states += state;
            }
            Ok((states, hazards))
        })
    }
}
