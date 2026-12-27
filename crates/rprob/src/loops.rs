//! A fold computed one step after another (#460). Its body reads what the
//! step before gave, and the element it visits, as values of their own.
use crate::{
    compile::{Environment, Number, Term},
    sequences::{self, Item},
};

/// A value that the expression around another one has computed.
pub(crate) struct Frame<'a> {
    value: Item,
    around: Option<&'a Frame<'a>>,
}

impl<'a> Environment<'a> {
    /// The value computed `up` values before the last one.
    pub(crate) fn local(&self, up: usize) -> &'a Item {
        let mut frame = self.locals.expect("an expression around this one");
        for _ in 0..up {
            frame = frame.around.expect("an expression around this one");
        }
        &frame.value
    }

    fn frame(&self, value: Item) -> Frame<'a> {
        Frame {
            value,
            around: self.locals,
        }
    }
}

fn inside<'a>(env: Environment<'a>, frame: &'a Frame<'a>) -> Environment<'a> {
    Environment {
        locals: Some(frame),
        ..env
    }
}

pub(crate) struct Loop {
    pub(crate) init: Term,
    pub(crate) visits: Visits,
}

pub(crate) enum Visits {
    /// The integers between two ends. A step has its integer in place, and
    /// one step stands for all where the body does not read it.
    Integers {
        ends: Box<(Number, Number)>,
        first: i64,
        last: i64,
        steps: Vec<Term>,
    },
    /// The elements of a sequence, which the step reads after the
    /// accumulator.
    Items {
        layout: sequences::Encoding,
        /// Whether equal elements are visited once, as those of a set.
        once: bool,
        parts: Box<(sequences::Expression, Term)>,
    },
}

impl Loop {
    pub(crate) fn reads_state(&self) -> bool {
        self.init.reads_state()
            || match &self.visits {
                Visits::Integers { ends, steps, .. } => {
                    ends.0.reads_state()
                        || ends.1.reads_state()
                        || steps.iter().any(Term::reads_state)
                }
                Visits::Items { parts, .. } => parts.0.reads_state() || parts.1.reads_state(),
            }
    }

    pub(crate) fn evaluate(&self, env: Environment<'_>) -> Item {
        let mut held = self.init.evaluate_item(env);
        match &self.visits {
            Visits::Integers {
                ends,
                first,
                last,
                steps,
            } => {
                let low = ends.0.evaluate(env).max(*first);
                let high = ends.1.evaluate(env).min(*last);
                for integer in low..=high {
                    let step = match &steps[..] {
                        [every] => every,
                        each => &each[(integer - first) as usize],
                    };
                    let frame = env.frame(held);
                    held = step.evaluate_item(inside(env, &frame));
                }
            }
            Visits::Items {
                layout,
                once,
                parts,
            } => {
                let (sequence, step) = parts.as_ref();
                let items = sequence.evaluate(env, layout);
                for (position, item) in items.iter().enumerate() {
                    if *once && items[..position].contains(item) {
                        continue;
                    }
                    let item = item.clone();
                    let item = env.frame(item);
                    let env = inside(env, &item);
                    let frame = env.frame(held);
                    held = step.evaluate_item(inside(env, &frame));
                }
            }
        }
        held
    }
}
