import os, sys

EXPR = "crates/rtlc/src/safety_expressions.rs"
LAZY = "crates/rtlc/src/safety_lazy.rs"
TEMP = "crates/rtlc/src/temporal.rs"
VALUES = "crates/rtlc/src/safety_values.rs"
FUNCTIONS = "crates/rtlc/src/safety_functions.rs"

SATURATION_ASSERT = "const _: () = assert!(NODE_COUNT_SATURATION > MEMO_NODE_LIMIT);\n"
EXTENT_OPEN = "        let mut nodes = 1 + usize::from(self.domain.extent.nodes) + self.len();\n"
EXTENT_ADD = "                nodes = nodes.saturating_add(usize::from(extent.nodes) - 1);\n"

CALL_FRAME_NEW = """    pub(crate) fn new(
        arguments: &[Expression],
        captures: &[Expression],
        context: EvalContext<'_>,
    ) -> Self {
        if arguments.is_empty() && captures.is_empty() {
            return Self(None);
        }
        let parent = context.frame.cloned();
        Self(Some(Rc::new(FrameBindings {
            arguments: arguments
                .iter()
                .map(|value| Argument::new(value, context, parent.clone()))
                .collect(),
            captures: captures
                .iter()
                .map(|value| Argument::new(value, context, parent.clone()))
                .collect(),
        })))
    }
"""

CALL_FRAME_NEW_RESOLVING = """    pub(crate) fn new(
        arguments: &[Expression],
        captures: &[Expression],
        context: EvalContext<'_>,
    ) -> Result<Self, CoreError> {
        if arguments.is_empty() && captures.is_empty() {
            return Ok(Self(None));
        }
        let parent = context.frame.cloned();
        let bindings = FrameBindings {
            arguments: arguments
                .iter()
                .map(|value| Argument::new(value, context, parent.clone()))
                .collect(),
            captures: captures
                .iter()
                .map(|value| Argument::new(value, context, parent.clone()))
                .collect(),
        };
        for argument in bindings.arguments.iter().chain(&bindings.captures) {
            let Resolution::Forwarding(first) = &argument.resolution else {
                continue;
            };
            let mut reference = *first;
            let mut frame = argument.frame.as_ref();
            loop {
                let origin = frame
                    .ok_or_else(|| CoreError::protocol("Missing lexical call frame"))?
                    .binding(reference)?;
                match &origin.resolution {
                    Resolution::Forwarding(next) => {
                        reference = *next;
                        frame = origin.frame.as_ref();
                    }
                    Resolution::Origin(_) => break,
                }
            }
        }
        Ok(Self(Some(Rc::new(bindings))))
    }
"""


