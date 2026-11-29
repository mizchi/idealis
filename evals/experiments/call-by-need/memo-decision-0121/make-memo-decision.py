import os
import shutil
import sys

tree = sys.argv[1]
here = os.path.dirname(os.path.abspath(__file__))


def sub(path, old, new):
    path = os.path.join(tree, path)
    text = open(path).read()
    assert text.count(old) == 1, (path, old[:70], text.count(old))
    open(path, "w").write(text.replace(old, new))


rtlc = "crates/rtlc/src/"
lazy = rtlc + "safety_lazy.rs"
values = rtlc + "safety_values.rs"
expressions = rtlc + "safety_expressions.rs"

shutil.copy(os.path.join(here, "memo_decision.rs.txt"), os.path.join(tree, rtlc, "memo_decision.rs"))
sub(rtlc + "lib.rs", "pub mod ir;\n", "pub mod ir;\npub mod memo_decision;\n")

sub(
    values,
    """    fn intern(&mut self, cell: Cell)""",
    """    pub(crate) fn tree_nodes_within(&self, value: Scalar, budget: &mut usize) {
        let Some(left) = budget.checked_sub(1) else {
            return;
        };
        *budget = left;
        if !matches!(value, Scalar::Ref(_)) {
            return;
        }
        match self.cell(value) {
            Ok(Cell::Set(elements)) => {
                for element in elements {
                    self.tree_nodes_within(*element, budget);
                }
            }
            Ok(Cell::Function(function)) => {
                for (key, element) in function.iter() {
                    self.tree_nodes_within(key, budget);
                    self.tree_nodes_within(element, budget);
                }
            }
            Ok(Cell::String(_) | Cell::ModelValue(_)) | Err(_) => {}
        }
    }
    fn intern(&mut self, cell: Cell)""",
)
sub(
    values,
    """        self.links.push(self.index.insert(hash, index));
        self.cells.push(cell);
        self.extents.push(extent);
        Ok(Scalar::Ref(index))""",
    """        self.links.push(self.index.insert(hash, index));
        self.cells.push(cell);
        self.extents.push(extent);
        crate::memo_decision::registered(self.base.is_some());
        Ok(Scalar::Ref(index))""",
)
sub(
    values,
    """        for cell in delta.cells {
            let cell = match cell {""",
    """        let cells_before = self.cells.len();
        for cell in delta.cells {
            let cell = match cell {""",
)
sub(
    values,
    """            mapping.values.push(self.insert(cell, false)?);
        }
""",
    """            mapping.values.push(self.insert(cell, false)?);
        }
        crate::memo_decision::merged(self.cells.len() - cells_before);
""",
)

sub(
    expressions,
    """    fn remember(&self, arena: &Arena) -> Option<Scalar> {
        (arena.node_count(*self) <= MEMO_NODE_LIMIT).then_some(*self)
    }""",
    """    fn remember(&self, arena: &Arena) -> Option<Scalar> {
        let decision = (arena.node_count(*self) <= MEMO_NODE_LIMIT).then_some(*self);
        let mut budget = crate::memo_decision::WALK_LIMIT;
        arena.tree_nodes_within(*self, &mut budget);
        crate::memo_decision::decided(
            crate::memo_decision::Use::Value,
            crate::memo_decision::WALK_LIMIT - budget,
            true,
            decision.is_some(),
        );
        decision
    }""",
)

sub(
    lazy,
    """impl FunctionValue {
    fn fits_memo(""",
    """impl FunctionValue {
    fn tree_nodes_within(&self, arena: &Arena, budget: &mut usize, flat: &mut bool) {
        match self {
            Self::Scalar(value) => arena.tree_nodes_within(*value, budget),
            Self::Lazy(_) => {
                *flat = false;
                *budget = budget.saturating_sub(1);
            }
            Self::Composite(entries) => {
                *budget = budget.saturating_sub(1);
                for (key, value) in entries {
                    arena.tree_nodes_within(*key, budget);
                    value.tree_nodes_within(arena, budget, flat);
                }
            }
        }
    }

    fn fits_memo(""",
)
sub(
    lazy,
    """        self.fits_memo(arena, &mut { MEMO_NODE_LIMIT })
            .then(|| FlatFunction::from_function(self))
            .flatten()""",
    """        let decision = self
            .fits_memo(arena, &mut { MEMO_NODE_LIMIT })
            .then(|| FlatFunction::from_function(self))
            .flatten();
        let mut budget = crate::memo_decision::WALK_LIMIT;
        let mut flat = true;
        self.tree_nodes_within(arena, &mut budget, &mut flat);
        crate::memo_decision::decided(
            crate::memo_decision::Use::Function,
            crate::memo_decision::WALK_LIMIT - budget,
            flat,
            decision.is_some(),
        );
        decision""",
)

sub(
    "crates/idealis-core/src/lib.rs",
    """    pub fn handle(&mut self, command: Command) -> Message {""",
    """    pub fn dispatch_observed(&mut self, bytes: &[u8]) -> Vec<u8> {
        rtlc::memo_decision::reset();
        let message = self.dispatch(bytes);
        let report = rtlc::memo_decision::report();
        let mut output = serde_json::to_vec(&message).expect("serializable core message");
        assert_eq!(output.pop(), Some(b'}'));
        output.extend_from_slice(b",\\"probe\\":{\\"memoDecision\\":");
        output.extend_from_slice(&serde_json::to_vec(&report).expect("serializable report"));
        output.extend_from_slice(b"}}");
        output
    }
    pub fn handle(&mut self, command: Command) -> Message {""",
)
sub(
    "crates/idealis-core/src/main.rs",
    """        println!(
            "{}",
            serde_json::to_string(&engine.dispatch(line?.as_bytes()))?
        );""",
    """        println!(
            "{}",
            String::from_utf8_lossy(&engine.dispatch_observed(line?.as_bytes()))
        );""",
)
