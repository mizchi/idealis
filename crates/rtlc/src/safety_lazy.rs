use super::{
    CallFrame, EvalContext, LetUse, MEMO_NODE_LIMIT, Memo, Reusable, RowState, Slots, Values,
};
use crate::CoreError;
use crate::ir::{Expression, Scalar};
use crate::safety_values::Arena;
use std::cell::RefCell;
use std::sync::Arc;

struct Snapshot {
    current: Vec<Scalar>,
    next: Vec<Option<Scalar>>,
    locals: Vec<Scalar>,
    old: Option<Scalar>,
    prime: bool,
    frame: Option<CallFrame>,
    evaluation_depth: u16,
    forwarded: u16,
    recursive: bool,
    reuse: bool,
}

impl Snapshot {
    fn new(context: EvalContext<'_>) -> Self {
        Self {
            current: context.current.to_vec(),
            next: context.next.to_vec(),
            locals: context.locals.to_vec(),
            old: context.old,
            prime: context.prime,
            frame: context.frame.cloned(),
            evaluation_depth: context.evaluation_depth,
            forwarded: context.forwarded,
            recursive: context.recursive,
            reuse: context.reuse,
        }
    }

    fn context(&self) -> EvalContext<'_> {
        EvalContext {
            current: &self.current,
            next: &self.next,
            locals: &self.locals,
            old: self.old,
            prime: self.prime,
            frame: self.frame.as_ref(),
            evaluation_depth: self.evaluation_depth,
            forwarded: self.forwarded,
            recursive: self.recursive,
            reuse: self.reuse,
        }
    }
}

pub(super) enum FunctionValue {
    Scalar(Scalar),
    Lazy(Box<LazyFunction>),
    Composite(Vec<(Scalar, FunctionValue)>),
}

#[derive(Clone)]
pub(crate) enum FunctionHead {
    Scalar(Scalar),
    Lazy {
        domains: Arc<[(Values, Option<usize>)]>,
        body: Arc<Expression>,
        depth_offset: u16,
    },
}

pub(super) struct LazyFunction {
    domains: Arc<[(Values, Option<usize>)]>,
    body: Arc<Expression>,
    snapshot: Snapshot,
}

#[derive(Clone)]
pub(super) enum FlatFunction {
    Scalar(Scalar),
    Composite(Vec<(Scalar, FlatFunction)>),
}

impl FlatFunction {
    fn from_function(function: &FunctionValue) -> Option<Self> {
        Some(match function {
            FunctionValue::Scalar(value) => Self::Scalar(*value),
            FunctionValue::Lazy(_) => return None,
            FunctionValue::Composite(entries) => Self::Composite(
                entries
                    .iter()
                    .map(|(key, value)| Some((*key, Self::from_function(value)?)))
                    .collect::<Option<_>>()?,
            ),
        })
    }

    fn into_function(self) -> FunctionValue {
        match self {
            Self::Scalar(value) => FunctionValue::Scalar(value),
            Self::Composite(entries) => FunctionValue::Composite(
                entries
                    .into_iter()
                    .map(|(key, value)| (key, value.into_function()))
                    .collect(),
            ),
        }
    }
}

impl FunctionValue {
    fn fits_memo(&self, arena: &Arena, remaining: &mut usize) -> bool {
        match self {
            Self::Scalar(value) => arena.spend_value_nodes(*value, remaining),
            Self::Lazy(_) => false,
            Self::Composite(entries) => {
                let Some(left) = remaining.checked_sub(1) else {
                    return false;
                };
                *remaining = left;
                entries.iter().all(|(key, value)| {
                    arena.spend_value_nodes(*key, remaining) && value.fits_memo(arena, remaining)
                })
            }
        }
    }
}

impl Reusable for FunctionValue {
    type Stored = FlatFunction;
    const LET_USE: Option<LetUse> = Some(LetUse::Function);
    fn row_state(stored: FlatFunction) -> RowState {
        RowState::Function(stored)
    }
    fn row_stored(state: &RowState) -> Option<FlatFunction> {
        match state {
            RowState::Function(function) => Some(function.clone()),
            _ => None,
        }
    }
    fn argument_memo(slots: &Slots) -> Option<&RefCell<Memo<FlatFunction>>> {
        Some(&slots.function)
    }
    fn recall(stored: FlatFunction) -> Self {
        stored.into_function()
    }
    fn remember(&self, arena: &Arena) -> Option<FlatFunction> {
        self.fits_memo(arena, &mut { MEMO_NODE_LIMIT })
            .then(|| FlatFunction::from_function(self))
            .flatten()
    }
}

