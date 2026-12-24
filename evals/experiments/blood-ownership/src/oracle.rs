//! The model as an oracle: one statement is one operation of `ownership.ideal`.
use crate::{crate_dir, read};
use idealis_semantics::reference::{Data, Machine, Next, Snapshot};
use idealis_syntax::Model;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What the model says about a whole program, over both values of the branch
/// condition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// The rule that refused the program.
    pub refused: Option<String>,
    /// The program is accepted, and some path does something dangerous.
    pub hazard: bool,
}

type Relations = Vec<(String, Vec<Vec<Data>>)>;

struct State {
    snapshot: Snapshot,
    stopped: bool,
    refused: Option<String>,
    hazard: bool,
    /// The checker's side, which the branch condition must not change.
    checker: Relations,
    /// The successors asked for so far, by statement.
    next: BTreeMap<usize, usize>,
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
    ids: BTreeMap<Snapshot, usize>,
}

pub struct Oracle {
    machine: Machine<'static>,
    statements: Vec<Statement>,
    index: BTreeMap<String, usize>,
    paths: Vec<Path>,
}

const FINISH: &str = "finish";
const CHECKER: [&str; 5] = ["origins", "stale", "moved", "wholeMoved", "refused"];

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
                    if step.next.is_some() {
                        oracle.statements.push(Statement {
                            label: label(&step.action, &step.args),
                            action: step.action,
                            args: step.args,
                        });
                    }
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

    /// Every statement except the end of the function.
    pub fn alphabet(&self) -> Vec<String> {
        let all = self.statements.iter().map(|s| s.label.clone());
        all.filter(|label| label != FINISH).collect()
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
        path.ids.insert(snapshot.clone(), id);
        path.states.push(State {
            snapshot,
            stopped: refused.is_some() || done,
            // A refused program never runs.
            hazard: hazard && refused.is_none(),
            refused,
            checker: CHECKER
                .iter()
                .map(|name| (name.to_string(), relation(&data, name).to_vec()))
                .collect(),
            next: BTreeMap::new(),
        });
        id
    }

    fn step(&self, path: &mut Path, state: usize, statement: usize) -> Result<usize, String> {
        if path.states[state].stopped {
            return Ok(state);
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
            Some(Some(Next::State(after))) => self.state(path, after),
            other => return Err(format!("{label}: {other:?}")),
        };
        path.states[state].next.insert(statement, next);
        Ok(next)
    }

    /// The verdict of a program, its end included.
    pub fn judge(&mut self, program: &[String]) -> Result<Verdict, String> {
        let mut statements = Vec::with_capacity(program.len() + 1);
        for statement in program.iter().map(String::as_str).chain([FINISH]) {
            let known = self.index.get(statement);
            statements.push(*known.ok_or(format!("unknown statement `{statement}`"))?);
        }
        let mut paths = std::mem::take(&mut self.paths);
        let verdicts = paths
            .iter_mut()
            .map(|path| {
                let mut state = path.initial;
                for &statement in &statements {
                    state = self.step(path, state, statement)?;
                }
                let end = &path.states[state];
                Ok((end.refused.clone(), end.hazard))
            })
            .collect::<Result<Vec<_>, String>>();
        self.paths = paths;
        let verdicts = verdicts?;
        // The checker does not know the condition.
        if verdicts[0].0 != verdicts[1].0 {
            return Err(format!(
                "{program:?}: the branch condition changed {verdicts:?}"
            ));
        }
        let hazard = verdicts.iter().any(|(_, hazard)| *hazard);
        let refused = verdicts.into_iter().find_map(|(refused, _)| refused);
        Ok(Verdict { refused, hazard })
    }

    /// A shortest program to each state of the checker's side that is still
    /// running, in the order of discovery.
    pub fn state_cover(&mut self) -> Result<Vec<Vec<String>>, String> {
        let mut paths = std::mem::take(&mut self.paths);
        let path = &mut paths[0];
        let mut seen = BTreeSet::from([path.states[path.initial].checker.clone()]);
        let mut programs = vec![Vec::new()];
        let mut queue = VecDeque::from([(path.initial, Vec::<usize>::new())]);
        while let Some((state, program)) = queue.pop_front() {
            for statement in 0..self.statements.len() {
                if self.statements[statement].label == FINISH {
                    continue;
                }
                let next = self.step(path, state, statement)?;
                let end = &path.states[next];
                if end.stopped {
                    continue;
                }
                let mut longer = program.clone();
                longer.push(statement);
                if seen.insert(end.checker.clone()) {
                    let names = longer.iter().map(|s| self.statements[*s].label.clone());
                    programs.push(names.collect());
                    queue.push_back((next, longer));
                }
            }
        }
        self.paths = paths;
        Ok(programs)
    }

    /// Visits every reachable state. Returns how many there are and how many
    /// of them are dangerous without a refusal.
    pub fn reachable(&mut self) -> Result<(usize, usize), String> {
        let mut paths = std::mem::take(&mut self.paths);
        let mut hazards = 0;
        for path in &mut paths {
            // The successors of a state are numbered after it is.
            let mut state = 0;
            while state < path.states.len() {
                hazards += usize::from(path.states[state].hazard);
                for statement in 0..self.statements.len() {
                    self.step(path, state, statement)?;
                }
                state += 1;
            }
        }
        self.paths = paths;
        Ok((self.states(), hazards))
    }

    /// Distinct states met so far, both values of the condition together.
    pub fn states(&self) -> usize {
        self.paths.iter().map(|path| path.states.len()).sum()
    }
}
