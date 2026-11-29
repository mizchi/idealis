import os
import sys

tree, mode = sys.argv[1], sys.argv[2]
MODES = ("observe", "copy-first", "partial-copy", "keys-uncounted", "temp-keys")
assert mode in MODES, mode
here = os.path.dirname(os.path.abspath(__file__))


def sub(path, old, new):
    path = os.path.join(tree, path)
    text = open(path).read()
    assert text.count(old) == 1, (path, old[:70], text.count(old))
    open(path, "w").write(text.replace(old, new))


lazy = "crates/rtlc/src/safety_lazy.rs"

open(os.path.join(tree, "crates/rtlc/src/memo_copy.rs"), "w").write(
    """use std::cell::{Cell, RefCell};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct Call {
    pub candidate_nodes: usize,
    pub copied_nodes: usize,
    pub allocations: usize,
    pub allocated_bytes: usize,
    pub kept: bool,
}

thread_local! {
    static COPIED: Cell<usize> = const { Cell::new(0) };
    static BEFORE: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
}

static METER: OnceLock<fn() -> (usize, usize)> = OnceLock::new();

pub fn install(meter: fn() -> (usize, usize)) {
    let _ = METER.set(meter);
}

fn allocations() -> (usize, usize) {
    METER.get().map_or((0, 0), |meter| meter())
}

pub fn reset() {
    COPIED.set(0);
    CALLS.with(|calls| calls.borrow_mut().clear());
}

pub fn calls() -> Vec<Call> {
    CALLS.with(|calls| calls.borrow().clone())
}

pub(crate) fn copied(nodes: usize) {
    COPIED.set(COPIED.get() + nodes);
}

pub(crate) fn begin() {
    COPIED.set(0);
    BEFORE.set(allocations());
}

pub(crate) fn finish(candidate_nodes: usize, kept: bool) {
    let copied_nodes = COPIED.get();
    let (calls_before, bytes_before) = BEFORE.get();
    let (calls_after, bytes_after) = allocations();
    let call = Call {
        candidate_nodes,
        copied_nodes,
        allocations: calls_after - calls_before,
        allocated_bytes: bytes_after - bytes_before,
        kept,
    };
    CALLS.with(|calls| calls.borrow_mut().push(call));
}
"""
)
sub("crates/rtlc/src/lib.rs", "pub mod ir;\n", "pub mod ir;\npub mod memo_copy;\n")

sub(
    lazy,
    """            FunctionValue::Scalar(value) => Self::Scalar(*value),
            FunctionValue::Lazy(_) => return None,
            FunctionValue::Composite(entries) => Self::Composite(
                entries
                    .iter()
                    .map(|(key, value)| Some((*key, Self::from_function(value)?)))
                    .collect::<Option<_>>()?,
            ),""",
    """            FunctionValue::Scalar(value) => {
                crate::memo_copy::copied(1);
                Self::Scalar(*value)
            }
            FunctionValue::Lazy(_) => return None,
            FunctionValue::Composite(entries) => {
                crate::memo_copy::copied(1);
                Self::Composite(
                    entries
                        .iter()
                        .map(|(key, value)| {
                            crate::memo_copy::copied(1);
                            Some((*key, Self::from_function(value)?))
                        })
                        .collect::<Option<_>>()?,
                )
            }""",
)

sub(
    "crates/rtlc/src/safety_values.rs",
    """    fn intern(&mut self, cell: Cell)""",
    """    pub(crate) fn plan_nodes(&self, value: Scalar) -> usize {
        if !matches!(value, Scalar::Ref(_)) {
            return 1;
        }
        match self.cell(value) {
            Ok(Cell::Set(elements)) => {
                1 + elements.iter().map(|element| self.plan_nodes(*element)).sum::<usize>()
            }
            Ok(Cell::Function(function)) => {
                1 + function
                    .iter()
                    .map(|(key, element)| self.plan_nodes(key) + self.plan_nodes(element))
                    .sum::<usize>()
            }
            Ok(Cell::String(_) | Cell::ModelValue(_)) | Err(_) => 1,
        }
    }
    fn intern(&mut self, cell: Cell)""",
)

sub(
    lazy,
    """impl FunctionValue {
    fn fits_memo(""",
    """impl FunctionValue {
    fn plan_nodes(&self, arena: &Arena) -> usize {
        match self {
            Self::Scalar(value) => arena.plan_nodes(*value),
            Self::Lazy(_) => 1,
            Self::Composite(entries) => {
                1 + entries
                    .iter()
                    .map(|(key, value)| arena.plan_nodes(*key) + value.plan_nodes(arena))
                    .sum::<usize>()
            }
        }
    }

    fn fits_memo(""",
)

bodies = {
    "observe": """        self.fits_memo(arena, &mut { MEMO_NODE_LIMIT })
            .then(|| FlatFunction::from_function(self))
            .flatten()""",
    "copy-first": """        let copy = FlatFunction::from_function(self);
        self.fits_memo(arena, &mut { MEMO_NODE_LIMIT })
            .then_some(copy)
            .flatten()""",
    "keys-uncounted": None,
    "temp-keys": """        if self.fits_memo(arena, &mut { MEMO_NODE_LIMIT }) {
            FlatFunction::from_function(self)
        } else {
            if let Self::Composite(entries) = self {
                let keys: Vec<Scalar> = entries.iter().take(2).map(|(key, _)| *key).collect();
                std::hint::black_box(&keys);
            }
            None
        }""",
    "partial-copy": """        if self.fits_memo(arena, &mut { MEMO_NODE_LIMIT }) {
            FlatFunction::from_function(self)
        } else {
            if let Self::Composite(entries) = self {
                for (_, value) in entries.iter().take(2) {
                    let _ = FlatFunction::from_function(value);
                }
            }
            None
        }""",
}
body = bodies["observe" if mode == "keys-uncounted" else mode]
sub(
    lazy,
    """        self.fits_memo(arena, &mut { MEMO_NODE_LIMIT })
            .then(|| FlatFunction::from_function(self))
            .flatten()""",
    """        crate::memo_copy::begin();
        let stored = {
"""
    + body
    + """
        };
        crate::memo_copy::finish(self.plan_nodes(arena), stored.is_some());
        stored""",
)

if mode == "keys-uncounted":
    sub(
        lazy,
        """            Self::Composite(entries) => {
                let Some(left) = remaining.checked_sub(1) else {
                    return false;
                };
                *remaining = left;
                entries.iter().all(|(key, value)| {
                    arena.spend_value_nodes(*key, remaining) && value.fits_memo(arena, remaining)
                })
            }""",
        """            Self::Composite(entries) => {
                let Some(left) = remaining.checked_sub(1) else {
                    return false;
                };
                *remaining = left;
                entries.iter().all(|(_, value)| value.fits_memo(arena, remaining))
            }""",
    )