impl Expression {
    pub(super) fn eval_function(
        &self,
        mut context: EvalContext<'_>,
        arena: &mut Arena,
    ) -> Result<FunctionValue, CoreError> {
        match self {
            Self::At { target, key } => {
                context.descend(arena)?;
                let target = target.eval_function(context, arena)?;
                let key = key.eval(context, arena)?;
                target.select(key, arena)
            }
            Self::Record { fields } => {
                context.descend(arena)?;
                let mut values = vec![];
                for (name, value) in fields {
                    arena.tick()?;
                    let name = arena.string(name.clone())?;
                    values.push((name, value.eval_function(context, arena)?));
                }
                Ok(FunctionValue::Composite(values))
            }
            Self::Tuple { values } => {
                context.descend(arena)?;
                let mut result = vec![];
                for (index, value) in values.iter().enumerate() {
                    arena.tick()?;
                    let key = Scalar::Int(
                        i32::try_from(index + 1)
                            .map_err(|_| CoreError::protocol("Sequence length overflow"))?,
                    );
                    result.push((key, value.eval_function(context, arena)?));
                }
                Ok(FunctionValue::Composite(result))
            }
            Self::Call {
                definition,
                arguments,
                captures,
            } if arguments.is_empty() && captures.is_empty() && context.reuse && !context.prime => {
                context.descend(arena)?;
                self.eval_closed_function_head(*definition, context, arena)
            }
            Self::Frame { .. }
            | Self::Call { .. }
            | Self::Parameter { .. }
            | Self::Capture { .. } => {
                context.descend(arena)?;
                self.eval_reference(context, arena, Self::eval_function)
            }
            Self::Prime { argument } => {
                context.descend(arena)?;
                argument.eval_function(
                    EvalContext {
                        prime: true,
                        ..context
                    },
                    arena,
                )
            }
            Self::If { .. } => {
                context.descend(arena)?;
                let mut node = self;
                while let Self::If {
                    condition,
                    consequent,
                    alternative,
                } = node
                {
                    if condition.eval(context, arena)?.boolean()? {
                        return consequent.eval_function(context, arena);
                    }
                    node = alternative;
                }
                node.eval_function(context, arena)
            }
            Self::Function { bounds, body } => {
                context.descend(arena)?;
                let domains = bounds
                    .iter()
                    .map(|binding| Ok((binding.domain.values(context, arena)?, binding.tuple_size)))
                    .collect::<Result<Arc<[_]>, CoreError>>()?;
                Ok(FunctionValue::Lazy(Box::new(LazyFunction {
                    domains,
                    body: Arc::new(body.as_ref().clone()),
                    snapshot: Snapshot::new(context),
                })))
            }
            _ => Ok(FunctionValue::Scalar(self.eval(context, arena)?)),
        }
    }
}

impl Expression {
    #[inline(never)]
    fn eval_closed_function_head(
        &self,
        definition: usize,
        context: EvalContext<'_>,
        arena: &mut Arena,
    ) -> Result<FunctionValue, CoreError> {
        let closed = arena
            .definitions
            .get(definition)
            .is_some_and(|definition| !definition.recursive)
            && arena
                .metadata
                .as_ref()
                .is_some_and(|metadata| metadata.is_closed_definition(definition));
        if !closed {
            return self.eval_reference(context, arena, Self::eval_function);
        }
        if let Some(head) = arena.function_heads.get(&definition).cloned() {
            arena.consume(1)?;
            head.check_nesting(context, arena)?;
            return Ok(head.apply(context));
        }
        let outer = std::mem::replace(&mut arena.reads_next, false);
        let result = self.eval_reference(context, arena, Self::eval_function);
        let reads_next = arena.reads_next;
        arena.reads_next |= outer;
        let value = result?;
        if !reads_next && let Some(head) = FunctionHead::of(&value, context, arena) {
            arena.function_heads.insert(definition, head);
        }
        Ok(value)
    }
}

impl FunctionHead {
    fn of(value: &FunctionValue, context: EvalContext<'_>, arena: &Arena) -> Option<Self> {
        match value {
            FunctionValue::Scalar(value) => {
                (arena.node_count(*value) <= MEMO_NODE_LIMIT).then_some(Self::Scalar(*value))
            }
            FunctionValue::Lazy(function) => {
                let held = &function.snapshot;
                let own_frame = held.frame.as_ref().is_some_and(CallFrame::is_empty);
                (held.locals.is_empty()
                    && held.old.is_none()
                    && own_frame
                    && !held.prime
                    && held.reuse
                    && !context.recursive
                    && !held.recursive
                    && held.forwarded == context.forwarded)
                    .then(|| held.evaluation_depth.checked_sub(context.evaluation_depth))
                    .flatten()
                    .map(|depth_offset| Self::Lazy {
                        domains: Arc::clone(&function.domains),
                        body: Arc::clone(&function.body),
                        depth_offset,
                    })
            }
            FunctionValue::Composite(_) => None,
        }
    }

    fn check_nesting(&self, context: EvalContext<'_>, arena: &Arena) -> Result<(), CoreError> {
        match self {
            Self::Scalar(_) => Ok(()),
            Self::Lazy { depth_offset, .. } => EvalContext {
                evaluation_depth: context
                    .evaluation_depth
                    .saturating_add(depth_offset.saturating_sub(1)),
                ..context
            }
            .check_nesting(arena),
        }
    }