def table():
    return {
        "F-prime": [
            (EXPR, ".filter(|_| inner.reuse && !inner.prime)", ".filter(|_| inner.reuse)"),
        ],
        "F-enabled": [
            (EXPR, "                            reuse: false,\n                        },\n                        &mut next,", "                            reuse: true,\n                        },\n                        &mut next,"),
            (EXPR, "                                    reuse: false,\n                                    ..EvalContext::new(&current, next)", "                                    reuse: true,\n                                    ..EvalContext::new(&current, next)"),
        ],
        "F-enabled-read": [
            (EXPR, "                    arena.reads_next = true;\n                    ctx.next", "                    ctx.next"),
        ],
        "F-next": [(EXPR, "arena.reads_next |= *next || ctx.prime;", "arena.reads_next |= false;")],
        "F-flag-restore": [(EXPR, "arena.reads_next = outer || read;", "arena.reads_next = outer;")],
        "F-forward-skip": [
            (EXPR, "        arena.consume(1)?;\n        let inner = EvalContext {", "        let inner = EvalContext {"),
            (EXPR, "            Resolution::Origin(slots) => slots,\n        };\n        return match", "            Resolution::Origin(slots) => {\n                arena.consume(1)?;\n                slots\n            }\n        };\n        return match"),
        ],
        "F-cap": [
            (EXPR, "const MEMO_NODE_LIMIT: usize = 256;", "const MEMO_NODE_LIMIT: usize = 100_000;"),
            (EXPR, SATURATION_ASSERT, ""),
        ],
        "F-cap-257": [
            (EXPR, "const MEMO_NODE_LIMIT: usize = 256;", "const MEMO_NODE_LIMIT: usize = 257;"),
            (EXPR, SATURATION_ASSERT, ""),
        ],
        "F-cap-255": [(EXPR, "const MEMO_NODE_LIMIT: usize = 256;", "const MEMO_NODE_LIMIT: usize = 255;")],
        "F-saturate-256": [
            (VALUES, "pub(crate) const NODE_COUNT_SATURATION: usize = 257;", "pub(crate) const NODE_COUNT_SATURATION: usize = 256;"),
            (EXPR, SATURATION_ASSERT, ""),
        ],
        "F-composite-self": [(
            LAZY,
            "            Self::Composite(entries) => {\n                let Some(left) = remaining.checked_sub(1) else {\n                    return false;\n                };\n                *remaining = left;\n                entries.iter().all(",
            "            Self::Composite(entries) => {\n                entries.iter().all(",
        )],
        "F-stored-count": [
            (
                VALUES,
                "                Extent::saturating(1 + depth, nodes)\n            }\n            Cell::Function(values) => values.extent(|value| self.child_extent(&value)),\n",
                "                let _ = nodes;\n                Extent::saturating(1 + depth, 1)\n            }\n            Cell::Function(values) => {\n                let extent = values.extent(|value| self.child_extent(&value));\n                Extent::saturating(extent.depth, 1)\n            }\n",
            ),
        ],
        "F-ref-count": [(
            VALUES,
            "            Scalar::Ref(index) => Some(self.extent(*index)),\n",
            "            Scalar::Ref(index) => Some(Extent {\n                nodes: 1,\n                ..self.extent(*index)\n            }),\n",
        )],
        "F-value-children": [
            (FUNCTIONS, EXTENT_OPEN, EXTENT_OPEN.replace("let mut nodes", "let nodes")),
            (FUNCTIONS, EXTENT_ADD, ""),
        ],
        "F-domain-count": [(
            FUNCTIONS,
            EXTENT_OPEN,
            "        let mut nodes = 1 + self.len();\n",
        )],
        "F-key-len": [(
            VALUES,
            "        let mut nodes = keys.len();\n        for extent in keys.iter().filter_map(|key| self.child_extent(key)) {\n            depth = depth.max(extent.depth);\n            nodes = nodes.saturating_add(usize::from(extent.nodes) - 1);\n        }\n",
            "        let nodes = keys.len();\n        for extent in keys.iter().filter_map(|key| self.child_extent(key)) {\n            depth = depth.max(extent.depth);\n        }\n",
        )],
        "F-packed-values": [(
            FUNCTIONS,
            EXTENT_OPEN + "        if let Values::Scalars(values) = &self.values {\n",
            "        let mut nodes = 1 + usize::from(self.domain.extent.nodes);\n        if let Values::Scalars(values) = &self.values {\n            nodes += self.len();\n",
        )],
        "F-length-wrap": [
            (VALUES, "                let mut nodes = 1 + values.len();\n", "                let mut nodes = 1 + (values.len() as u16 as usize);\n"),
            (FUNCTIONS, EXTENT_OPEN, "        let mut nodes = 1 + usize::from(self.domain.extent.nodes) + (self.len() as u16 as usize);\n"),
        ],
        "F-leaf-count": [(
            LAZY,
            "            Self::Scalar(value) => arena.spend_value_nodes(*value, remaining),\n",
            "            Self::Scalar(_) => match remaining.checked_sub(1) {\n                Some(left) => {\n                    *remaining = left;\n                    true\n                }\n                None => false,\n            },\n",
        )],
        "F-resolve-at-creation": [
            (EXPR, CALL_FRAME_NEW, CALL_FRAME_NEW_RESOLVING),
            (EXPR, "                arena.consume(1)?;\n                let frame = CallFrame::new(arguments, captures, ctx);\n", "                arena.consume(1)?;\n                let frame = CallFrame::new(arguments, captures, ctx)?;\n"),
            (EXPR, "                    .ok_or_else(|| CoreError::protocol(\"Unknown safety definition\"))?;\n                let frame = CallFrame::new(arguments, captures, ctx);\n", "                    .ok_or_else(|| CoreError::protocol(\"Unknown safety definition\"))?;\n                let frame = CallFrame::new(arguments, captures, ctx)?;\n"),
            (EXPR, "                return Err(CoreError::protocol(\"Invalid safety call body kind\"));\n            };\n            let frame = CallFrame::new(arguments, captures, context);\n", "                return Err(CoreError::protocol(\"Invalid safety call body kind\"));\n            };\n            let frame = CallFrame::new(arguments, captures, context)?;\n"),
            (EXPR, "            arena.consume(1)?;\n            let frame = CallFrame::new(arguments, captures, context);\n", "            arena.consume(1)?;\n            let frame = CallFrame::new(arguments, captures, context)?;\n"),
            (TEMP, "                };\n                let frame = CallFrame::new(arguments, captures, context);\n", "                };\n                let frame = CallFrame::new(arguments, captures, context)?;\n"),
            (TEMP, "            } => {\n                let frame = CallFrame::new(arguments, captures, context);\n", "            } => {\n                let frame = CallFrame::new(arguments, captures, context)?;\n"),
        ],
        "F-temporal": [(TEMP, "reuse: false,", "reuse: true,")],
    }


EXCLUDED = {
    "F-flat": "the stored form cannot hold a lazy function",
    "F-flat-top": "the stored form cannot hold a lazy function",
    "F-key-locals": "the call record key does not exist",
    "F-key-old": "the call record key does not exist",
    "F-key-captures": "the call record key does not exist",
    "F-rekey-evaluating": "the call record key does not exist",
}


def edits(fault):
    return table().get(fault)


def names():
    return sorted(table())


def apply(tree, fault):
    plan = edits(fault)
    if fault in EXCLUDED:
        raise SystemExit(fault + " is excluded: " + EXCLUDED[fault])
    if plan is None:
        raise SystemExit("unknown fault " + fault)
    for path, old, new in plan:
        full = os.path.join(tree, path)
        text = open(full).read()
        assert text.count(old) == 1, (fault, path, old[:60], text.count(old))
        open(full, "w").write(text.replace(old, new))


if __name__ == "__main__":
    if sys.argv[1] == "--list":
        print("\n".join(names()))
    else:
        apply(sys.argv[1], sys.argv[2])