    fn apply(self, context: EvalContext<'_>) -> FunctionValue {
        match self {
            Self::Scalar(value) => FunctionValue::Scalar(value),
            Self::Lazy {
                domains,
                body,
                depth_offset,
            } => {
                let mut restored = Snapshot::new(context);
                restored.locals.clear();
                restored.old = None;
                restored.frame = Some(CallFrame::new(&[], &[], context));
                restored.evaluation_depth = context.evaluation_depth.saturating_add(depth_offset);
                FunctionValue::Lazy(Box::new(LazyFunction {
                    domains,
                    body,
                    snapshot: restored,
                }))
            }
        }
    }
}

impl FunctionValue {
    pub(super) fn at(self, key: Scalar, arena: &mut Arena) -> Result<Scalar, CoreError> {
        self.select(key, arena)?.materialize(arena)
    }

    fn select(self, key: Scalar, arena: &mut Arena) -> Result<Self, CoreError> {
        match self {
            Self::Scalar(value) => Ok(Self::Scalar(arena.at(value, key)?)),
            Self::Composite(mut values) => {
                let index = values
                    .iter()
                    .position(|(candidate, _)| *candidate == key)
                    .ok_or_else(|| {
                        CoreError::protocol("Function argument is outside its domain")
                    })?;
                Ok(values.swap_remove(index).1)
            }
            Self::Lazy(function) => {
                let keys = if function.domains.len() == 1 {
                    vec![key]
                } else {
                    arena.sequence(key)?
                };
                if keys.len() != function.domains.len() {
                    return Err(CoreError::protocol(
                        "Function argument is outside its domain",
                    ));
                }
                let mut context = function.snapshot.context();
                let mut locals = context.locals.to_vec();
                for ((values, tuple_size), key) in function.domains.iter().zip(keys) {
                    let found = match values {
                        Values::Range(range) => {
                            if arena.model_membership(key)? {
                                false
                            } else {
                                range.contains(&key.integer()?)
                            }
                        }
                        Values::Items(values) => {
                            let mut found = false;
                            for &candidate in values.as_slice() {
                                if arena.equal(candidate, key)? {
                                    found = true;
                                    break;
                                }
                            }
                            found
                        }
                    };
                    if !found {
                        return Err(CoreError::protocol(
                            "Function argument is outside its domain",
                        ));
                    }
                    context.descend(arena)?;
                    arena.tick()?;
                    arena.check_tuple(key, *tuple_size)?;
                    locals.push(key);
                }
                context.descend(arena)?;
                function.body.eval_function(
                    EvalContext {
                        locals: &locals,
                        ..context
                    },
                    arena,
                )
            }
        }
    }

    fn materialize(self, arena: &mut Arena) -> Result<Scalar, CoreError> {
        fn visit(
            function: &LazyFunction,
            position: usize,
            mut context: EvalContext<'_>,
            entries: &mut Vec<(Scalar, Scalar)>,
            arena: &mut Arena,
        ) -> Result<(), CoreError> {
            context.descend(arena)?;
            if let Some((values, tuple_size)) = function.domains.get(position) {
                let mut locals = context.locals.to_vec();
                for value in values.clone() {
                    arena.tick()?;
                    arena.check_tuple(value, *tuple_size)?;
                    locals.push(value);
                    visit(
                        function,
                        position + 1,
                        EvalContext {
                            locals: &locals,
                            ..context
                        },
                        entries,
                        arena,
                    )?;
                    locals.pop();
                }
            } else {
                let keys = &context.locals[function.snapshot.locals.len()..];
                let key = if keys.len() == 1 {
                    keys[0]
                } else {
                    arena.tuple(keys.to_vec())?
                };
                entries.push((key, function.body.eval(context, arena)?));
            }
            Ok(())
        }
        match self {
            Self::Scalar(value) => Ok(value),
            Self::Lazy(function) => {
                let mut entries = vec![];
                visit(
                    &function,
                    0,
                    function.snapshot.context(),
                    &mut entries,
                    arena,
                )?;
                arena.function(entries)
            }
            Self::Composite(values) => {
                let values = values
                    .into_iter()
                    .map(|(key, value)| Ok((key, value.materialize(arena)?)))
                    .collect::<Result<_, CoreError>>()?;
                arena.function(values)
            }
        }
    }

    pub(super) fn domain(self, arena: &mut Arena) -> Result<Scalar, CoreError> {
        fn visit(
            domains: &[(Values, Option<usize>)],
            position: usize,
            keys: &mut Vec<Scalar>,
            result: &mut Vec<Scalar>,
            arena: &mut Arena,
        ) -> Result<(), CoreError> {
            if let Some((values, _)) = domains.get(position) {
                for value in values.clone() {
                    arena.tick()?;
                    keys.push(value);
                    visit(domains, position + 1, keys, result, arena)?;
                    keys.pop();
                }
            } else {
                result.push(if keys.len() == 1 {
                    keys[0]
                } else {
                    arena.tuple(keys.clone())?
                });
            }
            Ok(())
        }
        match self {
            Self::Scalar(value) => arena.domain(value),
            Self::Composite(values) => arena.set(values.into_iter().map(|(key, _)| key).collect()),
            Self::Lazy(function) => {
                let mut keys = vec![];
                visit(&function.domains, 0, &mut vec![], &mut keys, arena)?;
                arena.set(keys)
            }
        }
    }
}
