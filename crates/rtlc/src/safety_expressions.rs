use crate::CoreError;
use crate::ir::{
    Binding, Branch, DefinitionBody, Domain, Expression, FoldOrder, Scalar, Step, TemporalFormula,
};
use crate::safety_chains::Junction;
use crate::safety_fold_order::{
    Aggregate, OrderIndependence, Reference as AccumulatorReference, aggregate, callee_references,
    mentions,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::safety_values::ValueRemap;
use crate::safety_values::{
    Arena, FoldAcceptance, NODE_COUNT_SATURATION, Selection, passes_through_selector,
};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::convert::Infallible;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

#[path = "safety_lazy.rs"]
mod lazy;
pub(crate) use lazy::FunctionHead;

const RECURSIVE_DEPTH_LIMIT: u16 = 128;
const DEPTH_LIMIT: u16 = 256;

#[derive(Clone, Copy)]
pub(crate) struct EvalContext<'a, 'p> {
    pub current: &'a [Scalar],
    pub next: &'a [Option<Scalar>],
    pub locals: &'a [Scalar],
    pub old: Option<Scalar>,
    pub prime: bool,
    pub(crate) frame: Option<&'a CallFrame<'p>>,
    pub(crate) evaluation_depth: u16,
    pub(crate) forwarded: u16,
    pub(crate) recursive: bool,
    pub(crate) reuse: bool,
}

enum Route {
    Kept,
    Selected(Option<Scalar>),
}

#[derive(Clone)]
pub(crate) struct CallFrame<'p>(Option<Rc<FrameBindings<'p>>>);

struct FrameBindings<'p> {
    first: Argument<'p>,
    rest: Vec<Argument<'p>>,
    parameters: usize,
    parent: Option<CallFrame<'p>>,
    locals: Box<[Scalar]>,
    old: Option<Scalar>,
    generation: u32,
    rows: RefCell<Option<Box<RowTable>>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum LetUse {
    Value,
    Function,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyPart {
    Origin {
        frame: usize,
        slot: u32,
        captured: bool,
    },
    Value(Scalar),
}

enum RowState {
    Evaluating,
    NotMemoizable,
    Value(Scalar),
    Function(lazy::FlatFunction),
}

#[derive(Default)]
struct RowTable(Vec<Row>);

impl std::ops::Deref for RowTable {
    type Target = Vec<Row>;
    fn deref(&self) -> &Vec<Row> {
        &self.0
    }
}

impl std::ops::DerefMut for RowTable {
    fn deref_mut(&mut self) -> &mut Vec<Row> {
        &mut self.0
    }
}

struct Row {
    id: (usize, LetUse),
    key: Key,
    state: RowState,
}

enum Key {
    Inline { len: usize, parts: [KeyPart; 2] },
    Heap(Box<[KeyPart]>),
}

impl Key {
    fn parts(&self) -> &[KeyPart] {
        match self {
            Self::Inline { len, parts } => &parts[..*len],
            Self::Heap(parts) => parts,
        }
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.parts() == other.parts()
    }
}

#[derive(Clone)]
struct OriginAddress<'p> {
    frame: Rc<FrameBindings<'p>>,
    slot: usize,
    captured: bool,
}

struct LetRequest<'a, 'p> {
    place: &'a FrameBindings<'p>,
    id: (usize, LetUse),
    key: Key,
}

enum LetStart<S> {
    Hit(S),
    Evaluate,
    Record,
}

#[derive(Clone)]
enum Memo<S> {
    Unevaluated,
    Evaluating,
    Memoized(S),
    NotMemoizable,
}

enum Begin<S> {
    Hit(S),
    Evaluate,
    Record,
}

fn begin<S: Clone>(memo: &RefCell<Memo<S>>) -> Begin<S> {
    let mut memo = memo.borrow_mut();
    match &*memo {
        Memo::Memoized(stored) => Begin::Hit(stored.clone()),
        Memo::Unevaluated => {
            *memo = Memo::Evaluating;
            Begin::Record
        }
        Memo::Evaluating | Memo::NotMemoizable => Begin::Evaluate,
    }
}

trait Reusable: Sized {
    type Stored: Clone;
    const LET_USE: Option<LetUse>;
    fn row_state(stored: Self::Stored) -> RowState;
    fn row_stored(state: &RowState) -> Option<Self::Stored>;
    fn argument_memo(slots: &Slots) -> Option<&RefCell<Memo<Self::Stored>>>;
    fn recall(stored: Self::Stored) -> Self;
    fn remember(&self, arena: &Arena) -> Option<Self::Stored>;
    fn other_slot(_: &Slots) -> Option<Self> {
        None
    }
}

const MEMO_NODE_LIMIT: usize = 256;
const _: () = assert!(NODE_COUNT_SATURATION > MEMO_NODE_LIMIT);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ClosedValue<T> {
    value: T,
    depth: u16,
    nesting: u16,
    recursive: bool,
}

impl<T> ClosedValue<T> {
    fn at(value: T, ctx: EvalContext<'_, '_>) -> Self {
        Self {
            value,
            depth: ctx.evaluation_depth,
            nesting: ctx.nesting_depth(),
            recursive: ctx.recursive,
        }
    }

    fn covers(&self, ctx: EvalContext<'_, '_>) -> bool {
        ctx.evaluation_depth <= self.depth
            && ctx.nesting_depth() <= self.nesting
            && (self.recursive || !ctx.recursive)
    }
}

impl Reusable for Scalar {
    type Stored = Scalar;
    const LET_USE: Option<LetUse> = Some(LetUse::Value);
    fn row_state(stored: Scalar) -> RowState {
        RowState::Value(stored)
    }
    fn row_stored(state: &RowState) -> Option<Scalar> {
        match state {
            RowState::Value(value) => Some(*value),
            _ => None,
        }
    }
    fn argument_memo(slots: &Slots) -> Option<&RefCell<Memo<Scalar>>> {
        Some(&slots.value)
    }
    fn other_slot(slots: &Slots) -> Option<Scalar> {
        match &*slots.function.borrow() {
            Memo::Memoized(lazy::FlatFunction::Scalar(value)) => Some(*value),
            _ => None,
        }
    }
    fn recall(stored: Scalar) -> Self {
        stored
    }
    fn remember(&self, arena: &Arena) -> Option<Scalar> {
        (arena.node_count(*self) <= MEMO_NODE_LIMIT).then_some(*self)
    }
}

impl Reusable for Arc<MembershipSet> {
    type Stored = Infallible;
    const LET_USE: Option<LetUse> = None;
    fn row_state(stored: Infallible) -> RowState {
        match stored {}
    }
    fn row_stored(_: &RowState) -> Option<Infallible> {
        None
    }
    fn argument_memo(_: &Slots) -> Option<&RefCell<Memo<Infallible>>> {
        None
    }
    fn recall(stored: Infallible) -> Self {
        match stored {}
    }
    fn remember(&self, _: &Arena) -> Option<Infallible> {
        None
    }
}

type Evaluate<'p, T> =
    fn(&'p Expression, EvalContext<'_, 'p>, &mut Arena<'p>) -> Result<T, CoreError>;

#[inline(never)]
fn reuse<'p, T: Reusable>(
    slot: &RefCell<Memo<T::Stored>>,
    arena: &mut Arena<'p>,
    evaluate: impl FnOnce(&mut Arena<'p>) -> Result<T, CoreError>,
) -> Result<T, CoreError> {
    match begin(slot) {
        Begin::Hit(stored) => Ok(T::recall(stored)),
        Begin::Evaluate => evaluate(arena),
        Begin::Record => {
            let outer = std::mem::replace(&mut arena.reads_next, false);
            let result = evaluate(arena);
            let read = arena.reads_next;
            arena.reads_next = outer || read;
            *slot.borrow_mut() = match &result {
                Ok(value) if !read => value
                    .remember(arena)
                    .map_or(Memo::NotMemoizable, Memo::Memoized),
                Ok(_) => Memo::NotMemoizable,
                Err(_) => Memo::Unevaluated,
            };
            result
        }
    }
}

struct Argument<'p> {
    expression: &'p Expression,
    resolution: Resolution<'p>,
}

enum Resolution<'p> {
    Forwarding(Reference, OnceCell<Option<OriginAddress<'p>>>),
    Origin(Slots),
}

struct Slots {
    value: RefCell<Memo<Scalar>>,
    function: RefCell<Memo<lazy::FlatFunction>>,
}

impl<'p> Argument<'p> {
    fn new(expression: &'p Expression) -> Self {
        let reference = expression.reference();
        Self {
            expression,
            resolution: match reference {
                Some(reference) => Resolution::Forwarding(reference, OnceCell::new()),
                None => Resolution::Origin(Slots {
                    value: RefCell::new(Memo::Unevaluated),
                    function: RefCell::new(Memo::Unevaluated),
                }),
            },
        }
    }

    fn origin(&self, holder: &FrameBindings<'p>) -> Option<&OriginAddress<'p>> {
        let Resolution::Forwarding(_, origin) = &self.resolution else {
            return None;
        };
        origin.get_or_init(|| self.resolve_origin(holder)).as_ref()
    }

    fn resolve_origin(&self, holder: &FrameBindings<'p>) -> Option<OriginAddress<'p>> {
        let mut argument = self;
        let mut holder = holder;
        loop {
            let Resolution::Forwarding(reference, _) = argument.resolution else {
                return None;
            };
            let parent = holder.parent.as_ref()?;
            let bindings = parent.0.as_ref()?;
            let next = parent.binding(reference).ok()?;
            if matches!(next.resolution, Resolution::Origin(_)) {
                return Some(OriginAddress {
                    frame: bindings.clone(),
                    slot: reference.slot,
                    captured: reference.captured,
                });
            }
            argument = next;
            holder = bindings;
        }
    }
}

#[derive(Clone, Copy)]
struct Reference {
    slot: usize,
    captured: bool,
}

impl Reference {
    fn argument(slot: usize) -> Self {
        Self {
            slot,
            captured: false,
        }
    }
    fn capture(slot: usize) -> Self {
        Self {
            slot,
            captured: true,
        }
    }
}

impl Expression {
    fn reference(&self) -> Option<Reference> {
        match self {
            Self::Parameter { slot } => Some(Reference::argument(*slot)),
            Self::Capture { slot } => Some(Reference::capture(*slot)),
            _ => None,
        }
    }
}

#[inline(never)]
fn evaluate_forwarded<'p, T: Reusable>(
    mut reference: Reference,
    mut ctx: EvalContext<'_, 'p>,
    arena: &mut Arena<'p>,
    evaluate: Evaluate<'p, T>,
) -> Result<T, CoreError> {
    loop {
        let frame = ctx
            .frame
            .ok_or_else(|| CoreError::protocol("Missing lexical call frame"))?;
        let (holder, argument) = frame.holder_binding(reference)?;
        arena.consume(1)?;
        let inner = EvalContext {
            locals: &holder.locals,
            frame: holder.parent.as_ref(),
            old: holder.old,
            ..ctx
        };
        let slots = match &argument.resolution {
            Resolution::Forwarding(next, _) => {
                inner.check_nesting(arena)?;
                reference = *next;
                ctx = EvalContext {
                    forwarded: inner.forwarded.saturating_add(1),
                    ..inner
                };
                continue;
            }
            Resolution::Origin(slots) => slots,
        };
        return match T::argument_memo(slots).filter(|_| inner.reuse && !inner.prime) {
            Some(memo) => {
                if matches!(&*memo.borrow(), Memo::Unevaluated | Memo::NotMemoizable)
                    && let Some(value) = T::other_slot(slots)
                {
                    return Ok(value);
                }
                reuse(memo, arena, |arena| {
                    evaluate(argument.expression, inner, arena)
                })
            }
            None => evaluate(argument.expression, inner, arena),
        };
    }
}

impl<'p> FrameBindings<'p> {
    fn binding(&self, reference: Reference) -> Option<&Argument<'p>> {
        let index = if reference.captured {
            self.parameters.checked_add(reference.slot)?
        } else if reference.slot < self.parameters {
            reference.slot
        } else {
            return None;
        };
        match index {
            0 => Some(&self.first),
            _ => self.rest.get(index - 1),
        }
    }
}

impl<'p> CallFrame<'p> {
    fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    fn holder_binding(
        &self,
        reference: Reference,
    ) -> Result<(&FrameBindings<'p>, &Argument<'p>), CoreError> {
        self.0
            .as_deref()
            .and_then(|holder| Some((holder, holder.binding(reference)?)))
            .ok_or_else(|| CoreError::protocol("Invalid lexical reference"))
    }

    fn binding(&self, reference: Reference) -> Result<&Argument<'p>, CoreError> {
        self.holder_binding(reference).map(|(_, argument)| argument)
    }

    pub(crate) fn new(
        arguments: &'p [Expression],
        captures: &'p [Expression],
        context: EvalContext<'_, 'p>,
    ) -> Self {
        let mut bindings = arguments.iter().chain(captures).map(Argument::new);
        let Some(first) = bindings.next() else {
            return Self(None);
        };
        let parent = context.frame.cloned();
        #[cfg(test)]
        crate::safety_definition_tests::forwarded_identity::record_frame();
        let generation = parent
            .as_ref()
            .and_then(|parent| parent.0.as_ref())
            .map_or(0, |bindings| bindings.generation + 1);
        Self(Some(Rc::new(FrameBindings {
            first,
            rest: bindings.collect(),
            parameters: arguments.len(),
            parent,
            locals: context.locals.into(),
            old: context.old,
            generation,
            rows: RefCell::new(None),
        })))
    }
}

struct CallSite<'p> {
    arguments: &'p [Expression],
    captures: &'p [Expression],
    body: &'p Expression,
    recursive: bool,
}

impl<'p> CallSite<'p> {
    #[inline]
    fn evaluate<T: Reusable>(
        &self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
        evaluate: Evaluate<'p, T>,
    ) -> Result<T, CoreError> {
        if self.arguments.is_empty()
            && let [capture] = self.captures
            && matches!(self.body, Expression::Capture { slot: 0 })
            && let Some(reference) = capture.reference()
            && T::LET_USE.is_some()
            && ctx.frame.is_some()
        {
            let mut inner = EvalContext {
                recursive: self.recursive,
                ..ctx
            };
            inner.descend(arena)?;
            arena.consume(1)?;
            inner.check_nesting(arena)?;
            inner.forwarded = inner.forwarded.saturating_add(1);
            return evaluate_forwarded(reference, inner, arena, evaluate);
        }
        let frame = CallFrame::new(self.arguments, self.captures, ctx);
        evaluate(
            self.body,
            EvalContext {
                recursive: self.recursive,
                locals: &[],
                frame: Some(&frame),
                old: None,
                ..ctx
            },
            arena,
        )
    }
}

#[inline]
fn let_request<'a, 'p, T: Reusable>(
    definition: usize,
    captures: &[Expression],
    ctx: EvalContext<'a, 'p>,
) -> Option<LetRequest<'a, 'p>> {
    let use_ = T::LET_USE?;
    let frame = ctx.frame?;
    let own = frame.0.as_ref()?;
    let mut nearest: Option<&'a Rc<FrameBindings<'p>>> = None;
    let mut inline = [KeyPart::Value(Scalar::Int(0)); 2];
    let mut spilled = (captures.len() > inline.len()).then(|| Vec::with_capacity(captures.len()));
    let mut len = 0;
    for capture in captures {
        let part = match capture {
            Expression::Parameter { .. } | Expression::Capture { .. } => {
                let reference = capture.reference()?;
                let argument = frame.binding(reference).ok()?;
                let (origin, slot, captured) = match &argument.resolution {
                    Resolution::Origin(_) => (own, reference.slot, reference.captured),
                    Resolution::Forwarding(..) => {
                        let address = argument.origin(own)?;
                        (&address.frame, address.slot, address.captured)
                    }
                };
                if nearest.is_none_or(|nearest| origin.generation > nearest.generation) {
                    nearest = Some(origin);
                }
                KeyPart::Origin {
                    frame: Rc::as_ptr(origin) as usize,
                    slot: u32::try_from(slot).ok()?,
                    captured,
                }
            }
            Expression::Bound { slot } => KeyPart::Value(*ctx.locals.get(*slot)?),
            Expression::Old => KeyPart::Value(ctx.old?),
            _ => return None,
        };
        match spilled.as_mut() {
            Some(parts) => parts.push(part),
            None => {
                inline[len] = part;
                len += 1;
            }
        }
    }
    let key = match spilled {
        Some(parts) => Key::Heap(parts.into_boxed_slice()),
        None => Key::Inline { len, parts: inline },
    };
    Some(LetRequest {
        place: nearest.unwrap_or(own),
        id: (definition, use_),
        key,
    })
}

#[inline]
fn let_begin<T: Reusable>(request: LetRequest<'_, '_>) -> LetStart<T::Stored> {
    let LetRequest { place, id, key } = request;
    let mut rows = place.rows.borrow_mut();
    let rows = rows.get_or_insert_with(Box::default);
    let Some(index) = rows.iter().position(|row| row.id == id) else {
        rows.push(Row {
            id,
            key,
            state: RowState::Evaluating,
        });
        return LetStart::Record;
    };
    let row = &mut rows[index];
    if row.key == key {
        return match T::row_stored(&row.state) {
            Some(stored) => LetStart::Hit(stored),
            None => LetStart::Evaluate,
        };
    }
    if matches!(row.state, RowState::Evaluating) {
        return LetStart::Evaluate;
    }
    *row = Row {
        id,
        key,
        state: RowState::Evaluating,
    };
    LetStart::Record
}

#[inline]
fn let_finish(place: &FrameBindings<'_>, id: (usize, LetUse), state: Option<RowState>) {
    let mut rows = place.rows.borrow_mut();
    let Some(rows) = rows.as_mut() else {
        return;
    };
    let Some(index) = rows.iter().position(|row| row.id == id) else {
        return;
    };
    match state {
        Some(state) => rows[index].state = state,
        None => {
            rows.swap_remove(index);
        }
    }
}

#[inline(never)]
fn eval_let_call<'p, T: Reusable>(
    definition: usize,
    call: CallSite<'p>,
    ctx: EvalContext<'_, 'p>,
    arena: &mut Arena<'p>,
    evaluate: Evaluate<'p, T>,
) -> Result<T, CoreError> {
    let Some(request) = let_request::<T>(definition, call.captures, ctx) else {
        return call.evaluate(ctx, arena, evaluate);
    };
    let (place, id) = (request.place, request.id);
    match let_begin::<T>(request) {
        LetStart::Hit(stored) => Ok(T::recall(stored)),
        LetStart::Evaluate => call.evaluate(ctx, arena, evaluate),
        LetStart::Record => {
            let outer = std::mem::replace(&mut arena.reads_next, false);
            let result = call.evaluate(ctx, arena, evaluate);
            let read = arena.reads_next;
            arena.reads_next = outer || read;
            let state = match &result {
                Ok(value) if !read => Some(
                    value
                        .remember(arena)
                        .map_or(RowState::NotMemoizable, T::row_state),
                ),
                Ok(_) => Some(RowState::NotMemoizable),
                Err(_) => None,
            };
            let_finish(place, id, state);
            result
        }
    }
}

impl<'a, 'p> EvalContext<'a, 'p> {
    pub fn new(current: &'a [Scalar], next: &'a [Option<Scalar>]) -> Self {
        Self {
            current,
            next,
            locals: &[],
            old: None,
            prime: false,
            frame: None,
            evaluation_depth: 0,
            forwarded: 0,
            recursive: false,
            reuse: true,
        }
    }
    #[inline]
    pub(crate) fn nesting_depth(&self) -> u16 {
        self.evaluation_depth.saturating_add(self.forwarded)
    }
    #[inline]
    fn nesting_is_unbounded(&self, arena: &Arena) -> bool {
        arena.metadata.is_none() && arena.definitions.is_empty() && self.frame.is_none()
    }
    #[inline]
    fn refuse_excess_nesting(&self) -> Result<(), CoreError> {
        if self.nesting_depth() >= RECURSIVE_DEPTH_LIMIT {
            if self.recursive {
                return Err(CoreError {
                    code: "evaluation-budget",
                    message: "Recursive safety evaluation nesting exceeds 128".into(),
                });
            }
            if self.evaluation_depth >= DEPTH_LIMIT {
                return Err(CoreError::protocol("Safety evaluation nesting exceeds 256"));
            }
        }
        Ok(())
    }
    #[inline]
    fn check_nesting(&self, arena: &Arena) -> Result<(), CoreError> {
        if self.nesting_is_unbounded(arena) {
            return Ok(());
        }
        self.refuse_excess_nesting()
    }
    #[inline]
    pub(crate) fn descend(&mut self, arena: &Arena) -> Result<(), CoreError> {
        if self.nesting_is_unbounded(arena) {
            return Ok(());
        }
        self.refuse_excess_nesting()?;
        self.evaluation_depth += 1;
        Ok(())
    }
    fn read(self, slot: usize, next: bool) -> Result<Scalar, CoreError> {
        if next || self.prime {
            self.next
                .get(slot)
                .copied()
                .flatten()
                .ok_or_else(|| CoreError::protocol("Read of an unassigned next variable"))
        } else {
            self.current
                .get(slot)
                .copied()
                .ok_or_else(|| CoreError::protocol("Read of a missing current variable"))
        }
    }
}

pub(crate) fn register_memberships<'a>(
    expression: &'a Expression,
    visitor: &mut impl FnMut(&'a Expression),
) {
    fn register_type<'a>(expression: &'a Expression, visitor: &mut impl FnMut(&'a Expression)) {
        visitor(expression);
        for child in expression.children() {
            register_type(child, visitor);
        }
    }
    if let Expression::FunctionIn { right, .. } | Expression::SequenceIn { right, .. } = expression
    {
        register_type(right, visitor);
    }
    for child in expression.children() {
        register_memberships(child, visitor);
    }
}

pub(crate) fn register_branch_memberships<'a>(
    branches: &'a [Branch],
    visitor: &mut impl FnMut(&'a Expression),
) {
    let mut pending = vec![branches];
    while let Some(branches) = pending.pop() {
        for branch in branches {
            for step in &branch.steps {
                match step {
                    Step::Frame {
                        arguments,
                        captures,
                        branches,
                        ..
                    } => {
                        for expression in arguments.iter().chain(captures) {
                            visitor(expression);
                        }
                        pending.push(branches);
                    }
                    Step::Call {
                        arguments,
                        captures,
                        ..
                    } => {
                        for expression in arguments.iter().chain(captures) {
                            visitor(expression);
                        }
                    }
                    Step::Guard { expression }
                    | Step::Assign {
                        value: expression, ..
                    } => visitor(expression),
                    Step::Bind { domain, .. } | Step::Choose { domain, .. } => {
                        for expression in domain.children() {
                            visitor(expression);
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn register_formula_memberships<'a>(
    formula: &'a TemporalFormula,
    visitor: &mut impl FnMut(&'a Expression),
) {
    let mut pending = vec![formula];
    while let Some(formula) = pending.pop() {
        match formula {
            TemporalFormula::Call {
                arguments,
                captures,
                ..
            } => {
                for expression in arguments.iter().chain(captures) {
                    visitor(expression);
                }
            }
            TemporalFormula::Frame {
                arguments,
                captures,
                formula,
                ..
            } => {
                for expression in arguments.iter().chain(captures) {
                    visitor(expression);
                }
                pending.push(formula);
            }
            TemporalFormula::Atom { expression } => visitor(expression),
            TemporalFormula::Not { formula }
            | TemporalFormula::Always { formula }
            | TemporalFormula::Eventually { formula } => pending.push(formula),
            TemporalFormula::And { left, right } | TemporalFormula::Or { left, right } => {
                pending.extend([left.as_ref(), right.as_ref()]);
            }
            TemporalFormula::Forall { bounds, formula }
            | TemporalFormula::Exists { bounds, formula } => {
                for binding in bounds {
                    for expression in binding.domain.children() {
                        visitor(expression);
                    }
                }
                pending.push(formula);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Validation {
    variables: usize,
    phase: u8,
    depth: usize,
    locals: usize,
    old: bool,
}
impl Validation {
    fn child(self) -> Self {
        Self {
            depth: self.depth + 1,
            ..self
        }
    }
}

#[derive(Clone)]
pub(crate) enum Values {
    Range(std::ops::RangeInclusive<i32>),
    Items(std::vec::IntoIter<Scalar>),
}
impl Iterator for Values {
    type Item = Scalar;
    fn next(&mut self) -> Option<Scalar> {
        match self {
            Self::Range(values) => values.next().map(Scalar::Int),
            Self::Items(values) => values.next(),
        }
    }
}

impl Domain {
    pub(crate) fn children(&self) -> Vec<&Expression> {
        match self {
            Self::Range { lower, upper } => vec![lower, upper],
            Self::Set { values } => values.iter().collect(),
            Self::Value { value } => vec![value],
        }
    }
    fn validate(&self, context: Validation) -> Result<(), CoreError> {
        for value in self.children() {
            value.validate_with(context)?;
        }
        Ok(())
    }
    pub(crate) fn values<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Values, CoreError> {
        Ok(match self {
            Self::Range { lower, upper } => Values::Range(
                lower.eval(ctx, arena)?.integer()?..=upper.eval(ctx, arena)?.integer()?,
            ),
            Self::Set { values } => {
                let values = values
                    .iter()
                    .map(|value| value.eval(ctx, arena))
                    .collect::<Result<Vec<_>, _>>()?;
                Values::Items(arena.ordered(values)?.into_iter())
            }
            Self::Value { value } => {
                let value = value.eval(ctx, arena)?;
                Values::Items(arena.members(value)?.into_iter())
            }
        })
    }
    pub(crate) fn contains<'p>(
        &'p self,
        value: Scalar,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<bool, CoreError> {
        match self {
            Self::Range { lower, upper } => {
                let lower = lower.eval(ctx, arena)?.integer()?;
                let upper = upper.eval(ctx, arena)?.integer()?;
                if lower > upper {
                    return Ok(false);
                }
                if arena.model_membership(value)? {
                    return Ok(false);
                }
                let value = value.integer()?;
                Ok(lower <= value && value <= upper)
            }
            Self::Set { .. } => {
                let values = self.values(ctx, arena)?;
                for candidate in values {
                    if arena.equal(value, candidate)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Self::Value { value: set } => {
                let set = set.eval(ctx, arena)?;
                arena.contains(value, set)
            }
        }
    }
}

pub(crate) fn validate_branches(
    branches: &[Branch],
    variables: usize,
    phase: u8,
    locals: usize,
) -> Result<(), CoreError> {
    for branch in branches {
        if branch.steps.len() > 256 {
            return Err(CoreError::protocol("Safety branch exceeds 256 steps"));
        }
        let mut context = Validation {
            variables,
            phase,
            depth: 0,
            locals,
            old: false,
        };
        for step in &branch.steps {
            match step {
                Step::Frame { .. } | Step::Call { .. } => {
                    return Err(CoreError::protocol(
                        "Operator references require safety IR v2",
                    ));
                }
                Step::Guard { expression } => expression.validate_with(context)?,
                Step::Assign { slot, value } => {
                    if *slot >= variables {
                        return Err(CoreError::protocol("Invalid safety assignment slot"));
                    }
                    value.validate_with(context)?;
                }
                Step::Choose { slot, domain } => {
                    if *slot >= variables {
                        return Err(CoreError::protocol("Invalid safety assignment slot"));
                    }
                    domain.validate(context)?;
                }
                Step::Bind {
                    slot,
                    domain,
                    tuple_size,
                } => {
                    if *slot != context.locals || tuple_size.is_some_and(|size| size > 256) {
                        return Err(CoreError::protocol("Invalid bound variable slot"));
                    }
                    domain.validate(context)?;
                    context.locals += 1;
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_constant_bindings(
    bindings: &[Binding],
    variables: usize,
    locals: usize,
) -> Result<usize, CoreError> {
    if bindings.is_empty() || locals + bindings.len() > 40 {
        return Err(CoreError::protocol("Invalid temporal binding count"));
    }
    for (index, binding) in bindings.iter().enumerate() {
        if binding.slot != locals + index || binding.tuple_size.is_some_and(|size| size > 256) {
            return Err(CoreError::protocol("Invalid temporal binding slot"));
        }
        binding.domain.validate(Validation {
            variables,
            phase: 3,
            depth: 0,
            locals,
            old: false,
        })?;
    }
    Ok(locals + bindings.len())
}

impl Expression {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn is_scalar_cost(&self) -> bool {
        let simple = match self {
            Self::Literal { value } => !matches!(value, Scalar::Ref(_)),
            Self::Read { .. }
            | Self::Bound { .. }
            | Self::Old
            | Self::Not { .. }
            | Self::Neg { .. }
            | Self::Add { .. }
            | Self::Sub { .. }
            | Self::Mul { .. }
            | Self::Div { .. }
            | Self::Mod { .. }
            | Self::Pow { .. }
            | Self::Eq { .. }
            | Self::Ne { .. }
            | Self::Lt { .. }
            | Self::Le { .. }
            | Self::Gt { .. }
            | Self::Ge { .. }
            | Self::And { .. }
            | Self::Or { .. }
            | Self::Implies { .. }
            | Self::If { .. } => true,
            Self::In { domain, .. } => match domain {
                Domain::Range { .. } => true,
                Domain::Set { values } => values.len() <= 16,
                Domain::Value { .. } => false,
            },
            _ => false,
        };
        simple && self.children().into_iter().all(Self::is_scalar_cost)
    }
    pub(crate) fn children(&self) -> Vec<&Self> {
        match self {
            Self::Frame {
                arguments,
                captures,
                body,
                ..
            } => arguments
                .iter()
                .chain(captures)
                .chain(std::iter::once(body.as_ref()))
                .collect(),
            Self::Call {
                arguments,
                captures,
                ..
            } => arguments.iter().chain(captures).collect(),
            Self::Literal { .. }
            | Self::Data { .. }
            | Self::Read { .. }
            | Self::Bound { .. }
            | Self::Parameter { .. }
            | Self::Capture { .. }
            | Self::Old => vec![],
            Self::Prime { argument }
            | Self::Not { argument }
            | Self::Neg { argument }
            | Self::Domain { argument }
            | Self::VariantTag { argument }
            | Self::Cardinality { argument }
            | Self::SequenceSet { argument }
            | Self::Len { argument }
            | Self::Head { argument }
            | Self::Tail { argument }
            | Self::Powerset { argument }
            | Self::Union { argument } => vec![argument],
            Self::Add { left, right }
            | Self::Sub { left, right }
            | Self::Mul { left, right }
            | Self::Div { left, right }
            | Self::Mod { left, right }
            | Self::Pow { left, right }
            | Self::Eq { left, right }
            | Self::Ne { left, right }
            | Self::Lt { left, right }
            | Self::Le { left, right }
            | Self::Gt { left, right }
            | Self::Ge { left, right }
            | Self::And { left, right }
            | Self::Or { left, right }
            | Self::Implies { left, right }
            | Self::Cup { left, right }
            | Self::Cap { left, right }
            | Self::Difference { left, right }
            | Self::SubsetEq { left, right }
            | Self::Append { left, right }
            | Self::Concat { left, right }
            | Self::FunctionSet { left, right }
            | Self::FunctionIn { left, right }
            | Self::SequenceIn { left, right } => vec![left, right],
            Self::Interval { lower, upper } => vec![lower, upper],
            Self::If {
                condition,
                consequent,
                alternative,
            } => vec![condition, consequent, alternative],
            Self::Assert { condition, message } => vec![condition, message],
            Self::SelectSeq { sequence, body, .. } | Self::SortSeq { sequence, body, .. } => {
                vec![sequence, body]
            }
            Self::In { value, domain } => {
                let mut children = vec![value.as_ref()];
                children.extend(domain.children());
                children
            }
            Self::Set { values } | Self::Tuple { values } => values.iter().collect(),
            Self::Record { fields } | Self::RecordSet { fields } => {
                fields.iter().map(|entry| &entry.1).collect()
            }
            Self::At { target, key } => vec![target, key],
            Self::Update { target, updates } => {
                let mut children = vec![target.as_ref()];
                for update in updates {
                    children.extend(update.path.iter());
                    children.push(&update.value);
                }
                children
            }
            Self::Forall { bounds, body }
            | Self::Exists { bounds, body }
            | Self::Function { bounds, body }
            | Self::Filter { bounds, body }
            | Self::MapSet { bounds, body } => {
                let mut children = vec![];
                for bound in bounds {
                    children.extend(bound.domain.children());
                }
                children.push(body);
                children
            }
            Self::Fold {
                initial,
                collection,
                body,
                ..
            } => vec![initial, collection, body],
            Self::Choose { binding, body } => {
                let mut children = binding.domain.children();
                children.push(body);
                children
            }
            Self::Subseq { sequence, from, to } => vec![sequence, from, to],
            Self::Enabled { .. } | Self::UnmatchedCase { .. } => vec![],
        }
    }
    fn is_context_free(&self) -> bool {
        !matches!(
            self,
            Self::Read { .. }
                | Self::Frame { .. }
                | Self::Call { .. }
                | Self::Parameter { .. }
                | Self::Capture { .. }
                | Self::Enabled { .. }
                | Self::UnmatchedCase { .. }
                | Self::Bound { .. }
                | Self::Old
                | Self::Prime { .. }
                | Self::Literal {
                    value: Scalar::Ref(_)
                }
        ) && self.children().iter().all(|child| child.is_context_free())
    }
    pub(crate) fn is_constant(&self) -> bool {
        !matches!(
            self,
            Self::Read { .. }
                | Self::Enabled { .. }
                | Self::UnmatchedCase { .. }
                | Self::Frame { .. }
                | Self::Call { .. }
                | Self::Parameter { .. }
                | Self::Capture { .. }
        ) && self.children().iter().all(|value| value.is_constant())
    }
    pub(crate) fn validate(
        &self,
        variables: usize,
        phase: u8,
        depth: usize,
    ) -> Result<(), CoreError> {
        self.validate_with(Validation {
            variables,
            phase,
            depth,
            locals: 0,
            old: false,
        })
    }
    pub(crate) fn validate_locals(
        &self,
        variables: usize,
        phase: u8,
        locals: usize,
    ) -> Result<(), CoreError> {
        self.validate_with(Validation {
            variables,
            phase,
            locals,
            depth: 0,
            old: false,
        })
    }
    fn validate_with(&self, ctx: Validation) -> Result<(), CoreError> {
        if ctx.depth > 48 {
            return Err(CoreError::protocol("Safety expression nesting exceeds 48"));
        }
        match self {
            Self::Frame { .. }
            | Self::Call { .. }
            | Self::Parameter { .. }
            | Self::Capture { .. } => {
                return Err(CoreError::protocol(
                    "Operator references require safety IR v2",
                ));
            }
            Self::UnmatchedCase { location } => {
                if location.is_empty() {
                    return Err(CoreError::protocol("Invalid unmatched CASE location"));
                }
            }
            Self::Prime { argument } => {
                if ctx.phase != 1 {
                    return Err(CoreError::protocol("Prime requires an action context"));
                }
                argument.validate_with(Validation {
                    phase: 2,
                    ..ctx.child()
                })?;
                return Ok(());
            }
            Self::Read { slot, next } => {
                if *slot >= ctx.variables
                    || (ctx.phase == 0 && !*next)
                    || (ctx.phase == 2 && *next)
                    || ctx.phase == 3
                {
                    return Err(CoreError::protocol("Invalid safety variable read"));
                }
            }
            Self::Bound { slot } => {
                if *slot >= ctx.locals {
                    return Err(CoreError::protocol("Unbound quantified variable"));
                }
            }
            Self::Old => {
                if !ctx.old {
                    return Err(CoreError::protocol("Unbound EXCEPT @"));
                }
            }
            Self::Choose { binding, body } => {
                if binding.slot != ctx.locals
                    || ctx.locals >= 40
                    || binding.tuple_size.is_some_and(|size| size > 256)
                {
                    return Err(CoreError::protocol("Invalid CHOOSE variable slot"));
                }
                binding.domain.validate(ctx.child())?;
                body.validate_with(Validation {
                    locals: ctx.locals + 1,
                    ..ctx.child()
                })?;
                return Ok(());
            }
            Self::Forall { bounds, body }
            | Self::Exists { bounds, body }
            | Self::Function { bounds, body }
            | Self::Filter { bounds, body }
            | Self::MapSet { bounds, body } => {
                if bounds.is_empty() || bounds.len() > 40 {
                    return Err(CoreError::protocol("Empty binding list"));
                }
                let mut child = ctx.child();
                for bound in bounds {
                    if bound.slot != child.locals || bound.tuple_size.is_some_and(|size| size > 256)
                    {
                        return Err(CoreError::protocol("Invalid bound variable slot"));
                    }
                    bound.domain.validate(child)?;
                    child.locals += 1;
                }
                body.validate_with(child)?;
                return Ok(());
            }
            Self::Fold {
                accumulator,
                initial,
                collection,
                body,
                ..
            } => {
                if *accumulator != ctx.locals || ctx.locals + 2 > 40 {
                    return Err(CoreError::protocol("Invalid fold variable slot"));
                }
                initial.validate_with(ctx.child())?;
                collection.validate_with(ctx.child())?;
                let mut child = ctx.child();
                child.locals += 2;
                body.validate_with(child)?;
                return Ok(());
            }
            Self::SelectSeq {
                slot,
                sequence,
                body,
            }
            | Self::SortSeq {
                slot,
                sequence,
                body,
            } => {
                let arity = if matches!(self, Self::SortSeq { .. }) {
                    2
                } else {
                    1
                };
                if *slot != ctx.locals || ctx.locals + arity > 40 {
                    return Err(CoreError::protocol(
                        "Invalid sequence callback variable slot",
                    ));
                }
                sequence.validate_with(ctx.child())?;
                body.validate_with(Validation {
                    locals: ctx.locals + arity,
                    ..ctx.child()
                })?;
                return Ok(());
            }
            Self::Update { target, updates } => {
                target.validate_with(ctx.child())?;
                for update in updates {
                    if update.path.is_empty() || update.path.len() > 48 {
                        return Err(CoreError::protocol("Empty EXCEPT path"));
                    }
                    for part in &update.path {
                        part.validate_with(ctx.child())?;
                    }
                    update.value.validate_with(Validation {
                        old: true,
                        ..ctx.child()
                    })?;
                }
                return Ok(());
            }
            Self::Enabled {
                branches,
                subscript,
            } => {
                if ctx.phase == 3 {
                    return Err(CoreError::protocol("ENABLED is not a constant"));
                }
                validate_branches(branches, ctx.variables, 1, ctx.locals)?;
                if let Some(subscript) = subscript {
                    subscript.validate_with(Validation {
                        phase: 2,
                        ..ctx.child()
                    })?;
                }
                return Ok(());
            }
            _ => {}
        }
        for child in self.children() {
            child.validate_with(ctx.child())?;
        }
        Ok(())
    }
    #[inline(always)]
    pub(crate) fn eval<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        if ctx.nesting_depth() >= RECURSIVE_DEPTH_LIMIT {
            let mut checked = ctx;
            checked.descend(arena)?;
        }
        match self {
            Self::Literal { value } => Ok(*value),
            Self::Read { slot, next } => {
                arena.reads_next |= *next || ctx.prime;
                if !*next && !ctx.prime {
                    arena.state_reads |= 1u64.checked_shl(*slot as u32).unwrap_or(u64::MAX);
                }
                ctx.read(*slot, *next)
            }
            Self::Bound { slot } => ctx
                .locals
                .get(*slot)
                .copied()
                .ok_or_else(|| CoreError::protocol("Unbound quantified variable")),
            Self::Old => ctx
                .old
                .ok_or_else(|| CoreError::protocol("Unbound EXCEPT @")),
            _ => self.eval_nonleaf(ctx, arena),
        }
    }
    #[inline(never)]
    fn eval_nonleaf<'p>(
        &'p self,
        mut ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        ctx.descend(arena)?;
        match self {
            Self::Prime { .. }
            | Self::Not { .. }
            | Self::Neg { .. }
            | Self::Add { .. }
            | Self::Sub { .. }
            | Self::Mul { .. }
            | Self::Div { .. }
            | Self::Mod { .. }
            | Self::Pow { .. }
            | Self::Eq { .. }
            | Self::Ne { .. }
            | Self::Lt { .. }
            | Self::Le { .. }
            | Self::Gt { .. }
            | Self::Ge { .. }
            | Self::And { .. }
            | Self::Or { .. }
            | Self::Implies { .. }
            | Self::If { .. }
            | Self::In { .. } => self.eval_scalar_operator(ctx, arena),
            Self::Call {
                definition,
                arguments,
                captures,
            } if arguments.is_empty() && captures.is_empty() && ctx.reuse && !ctx.prime => {
                self.eval_closed_nullary_call(*definition, ctx, arena)
            }
            Self::Frame { .. }
            | Self::Call { .. }
            | Self::Parameter { .. }
            | Self::Capture { .. } => self.eval_reference(ctx, arena, Self::eval),
            Self::Enabled { .. } => self.eval_enabled(ctx, arena),
            _ => self.eval_operator(ctx, arena),
        }
    }

    #[inline(never)]
    fn eval_closed_nullary_call<'p>(
        &'p self,
        definition: usize,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        if arena.definitions.get(definition).is_some_and(|definition| {
            !definition.recursive
                && matches!(&definition.body, DefinitionBody::Expression(body)
                        if !matches!(body, Expression::Literal { .. } | Expression::Data { .. }))
        }) && arena
            .metadata
            .as_ref()
            .is_some_and(|metadata| metadata.is_closed_definition(definition))
        {
            if let Some(recorded) = arena.nullary_values.get(&definition).copied()
                && recorded.covers(ctx)
            {
                arena.tick()?;
                return Ok(recorded.value);
            }
            let outer = std::mem::replace(&mut arena.reads_next, false);
            let result = self.eval_reference(ctx, arena, Self::eval);
            let reads_next = arena.reads_next;
            arena.reads_next |= outer;
            let value = result?;
            if !reads_next && arena.node_count(value) <= MEMO_NODE_LIMIT {
                if arena.last_scalar != Some(definition) {
                    arena.memo_epoch += 1;
                    arena.last_scalar = Some(definition);
                }
                arena
                    .nullary_values
                    .insert(definition, ClosedValue::at(value, ctx));
                arena.recorded_closed = true;
            }
            return Ok(value);
        }
        self.eval_reference(ctx, arena, Self::eval)
    }

    fn eval_reference<'p, T: Reusable>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
        evaluate: Evaluate<'p, T>,
    ) -> Result<T, CoreError> {
        match self {
            Self::Frame {
                arguments,
                captures,
                body,
                ..
            } => {
                arena.consume(1)?;
                let frame = CallFrame::new(arguments, captures, ctx);
                evaluate(
                    body,
                    EvalContext {
                        locals: &[],
                        frame: Some(&frame),
                        old: None,
                        ..ctx
                    },
                    arena,
                )
            }
            Self::Call {
                definition: id,
                arguments,
                captures,
            } => {
                arena.consume(1)?;
                let definition = arena
                    .definitions
                    .get(*id)
                    .ok_or_else(|| CoreError::protocol("Unknown safety definition"))?;
                let DefinitionBody::Expression(body) = &definition.body else {
                    return Err(CoreError::protocol("Invalid safety call body kind"));
                };
                let recursive = ctx.recursive || definition.recursive;
                if arguments.is_empty()
                    && !captures.is_empty()
                    && ctx.reuse
                    && !ctx.prime
                    && !definition.recursive
                {
                    let call = CallSite {
                        arguments,
                        captures,
                        body,
                        recursive,
                    };
                    return eval_let_call(*id, call, ctx, arena, evaluate);
                }
                let frame = CallFrame::new(arguments, captures, ctx);
                evaluate(
                    body,
                    EvalContext {
                        recursive,
                        locals: &[],
                        frame: Some(&frame),
                        old: None,
                        ..ctx
                    },
                    arena,
                )
            }
            Self::Parameter { slot } => {
                evaluate_forwarded(Reference::argument(*slot), ctx, arena, evaluate)
            }
            Self::Capture { slot } => {
                evaluate_forwarded(Reference::capture(*slot), ctx, arena, evaluate)
            }
            _ => Err(CoreError::protocol("Expected a lexical reference")),
        }
    }

    fn eval_scalar_operator<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        Ok(match self {
            Self::Prime { argument } => argument.eval(EvalContext { prime: true, ..ctx }, arena)?,
            Self::Not { argument } => Scalar::Bool(!argument.eval(ctx, arena)?.boolean()?),
            Self::Neg { .. } => return self.eval_neg(ctx, arena),
            Self::Add { .. } | Self::Sub { .. } | Self::Mul { .. } => {
                return self.eval_arithmetic(ctx, arena);
            }
            Self::Div { .. } => return self.eval_div(ctx, arena),
            Self::Mod { .. } => return self.eval_mod(ctx, arena),
            Self::Pow { .. } => return self.eval_pow(ctx, arena),
            Self::Eq { .. } | Self::Ne { .. } => return self.eval_equality(ctx, arena),
            Self::Lt { .. } | Self::Le { .. } | Self::Gt { .. } | Self::Ge { .. } => {
                return self.eval_comparison(ctx, arena);
            }
            Self::And { left, .. } if matches!(**left, Self::And { .. }) => {
                return self.eval_junction(Junction::And, ctx, arena);
            }
            Self::Or { left, .. } if matches!(**left, Self::Or { .. }) => {
                return self.eval_junction(Junction::Or, ctx, arena);
            }
            Self::And { .. } => return self.eval_and(ctx, arena),
            Self::Or { .. } => return self.eval_or(ctx, arena),
            Self::Implies { .. } => return self.eval_implies(ctx, arena),
            Self::If { .. } => return self.eval_if(ctx, arena),
            Self::In { .. } => return self.eval_in(ctx, arena),
            _ => return Err(CoreError::protocol("Expected a scalar operator")),
        })
    }
    #[inline]
    fn eval_neg<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Neg { argument } = self else {
            return Err(CoreError::protocol("Expected neg"));
        };
        Ok(Scalar::Int(
            argument
                .eval(ctx, arena)?
                .integer()?
                .checked_neg()
                .ok_or_else(|| CoreError::protocol("Safety integer overflow"))?,
        ))
    }
    #[inline]
    fn eval_arithmetic<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let (Self::Add { left, right } | Self::Sub { left, right } | Self::Mul { left, right }) =
            self
        else {
            return Err(CoreError::protocol("Expected an arithmetic operator"));
        };
        #[cfg(test)]
        crate::safety_definition_tests::repeated_successors::count();
        Ok({
            let left = left.eval(ctx, arena)?.integer()?;
            let right = right.eval(ctx, arena)?.integer()?;
            Scalar::Int(
                match self {
                    Self::Add { .. } => left.checked_add(right),
                    Self::Sub { .. } => left.checked_sub(right),
                    _ => left.checked_mul(right),
                }
                .ok_or_else(|| CoreError::protocol("Safety integer overflow"))?,
            )
        })
    }
    #[inline]
    fn eval_div<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Div { left, right } = self else {
            return Err(CoreError::protocol("Expected div"));
        };
        Ok({
            let left = left.eval(ctx, arena)?.integer()?;
            let right = right.eval(ctx, arena)?.integer()?;
            if right == 0 {
                return Err(CoreError::protocol("Integer division by zero"));
            }
            let quotient = left
                .checked_div(right)
                .ok_or_else(|| CoreError::protocol("Safety integer overflow"))?;
            Scalar::Int(if left % right != 0 && (left < 0) != (right < 0) {
                quotient - 1
            } else {
                quotient
            })
        })
    }
    #[inline]
    fn eval_mod<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Mod { left, right } = self else {
            return Err(CoreError::protocol("Expected mod"));
        };
        Ok({
            let left = left.eval(ctx, arena)?.integer()?;
            let right = right.eval(ctx, arena)?.integer()?;
            if right <= 0 {
                return Err(CoreError::protocol("Modulo requires a positive divisor"));
            }
            Scalar::Int(left.rem_euclid(right))
        })
    }
    #[inline]
    fn eval_pow<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Pow { left, right } = self else {
            return Err(CoreError::protocol("Expected pow"));
        };
        Ok({
            let left = left.eval(ctx, arena)?.integer()?;
            let right = right.eval(ctx, arena)?.integer()?;
            if right < 0 {
                return Err(CoreError::protocol("Power requires a natural exponent"));
            }
            if left == 0 && right == 0 {
                return Err(CoreError::protocol("Undefined 0^0"));
            }
            Scalar::Int(
                left.checked_pow(right as u32)
                    .ok_or_else(|| CoreError::protocol("Safety integer overflow"))?,
            )
        })
    }
    #[inline]
    fn eval_equality<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let (Self::Eq { left, right } | Self::Ne { left, right }) = self else {
            return Err(CoreError::protocol("Expected an equality"));
        };
        Ok({
            let left = left.eval(ctx, arena)?;
            let right = right.eval(ctx, arena)?;
            Scalar::Bool(arena.equal(left, right)? == matches!(self, Self::Eq { .. }))
        })
    }
    #[inline]
    fn eval_comparison<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let (Self::Lt { left, right }
        | Self::Le { left, right }
        | Self::Gt { left, right }
        | Self::Ge { left, right }) = self
        else {
            return Err(CoreError::protocol("Expected a comparison"));
        };
        Ok({
            let left = left.eval(ctx, arena)?.integer()?;
            let right = right.eval(ctx, arena)?.integer()?;
            Scalar::Bool(match self {
                Self::Lt { .. } => left < right,
                Self::Le { .. } => left <= right,
                Self::Gt { .. } => left > right,
                _ => left >= right,
            })
        })
    }
    #[inline]
    fn eval_and<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::And { left, right } = self else {
            return Err(CoreError::protocol("Expected and"));
        };
        Ok(Scalar::Bool(
            left.eval(ctx, arena)?.boolean()? && right.eval(ctx, arena)?.boolean()?,
        ))
    }
    #[inline]
    fn eval_or<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Or { left, right } = self else {
            return Err(CoreError::protocol("Expected or"));
        };
        Ok(Scalar::Bool(
            left.eval(ctx, arena)?.boolean()? || right.eval(ctx, arena)?.boolean()?,
        ))
    }
    #[inline]
    fn eval_implies<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Implies { left, right } = self else {
            return Err(CoreError::protocol("Expected implies"));
        };
        Ok(Scalar::Bool(
            !left.eval(ctx, arena)?.boolean()? || right.eval(ctx, arena)?.boolean()?,
        ))
    }
    fn repeated_domain_test(&self) -> Option<(usize, &[Expression], &Expression)> {
        let Self::In {
            value,
            domain: Domain::Value { value: set },
        } = self
        else {
            return None;
        };
        if !matches!(
            value.as_ref(),
            Self::Data {
                value: crate::Value::String(_)
            }
        ) {
            return None;
        }
        let Self::Domain { argument } = set.as_ref() else {
            return None;
        };
        let Self::Call {
            definition,
            arguments,
            captures,
        } = argument.as_ref()
        else {
            return None;
        };
        if arguments.is_empty() && matches!(captures.as_slice(), [Self::Parameter { .. }]) {
            Some((*definition, captures, value))
        } else {
            None
        }
    }

    fn stored_domain_key<'p>(
        definition: usize,
        captures: &[Expression],
        ctx: EvalContext<'_, 'p>,
        arena: &Arena<'p>,
    ) -> Option<Scalar> {
        if !ctx.reuse
            || ctx.prime
            || ctx.recursive
            || arena.metadata.is_none()
            || arena.definitions.get(definition)?.recursive
        {
            return None;
        }
        let request = let_request::<lazy::FunctionValue<'p>>(definition, captures, ctx)?;
        let rows = request.place.rows.borrow();
        let row = rows.as_ref()?.iter().find(|row| row.id == request.id)?;
        if row.key != request.key {
            return None;
        }
        let key = match &row.state {
            RowState::Function(lazy::FlatFunction::Scalar(value)) => {
                arena.sole_key(*value).ok()??
            }
            RowState::Function(lazy::FlatFunction::Composite(entries)) => {
                let [(key, _)] = entries.as_slice() else {
                    return None;
                };
                *key
            }
            _ => return None,
        };
        arena.text(key).map(|_| key)
    }

    fn select_alternative<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<&'p Self, CoreError> {
        let mut node = self;
        while let Self::If {
            condition,
            consequent,
            alternative,
        } = node
        {
            if condition.eval(ctx, arena)?.boolean()? {
                return Ok(consequent);
            }
            node = alternative;
            if matches!(node, Self::If { .. })
                && let Some((definition, captures, _)) = condition.repeated_domain_test()
                && let Some(key) = Self::stored_domain_key(definition, captures, ctx, arena)
            {
                let mut nested = ctx;
                nested.descend(arena)?;
                while let Self::If {
                    condition,
                    consequent,
                    alternative,
                } = node
                    && let Some((next, arguments, literal)) = condition.repeated_domain_test()
                    && definition == next
                    && captures == arguments
                {
                    let value = literal.eval(nested, arena)?;
                    arena.tick()?;
                    if arena.equal(value, key)? {
                        return Ok(consequent);
                    }
                    node = alternative;
                }
            }
        }
        Ok(node)
    }

    #[inline]
    fn eval_if<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        self.select_alternative(ctx, arena)?.eval(ctx, arena)
    }
    #[inline]
    fn eval_in<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::In { value, domain } = self else {
            return Err(CoreError::protocol("Expected in"));
        };
        Ok({
            let value = value.eval(ctx, arena)?;
            Scalar::Bool(domain.contains(value, ctx, arena)?)
        })
    }
    #[inline(never)]
    fn eval_junction<'p>(
        &'p self,
        junction: Junction,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let decisive = junction == Junction::Or;
        let mut result = !decisive;
        junction.visit_terms(self, |term, _| {
            if term.eval(ctx, arena)?.boolean()? == decisive {
                result = decisive;
                Ok(false)
            } else {
                Ok(true)
            }
        })?;
        Ok(Scalar::Bool(result))
    }
    fn eval_enabled<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let old = if arena.metadata.is_some() || !arena.definitions.is_empty() {
            ctx.old
        } else {
            None
        };
        Ok(match self {
            Self::Enabled {
                branches,
                subscript,
            } => {
                arena.state_reads = u64::MAX;
                let current = if ctx.current.is_empty() || ctx.prime {
                    arena.reads_next = true;
                    ctx.next
                        .iter()
                        .map(|value| {
                            value.ok_or_else(|| {
                                CoreError::protocol("ENABLED requires assigned initial variables")
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?
                } else {
                    ctx.current.to_vec()
                };
                let mut enabled = false;
                for branch in branches {
                    let mut next = vec![None; current.len()];
                    visit_branch(
                        branch,
                        0,
                        EvalContext {
                            current: &current,
                            next: &[],
                            locals: ctx.locals,
                            old,
                            prime: false,
                            frame: ctx.frame,
                            evaluation_depth: ctx.evaluation_depth,
                            forwarded: ctx.forwarded,
                            recursive: ctx.recursive,
                            reuse: false,
                        },
                        &mut next,
                        arena,
                        &mut |next, arena| {
                            if let Some(subscript) = subscript {
                                let context = EvalContext {
                                    locals: ctx.locals,
                                    frame: ctx.frame,
                                    evaluation_depth: ctx.evaluation_depth.saturating_add(
                                        u16::try_from(branch.steps.len() + 1).unwrap_or(u16::MAX),
                                    ),
                                    forwarded: ctx.forwarded,
                                    old,
                                    recursive: ctx.recursive,
                                    reuse: false,
                                    ..EvalContext::new(&current, next)
                                };
                                let before = subscript.eval(context, arena)?;
                                let after = subscript.eval(
                                    EvalContext {
                                        prime: true,
                                        ..context
                                    },
                                    arena,
                                )?;
                                if arena.equal(before, after)? {
                                    return Ok(false);
                                }
                            }
                            enabled = true;
                            Ok(true)
                        },
                    )?;
                    if enabled {
                        break;
                    }
                }
                Scalar::Bool(enabled)
            }
            _ => return Err(CoreError::protocol("Expected ENABLED")),
        })
    }
    #[inline(never)]
    fn eval_operator<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        Ok(match self {
            Self::Literal { .. } | Self::Read { .. } | Self::Bound { .. } | Self::Old => {
                return self.eval(ctx, arena);
            }
            Self::Frame { .. }
            | Self::Call { .. }
            | Self::Parameter { .. }
            | Self::Capture { .. } => {
                return self.eval_reference(ctx, arena, Self::eval);
            }
            Self::Data { value } => arena.data_expression(self, value)?,
            Self::Assert { .. } => return self.eval_assert(ctx, arena),
            Self::UnmatchedCase { .. } => return self.eval_unmatched_case(ctx, arena),
            Self::Prime { .. }
            | Self::Not { .. }
            | Self::Neg { .. }
            | Self::Add { .. }
            | Self::Sub { .. }
            | Self::Mul { .. }
            | Self::Div { .. }
            | Self::Mod { .. }
            | Self::Pow { .. }
            | Self::Eq { .. }
            | Self::Ne { .. }
            | Self::Lt { .. }
            | Self::Le { .. }
            | Self::Gt { .. }
            | Self::Ge { .. }
            | Self::And { .. }
            | Self::Or { .. }
            | Self::Implies { .. }
            | Self::If { .. }
            | Self::In { .. } => self.eval_scalar_operator(ctx, arena)?,
            Self::Set { .. } | Self::Tuple { .. } => return self.eval_set_or_tuple(ctx, arena),
            Self::Record { .. } => return self.eval_record(ctx, arena),
            Self::At { .. } => return self.eval_at(ctx, arena),
            Self::Update { .. } => return self.eval_update(ctx, arena),
            Self::Forall { .. } | Self::Exists { .. } => return self.eval_quantifier(ctx, arena),
            Self::Choose { .. } => return self.eval_choose(ctx, arena),
            Self::Function { .. } | Self::Filter { .. } | Self::MapSet { .. } => {
                return self.eval_comprehension(ctx, arena);
            }
            Self::Fold { .. } => return self.eval_fold(ctx, arena),
            Self::SelectSeq { .. } => return self.eval_select_seq(ctx, arena),
            Self::SortSeq { .. } => return self.eval_sort_seq(ctx, arena),
            Self::Domain { .. } => return self.eval_domain(ctx, arena),
            Self::VariantTag { .. } => return self.eval_variant_tag(ctx, arena),
            Self::Cardinality { .. } => return self.eval_cardinality(ctx, arena),
            Self::Len { .. } | Self::Head { .. } | Self::Tail { .. } => {
                return self.eval_len_head_tail(ctx, arena);
            }
            Self::Append { .. } | Self::Concat { .. } => {
                return self.eval_append_or_concat(ctx, arena);
            }
            Self::Subseq { .. } => return self.eval_subseq(ctx, arena),
            Self::Cup { .. }
            | Self::Cap { .. }
            | Self::Difference { .. }
            | Self::SubsetEq { .. } => return self.eval_set_operator(ctx, arena),
            Self::Union { .. } => return self.eval_union(ctx, arena),
            Self::Powerset { .. } => return self.eval_powerset(ctx, arena),
            Self::FunctionSet { .. } => return self.eval_function_set(ctx, arena),
            Self::RecordSet { .. } => return self.eval_record_set(ctx, arena),
            Self::FunctionIn { .. } => return self.eval_function_in(ctx, arena),
            Self::SequenceIn { .. } => return self.eval_sequence_in(ctx, arena),
            Self::SequenceSet { .. } => {
                return Err(CoreError::protocol("Sequence sets cannot be enumerated"));
            }
            Self::Interval { lower, upper } => {
                let lower = lower.eval(ctx, arena)?.integer()?;
                let upper = upper.eval(ctx, arena)?.integer()?;
                let values = interval_values(lower, upper, arena)?.collect();
                arena.set(values)?
            }
            Self::Enabled { .. } => self.eval_enabled(ctx, arena)?,
        })
    }
    #[inline]
    fn eval_assert<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Assert { condition, message } = self else {
            return Err(CoreError::protocol("Expected assert"));
        };
        Ok({
            let condition = condition.eval(ctx, arena)?;
            let message = message.eval(ctx, arena)?;
            if condition != Scalar::Bool(true) {
                return Err(CoreError::protocol(&format!(
                    "TLC assertion failed: {:?}",
                    arena.portable(message)?
                )));
            }
            Scalar::Bool(true)
        })
    }
    #[inline]
    fn eval_unmatched_case<'p>(
        &'p self,
        _ctx: EvalContext<'_, 'p>,
        _arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::UnmatchedCase { location } = self else {
            return Err(CoreError::protocol("Expected unmatched case"));
        };
        Err(CoreError::protocol(&format!(
            "Attempted to evaluate a CASE with no conditions true at {location}"
        )))
    }
    #[inline]
    fn eval_set_or_tuple<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let (Self::Set { values } | Self::Tuple { values }) = self else {
            return Err(CoreError::protocol("Expected a set or tuple"));
        };
        #[cfg(test)]
        crate::safety_definition_tests::guarded_candidates::count();
        Ok({
            let mut result = Vec::with_capacity(values.len());
            for value in values {
                arena.tick()?;
                result.push(value.eval(ctx, arena)?);
            }
            if matches!(self, Self::Set { .. }) {
                arena.set(result)?
            } else {
                arena.tuple(result)?
            }
        })
    }
    #[inline]
    fn eval_record<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Record { fields } = self else {
            return Err(CoreError::protocol("Expected record"));
        };
        Ok({
            let mut result = Vec::with_capacity(fields.len());
            for (name, value) in fields {
                arena.tick()?;
                let name = arena.string_ref(name)?;
                let value = value.eval(ctx, arena)?;
                result.push((name, value));
            }
            arena.function(result)?
        })
    }
    #[inline]
    fn eval_at<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::At { target, key } = self else {
            return Err(CoreError::protocol("Expected at"));
        };
        Ok({
            if arena.metadata.is_some() {
                let target = target.eval_function(ctx, arena)?;
                let key = key.eval(ctx, arena)?;
                return target.at(key, arena);
            }
            let target = target.eval(ctx, arena)?;
            let key = key.eval(ctx, arena)?;
            arena.at(target, key)?
        })
    }
    #[inline]
    fn eval_update<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Update { target, updates } = self else {
            return Err(CoreError::protocol("Expected update"));
        };
        Ok({
            let mut result = target.eval(ctx, arena)?;
            for update in updates {
                arena.tick()?;
                let path = update
                    .path
                    .iter()
                    .map(|part| part.eval(ctx, arena))
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(old) = arena.path(result, &path)? {
                    let value = update.value.eval(
                        EvalContext {
                            old: Some(old),
                            ..ctx
                        },
                        arena,
                    )?;
                    result = arena.replace(result, &path, value)?;
                }
            }
            result
        })
    }
    #[inline]
    fn eval_quantifier<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let (Self::Forall { bounds, body } | Self::Exists { bounds, body }) = self else {
            return Err(CoreError::protocol("Expected a quantifier"));
        };
        Ok({
            let forall = matches!(self, Self::Forall { .. });
            let mut result = forall;
            visit_bindings(bounds, 0, ctx, arena, &mut |ctx, arena| {
                let value = body.eval(ctx, arena)?.boolean()?;
                if value != forall {
                    result = value;
                    Ok(false)
                } else {
                    Ok(true)
                }
            })?;
            Scalar::Bool(result)
        })
    }
    #[inline]
    fn eval_choose<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Choose { binding, body } = self else {
            return Err(CoreError::protocol("Expected choose"));
        };
        Ok({
            let mut selected = None;
            let uncertain = || {
                CoreError::protocol(
                    "Unsupported TLA input: CHOOSE order for strings or records requires TLC intern IDs absent from the IR",
                )
            };
            visit_bindings(
                std::slice::from_ref(binding),
                0,
                ctx,
                arena,
                &mut |bound, arena| {
                    let holds = body.eval(bound, arena).and_then(Scalar::boolean);
                    let holds = match holds {
                        Err(error)
                            if selected.is_some() && matches!(error.code, "protocol" | "value") =>
                        {
                            return Err(uncertain());
                        }
                        result => result?,
                    };
                    if !holds {
                        return Ok(true);
                    }
                    if selected.is_some() {
                        return Err(uncertain());
                    }
                    let value = bound.locals[binding.slot];
                    selected = Some(value);
                    // Without intern-sensitive data in the first witness, its
                    // comparison with other candidates does not need intern IDs.
                    arena.choose_needs_intern_ids(value)
                },
            )?;
            selected.ok_or_else(|| {
                CoreError::protocol("CHOOSE: no element of the domain satisfied the predicate")
            })?
        })
    }
    #[inline]
    fn eval_comprehension<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let (Self::Function { bounds, body }
        | Self::Filter { bounds, body }
        | Self::MapSet { bounds, body }) = self
        else {
            return Err(CoreError::protocol("Expected a comprehension"));
        };
        #[cfg(all(test, not(target_arch = "wasm32")))]
        crate::safety_definition_tests::argument_sets::count();
        Ok({
            let mut values = vec![];
            let mut entries = vec![];
            visit_bindings(bounds, 0, ctx, arena, &mut |inner, arena| {
                let value = body.eval(inner, arena)?;
                if matches!(self, Self::Function { .. }) {
                    let keys = &inner.locals[ctx.locals.len()..];
                    let key = if keys.len() == 1 {
                        keys[0]
                    } else {
                        arena.tuple(keys.to_vec())?
                    };
                    entries.push((key, value));
                } else if matches!(self, Self::Filter { .. }) {
                    if value.boolean()? {
                        if bounds.len() != 1 {
                            return Err(CoreError::protocol("Filter requires one bound"));
                        }
                        values.push(inner.locals[ctx.locals.len()]);
                    }
                } else {
                    values.push(value);
                }
                Ok(true)
            })?;
            if matches!(self, Self::Function { .. }) {
                arena.function(entries)?
            } else {
                arena.set(values)?
            }
        })
    }
    #[inline]
    fn eval_fold<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Fold {
            accumulator,
            initial,
            collection,
            order,
            body,
        } = self
        else {
            return Err(CoreError::protocol("Expected fold"));
        };
        Ok({
            if *accumulator != ctx.locals.len() {
                return Err(CoreError::protocol("Invalid fold variable slot"));
            }
            let selector = matches!(order, FoldOrder::SetMembers)
                && matches!(
                    arena.fold_independence(self),
                    OrderIndependence::Selector | OrderIndependence::Reset
                );
            let initial_value = (!selector).then(|| initial.eval(ctx, arena)).transpose()?;
            let source = collection.eval(ctx, arena)?;
            if matches!(order, FoldOrder::SequenceLeft)
                && let Some(initial) = initial_value
                && let Some(key) = FoldInput::for_call(body, initial, source, ctx, arena)
            {
                return key.evaluate(body, ctx, arena);
            }
            let (elements, replacement) = match order {
                FoldOrder::SetMembers => {
                    let found = arena.fold_members(source, self)?;
                    match found.acceptance {
                        FoldAcceptance::Plain if selector => {
                            return Self::eval_selector_fold(
                                body,
                                &found.members,
                                initial,
                                None,
                                ctx,
                                arena,
                            );
                        }
                        FoldAcceptance::Plain => (found.members, None),
                        FoldAcceptance::Union { refusal } => (found.members, Some(refusal)),
                        FoldAcceptance::Aggregate { refusal } => {
                            let mut current =
                                initial_value.expect("aggregation evaluates its initial value");
                            let mut locals = ctx.locals.to_vec();
                            for element in found.members {
                                arena.tick()?;
                                locals.extend([current, element]);
                                let at = EvalContext {
                                    locals: &locals,
                                    ..ctx
                                };
                                current = body
                                    .eval_aggregate(
                                        current,
                                        AccumulatorReference::Bound(*accumulator),
                                        at,
                                        arena,
                                    )
                                    .map_err(|error| {
                                        if passes_through_selector(&error) {
                                            error
                                        } else {
                                            CoreError::protocol(refusal)
                                        }
                                    })?;
                                locals.truncate(*accumulator);
                            }
                            return Ok(current);
                        }
                        FoldAcceptance::Selector { refusal } => {
                            return Self::eval_selector_fold(
                                body,
                                &found.members,
                                initial,
                                Some(refusal),
                                ctx,
                                arena,
                            );
                        }
                    }
                }
                FoldOrder::SequenceLeft => (arena.sequence(source)?, None),
            };
            let result = initial_value.expect("non-selector fold evaluates its initial value");
            body.fold_elements(result, elements, replacement, ctx, arena)?
        })
    }
    fn fold_elements<'p>(
        &'p self,
        mut result: Scalar,
        elements: Vec<Scalar>,
        replacement: Option<&'static str>,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let mut locals = ctx.locals.to_vec();
        for element in elements {
            arena.tick()?;
            locals.push(result);
            locals.push(element);
            result = self
                .eval(
                    EvalContext {
                        locals: &locals,
                        ..ctx
                    },
                    arena,
                )
                .map_err(|error| match replacement {
                    Some(message)
                        if error.code != "budget"
                            && error.code != "evaluation-budget"
                            && !error.message.starts_with("Unsupported TLA input") =>
                    {
                        CoreError::protocol(message)
                    }
                    _ => error,
                })?;
            locals.truncate(ctx.locals.len());
        }
        if let Some(message) = replacement {
            arena.require_comparable_members(result, message)?;
        }
        Ok(result)
    }
    fn eval_aggregate<'p>(
        &'p self,
        current: Scalar,
        reference: AccumulatorReference,
        mut ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        ctx.descend(arena)?;
        if let Self::Call {
            definition,
            arguments,
            captures,
        } = self
        {
            let references = callee_references(arguments, captures, &[reference])
                .ok_or_else(|| CoreError::protocol("Invalid aggregate fold call"))?;
            let [reference] = references.as_slice() else {
                return Err(CoreError::protocol("Invalid aggregate fold references"));
            };
            arena.tick()?;
            let definition = &arena.definitions[*definition];
            let DefinitionBody::Expression(body) = &definition.body else {
                return Err(CoreError::protocol("Invalid aggregate fold body"));
            };
            let frame = CallFrame::new(arguments, captures, ctx);
            return body.eval_aggregate(
                current,
                *reference,
                EvalContext {
                    locals: &[],
                    frame: Some(&frame),
                    old: None,
                    recursive: ctx.recursive || definition.recursive,
                    ..ctx
                },
                arena,
            );
        }
        let operation = aggregate(self, reference)
            .ok_or_else(|| CoreError::protocol("Unsupported aggregate fold body"))?;
        match operation {
            Aggregate::Count { guard, amount } => {
                if !guard.eval(ctx, arena)?.boolean()? {
                    return Ok(current);
                }
                current
                    .integer()?
                    .checked_add(amount)
                    .map(Scalar::Int)
                    .ok_or_else(|| CoreError::protocol("Integer overflow"))
            }
            Aggregate::Boolean { and, term } => {
                // Validate every contribution even after the accumulated Boolean
                // could short circuit. Unknown TLC order could evaluate it first.
                let left = current.boolean()?;
                let right = term.eval(ctx, arena)?.boolean()?;
                Ok(Scalar::Bool(if and {
                    left && right
                } else {
                    left || right
                }))
            }
            Aggregate::Extremum {
                maximum,
                guard,
                score,
            } => {
                if let Some(guard) = guard
                    && !guard.eval(ctx, arena)?.boolean()?
                {
                    return Ok(current);
                }
                let previous = current.integer()?;
                let next = score.eval(ctx, arena)?.integer()?;
                Ok(Scalar::Int(if maximum {
                    previous.max(next)
                } else {
                    previous.min(next)
                }))
            }
        }
    }
    fn eval_selector_fold<'p>(
        body: &'p Expression,
        elements: &[Scalar],
        initial: &'p Expression,
        refusal: Option<&'static str>,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let accumulator = ctx.locals.len();
        let references = [AccumulatorReference::Bound(accumulator)];
        let mut result = None;
        let mut selection = Selection::NoneSelected;
        let mut locals = ctx.locals.to_vec();
        // The last selected element overwrites the earlier result. Only
        // compare earlier selectors if TLC's element order is ambiguous.
        for element in elements.iter().rev() {
            arena.tick()?;
            locals.push(Scalar::Bool(false)); // No selected route reads the accumulator.
            locals.push(*element);
            let route = body.eval_route(
                EvalContext {
                    locals: &locals,
                    ..ctx
                },
                arena,
                &references,
                result.is_none(),
            );
            locals.truncate(accumulator);
            match route {
                Ok(Route::Kept) => {}
                Ok(Route::Selected(value)) => {
                    let Some(refusal) = refusal else {
                        return Ok(value.expect("first selected route evaluates its result"));
                    };
                    selection = arena.advance_selection(selection, *element)?;
                    if matches!(selection, Selection::Refused) {
                        return Err(CoreError::protocol(refusal));
                    }
                    if value.is_some() {
                        result = value;
                    }
                }
                Err(error) => {
                    return Err(match refusal {
                        Some(refusal) if !passes_through_selector(&error) => {
                            CoreError::protocol(refusal)
                        }
                        _ => error,
                    });
                }
            }
        }
        match result {
            Some(value) => Ok(value),
            None => initial.eval(ctx, arena),
        }
    }
    fn eval_route<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
        references: &[AccumulatorReference],
        evaluate_selected: bool,
    ) -> Result<Route, CoreError> {
        if references.iter().any(|reference| reference.is(self)) {
            return Ok(Route::Kept);
        }
        let routed = matches!(self, Self::If { .. })
            || (matches!(self, Self::Call { .. }) && mentions(self, references));
        if !routed {
            return evaluate_selected
                .then(|| self.eval(ctx, arena))
                .transpose()
                .map(Route::Selected);
        }
        let mut ctx = ctx;
        if ctx.nesting_depth() >= RECURSIVE_DEPTH_LIMIT {
            let mut checked = ctx;
            checked.descend(arena)?;
        }
        ctx.descend(arena)?;
        match self {
            Self::Call {
                definition,
                arguments,
                captures,
            } => {
                arena.consume(1)?;
                let callee = callee_references(arguments, captures, references)
                    .ok_or_else(|| CoreError::protocol("Invalid fold selector call"))?;
                let definition = arena
                    .definitions
                    .get(*definition)
                    .ok_or_else(|| CoreError::protocol("Unknown safety definition"))?;
                let frame = CallFrame::new(arguments, captures, ctx);
                let DefinitionBody::Expression(body) = &definition.body else {
                    return Err(CoreError::protocol("Invalid safety call body kind"));
                };
                body.eval_route(
                    EvalContext {
                        recursive: ctx.recursive || definition.recursive,
                        locals: &[],
                        frame: Some(&frame),
                        old: None,
                        ..ctx
                    },
                    arena,
                    &callee,
                    evaluate_selected,
                )
            }
            _ => {
                let mut node = self;
                while let Self::If {
                    condition,
                    consequent,
                    alternative,
                } = node
                {
                    if condition.eval(ctx, arena)?.boolean()? {
                        return consequent.eval_route(ctx, arena, references, evaluate_selected);
                    }
                    node = alternative;
                }
                node.eval_route(ctx, arena, references, evaluate_selected)
            }
        }
    }
    #[inline]
    fn eval_select_seq<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::SelectSeq {
            slot,
            sequence,
            body,
        } = self
        else {
            return Err(CoreError::protocol("Expected select seq"));
        };
        Ok({
            if *slot != ctx.locals.len() {
                return Err(CoreError::protocol(
                    "Invalid sequence callback variable slot",
                ));
            }
            let source = sequence.eval(ctx, arena)?;
            let elements = arena.sequence(source)?;
            arena.consume(elements.len())?;
            let mut locals = ctx.locals.to_vec();
            locals.push(Scalar::Bool(false));
            let mut selected = vec![];
            for element in elements {
                arena.tick()?;
                locals[*slot] = element;
                if body
                    .eval(
                        EvalContext {
                            locals: &locals,
                            ..ctx
                        },
                        arena,
                    )?
                    .boolean()?
                {
                    selected.push(element);
                }
            }
            arena.tuple(selected)?
        })
    }
    #[inline]
    fn eval_sort_seq<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::SortSeq {
            slot,
            sequence,
            body,
        } = self
        else {
            return Err(CoreError::protocol("Expected sort seq"));
        };
        Ok({
            if *slot != ctx.locals.len() {
                return Err(CoreError::protocol(
                    "Invalid sequence callback variable slot",
                ));
            }
            let source = sequence.eval(ctx, arena)?;
            let mut elements = arena.sequence(source)?;
            arena.consume(elements.len())?;
            let mut locals = ctx.locals.to_vec();
            locals.extend([Scalar::Bool(false); 2]);
            for index in 1..elements.len() {
                arena.tick()?;
                let element = elements[index];
                let mut position = index;
                while position > 0 {
                    arena.tick()?;
                    locals[*slot] = element;
                    locals[*slot + 1] = elements[position - 1];
                    if !body
                        .eval(
                            EvalContext {
                                locals: &locals,
                                ..ctx
                            },
                            arena,
                        )?
                        .boolean()?
                    {
                        break;
                    }
                    elements[position] = elements[position - 1];
                    position -= 1;
                }
                elements[position] = element;
            }
            arena.tuple(elements)?
        })
    }
    #[inline]
    fn eval_domain<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        #[cfg(test)]
        crate::safety_definition_tests::domain_branches::count();
        let Self::Domain { argument } = self else {
            return Err(CoreError::protocol("Expected domain"));
        };
        Ok({
            if arena.metadata.is_some() {
                return argument.eval_function(ctx, arena)?.domain(arena);
            }
            let value = argument.eval(ctx, arena)?;
            arena.domain(value)?
        })
    }
    #[inline]
    fn eval_variant_tag<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::VariantTag { argument } = self else {
            return Err(CoreError::protocol("Expected variant tag"));
        };
        Ok({
            let value = argument.eval(ctx, arena)?;
            match arena.sole_key(value)? {
                Some(key) if arena.text(key).is_some() => key,
                _ => {
                    return Err(CoreError::protocol(
                        "Unsupported TLA input: VariantTag requires a singleton string domain",
                    ));
                }
            }
        })
    }
    #[inline]
    fn eval_cardinality<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Cardinality { argument } = self else {
            return Err(CoreError::protocol("Expected cardinality"));
        };
        Ok({
            let value = argument.eval(ctx, arena)?;
            Scalar::Int(
                i32::try_from(arena.members(value)?.len())
                    .map_err(|_| CoreError::protocol("Set cardinality overflow"))?,
            )
        })
    }
    #[inline]
    fn eval_len_head_tail<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let (Self::Len { argument } | Self::Head { argument } | Self::Tail { argument }) = self
        else {
            return Err(CoreError::protocol("Expected Len, Head or Tail"));
        };
        Ok({
            let value = argument.eval(ctx, arena)?;
            if let Some(text) = arena.text(value) {
                let units = text.encode_utf16().collect::<Vec<_>>();
                return Ok(match self {
                    Self::Len { .. } => Scalar::Int(
                        i32::try_from(units.len())
                            .map_err(|_| CoreError::protocol("String length overflow"))?,
                    ),
                    Self::Head { .. } => {
                        let first = units
                            .first()
                            .ok_or_else(|| CoreError::protocol("Head of an empty string"))?;
                        arena.string_utf16(&[*first])?
                    }
                    _ => {
                        if units.is_empty() {
                            return Err(CoreError::protocol("Tail of an empty string"));
                        }
                        arena.string_utf16(&units[1..])?
                    }
                });
            }
            let mut values = arena.sequence(value)?;
            match self {
                Self::Len { .. } => Scalar::Int(values.len() as i32),
                Self::Head { .. } => *values
                    .first()
                    .ok_or_else(|| CoreError::protocol("Head of an empty sequence"))?,
                _ => {
                    if values.is_empty() {
                        return Err(CoreError::protocol("Tail of an empty sequence"));
                    }
                    values.remove(0);
                    arena.tuple(values)?
                }
            }
        })
    }
    #[inline]
    fn eval_append_or_concat<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let (Self::Append { left, right } | Self::Concat { left, right }) = self else {
            return Err(CoreError::protocol("Expected Append or concatenation"));
        };
        Ok({
            let left = left.eval(ctx, arena)?;
            let right = right.eval(ctx, arena)?;
            if let Some(text) = arena.text(left) {
                let suffix = arena
                    .text(right)
                    .ok_or_else(|| CoreError::protocol("String concatenation requires strings"))?;
                let size = text
                    .len()
                    .checked_add(suffix.len())
                    .ok_or_else(|| CoreError::protocol("String length overflow"))?;
                arena.consume(size)?;
                let text = arena
                    .text(left)
                    .ok_or_else(|| CoreError::protocol("Expected a string"))?;
                let suffix = arena
                    .text(right)
                    .ok_or_else(|| CoreError::protocol("Expected a string"))?;
                let value = format!("{text}{suffix}");
                return arena.string(value);
            }
            let mut values = arena.sequence_values(left)?;
            if matches!(self, Self::Append { .. }) {
                values.push(right);
            } else {
                values.extend(arena.sequence_values(right)?);
            }
            arena.tuple(values)?
        })
    }
    #[inline]
    fn eval_subseq<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Subseq { sequence, from, to } = self else {
            return Err(CoreError::protocol("Expected subseq"));
        };
        Ok({
            let sequence = sequence.eval(ctx, arena)?;
            let from = from.eval(ctx, arena)?.integer()?;
            let to = to.eval(ctx, arena)?.integer()?;
            if let Some(text) = arena.text(sequence) {
                let units = text.encode_utf16().collect::<Vec<_>>();
                if from > to {
                    return arena.string(String::new());
                }
                if from < 1 || to as usize > units.len() {
                    return Err(CoreError::protocol("SubSeq bounds are outside the string"));
                }
                return arena.string_utf16(&units[(from - 1) as usize..to as usize]);
            }
            let values = arena.sequence(sequence)?;
            if from > to {
                arena.tuple(vec![])?
            } else {
                if from < 1 || to as usize > values.len() {
                    return Err(CoreError::protocol(
                        "SubSeq bounds are outside the sequence",
                    ));
                }
                arena.tuple(values[(from - 1) as usize..to as usize].to_vec())?
            }
        })
    }
    #[inline]
    fn eval_set_operator<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let (Self::Cup { left, right }
        | Self::Cap { left, right }
        | Self::Difference { left, right }
        | Self::SubsetEq { left, right }) = self
        else {
            return Err(CoreError::protocol("Expected a set operator"));
        };
        Ok({
            let left = left.eval(ctx, arena)?;
            let right = right.eval(ctx, arena)?;
            let mut result = vec![];
            for value in arena.members(left)? {
                arena.tick()?;
                let contains = arena.contains(value, right)?;
                if matches!(self, Self::SubsetEq { .. }) && !contains {
                    return Ok(Scalar::Bool(false));
                }
                if matches!(self, Self::Cup { .. })
                    || (matches!(self, Self::Cap { .. }) && contains)
                    || (matches!(self, Self::Difference { .. }) && !contains)
                {
                    result.push(value);
                }
            }
            if matches!(self, Self::SubsetEq { .. }) {
                Scalar::Bool(true)
            } else {
                if matches!(self, Self::Cup { .. }) {
                    result.extend(arena.members(right)?);
                }
                arena.set(result)?
            }
        })
    }
    #[inline]
    fn eval_union<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Union { argument } = self else {
            return Err(CoreError::protocol("Expected union"));
        };
        Ok({
            let outer = argument.eval(ctx, arena)?;
            let mut values = vec![];
            for set in arena.members(outer)? {
                arena.tick()?;
                values.extend(arena.members(set)?);
            }
            arena.set(values)?
        })
    }
    #[inline]
    fn eval_powerset<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::Powerset { argument } = self else {
            return Err(CoreError::protocol("Expected powerset"));
        };
        Ok({
            let set = argument.eval(ctx, arena)?;
            let members = arena.members(set)?;
            let mut sets = vec![arena.set(vec![])?];
            for value in members {
                let mut additions = vec![];
                for set in &sets {
                    arena.tick()?;
                    let mut members = arena.members(*set)?;
                    members.push(value);
                    additions.push(arena.set(members)?);
                }
                sets.extend(additions);
            }
            arena.set(sets)?
        })
    }
    #[inline]
    fn eval_function_set<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::FunctionSet { left, right } = self else {
            return Err(CoreError::protocol("Expected function set"));
        };
        Ok({
            let domain = left.eval(ctx, arena)?;
            let range = right.eval(ctx, arena)?;
            let keys = arena.members(domain)?;
            let values = arena.members(range)?;
            let mut functions = vec![];
            enumerate_functions(
                &keys,
                &vec![values.as_slice(); keys.len()],
                arena,
                &mut functions,
            )?;
            arena.set(functions)?
        })
    }
    #[inline]
    fn eval_record_set<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::RecordSet { fields } = self else {
            return Err(CoreError::protocol("Expected record set"));
        };
        Ok({
            let mut keys = vec![];
            let mut ranges = vec![];
            for (name, set) in fields {
                keys.push(arena.string(name.clone())?);
                let set = set.eval(ctx, arena)?;
                ranges.push(arena.members(set)?);
            }
            let mut functions = vec![];
            enumerate_functions(
                &keys,
                &ranges.iter().map(Vec::as_slice).collect::<Vec<_>>(),
                arena,
                &mut functions,
            )?;
            arena.set(functions)?
        })
    }
    #[inline]
    fn eval_function_in<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::FunctionIn { left, right } = self else {
            return Err(CoreError::protocol("Expected function in"));
        };
        Ok({
            let value = left.eval(ctx, arena)?;
            let set = MembershipSet::eval(right, ctx, arena)?;
            Scalar::Bool(set.contains(value, arena)?)
        })
    }
    #[inline]
    fn eval_sequence_in<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let Self::SequenceIn { left, right } = self else {
            return Err(CoreError::protocol("Expected sequence in"));
        };
        Ok({
            let value = left.eval(ctx, arena)?;
            let set = MembershipSet::new(
                MembershipKind::Sequences(MembershipSet::eval(right, ctx, arena)?),
                false,
            );
            Scalar::Bool(set.contains(value, arena)?)
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FoldInput {
    definition: usize,
    initial: Scalar,
    source: Scalar,
    captured: Option<Scalar>,
    depth: u16,
}
#[derive(Default)]
pub(crate) struct SavedFolds {
    values: HashMap<FoldInput, FoldOutput>,
}
#[derive(Clone, Copy)]
struct FoldOutput {
    value: Scalar,
    work: usize,
    epoch: u64,
    stamp: Option<ClosedValue<Scalar>>,
}
impl FoldInput {
    fn for_call(
        body: &Expression,
        initial: Scalar,
        source: Scalar,
        ctx: EvalContext<'_, '_>,
        arena: &Arena<'_>,
    ) -> Option<Self> {
        if !ctx.reuse
            || ctx.recursive
            || ctx.prime
            || ctx.old.is_some()
            || ctx.forwarded != 0
            || ctx.frame.is_some_and(|f| !f.is_empty())
            || arena.metadata.is_none()
            || !arena.allows_local_skip(0)
        {
            return None;
        }
        let Expression::Call {
            definition,
            arguments,
            captures,
        } = body
        else {
            return None;
        };
        let [
            Expression::Bound { slot: left },
            Expression::Bound { slot: right },
        ] = arguments.as_slice()
        else {
            return None;
        };
        if *left != ctx.locals.len()
            || *right != ctx.locals.len() + 1
            || arena.definitions.get(*definition)?.recursive
        {
            return None;
        }
        let captured = match captures.as_slice() {
            [] => None,
            [Expression::Bound { slot }] => Some(*ctx.locals.get(*slot)?),
            _ => return None,
        };
        Some(Self {
            definition: *definition,
            initial,
            source,
            captured,
            depth: ctx.evaluation_depth,
        })
    }
    #[inline(never)]
    fn evaluate<'p>(
        self,
        body: &'p Expression,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, CoreError> {
        let epoch = arena.memo_epoch;
        let stamp = arena.stamp();
        if let Some(hit) = arena.saved_folds.values.get(&self).copied()
            && hit.epoch == epoch
            && hit.stamp == stamp
            && arena.allows_local_skip(hit.work)
        {
            arena.consume(hit.work)?;
            return Ok(hit.value);
        }
        let elements = arena.sequence(self.source)?;
        if elements.is_empty() {
            return Ok(self.initial);
        }
        let old = std::mem::take(&mut arena.state_reads);
        let prime = std::mem::take(&mut arena.reads_next);
        let before = arena.work - arena.registered_work;
        let output = body.fold_elements(self.initial, elements, None, ctx, arena);
        let stable = arena.state_reads == 0
            && !arena.reads_next
            && epoch == arena.memo_epoch
            && stamp == arena.stamp();
        arena.state_reads |= old;
        arena.reads_next |= prime;
        let value = output?;
        if stable
            && arena.saved_folds.values.len() < 32768
            && let Ok(work) = usize::try_from(arena.work - arena.registered_work - before)
        {
            arena.saved_folds.values.insert(
                self,
                FoldOutput {
                    value,
                    work,
                    epoch,
                    stamp,
                },
            );
        }
        Ok(value)
    }
}

#[derive(PartialEq, Eq)]
pub(crate) struct MembershipSet {
    kind: MembershipKind,
    cacheable: bool,
    hash: u64,
}
#[derive(Clone, PartialEq, Eq, Hash)]
enum MembershipKind {
    Finite(Scalar),
    Range {
        lower: i32,
        upper: i32,
        interval: bool,
    },
    Sequences(Arc<MembershipSet>),
    Functions {
        domain: Scalar,
        range: Arc<MembershipSet>,
    },
    Records(Vec<(Scalar, Arc<MembershipSet>)>),
    Subsets(Scalar),
    Binary {
        left: Arc<MembershipSet>,
        right: Arc<MembershipSet>,
        union: bool,
    },
}
fn interval_len(lower: i32, upper: i32) -> u64 {
    (i64::from(upper) - i64::from(lower) + 1).max(0) as u64
}

fn interval_values(lower: i32, upper: i32, arena: &mut Arena) -> Result<Values, CoreError> {
    let len = usize::try_from(interval_len(lower, upper))
        .map_err(|_| CoreError::protocol("Integer interval size overflow"))?;
    arena.consume(len)?;
    Ok(Values::Range(lower..=upper))
}

impl Hash for MembershipSet {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.hash);
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn single_argument<'p>(ctx: EvalContext<'_, 'p>) -> Option<(Scalar, u16)> {
    let mut frame = ctx.frame;
    let mut slot = 0;
    let mut distance = 0;
    loop {
        let (holder, binding) = frame?.holder_binding(Reference::argument(slot)).ok()?;
        if let Resolution::Origin(slots) = &binding.resolution {
            if let Memo::Memoized(value) = *slots.value.borrow() {
                return Some((value, distance + 1));
            }
            if let Memo::Memoized(lazy::FlatFunction::Scalar(value)) = *slots.function.borrow() {
                return Some((value, distance + 1));
            }
            return None;
        }
        let Expression::Parameter { slot: next } = &binding.expression else {
            return None;
        };
        slot = *next;
        frame = holder.parent.as_ref();
        distance += 1;
        if distance > 24 {
            return None;
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn set_classification_bounds_the_pending_children() {
    let arena = Arena::new(1);
    let comprehension = |size| Expression::MapSet {
        bounds: vec![Binding {
            slot: 0,
            tuple_size: None,
            domain: Domain::Set {
                values: (0..size)
                    .map(|_| Expression::Parameter { slot: 0 })
                    .collect(),
            },
        }],
        body: Box::new(Expression::Bound { slot: 0 }),
    };
    assert!(check_single_body(&comprehension(1022), &arena));
    assert!(!check_single_body(&comprehension(1023), &arena));
    assert!(!check_single_body(&comprehension(0), &arena));
}
#[cfg(not(target_arch = "wasm32"))]
fn check_single_body<'p>(expr: &'p Expression, arena: &Arena<'p>) -> bool {
    let mut seen = Vec::new();
    let mut nodes = vec![expr];
    let mut pending = Vec::<usize>::new();
    let mut steps = 0;
    loop {
        if let Some(d) = pending.pop() {
            if seen.contains(&d) {
                continue;
            }
            if seen.len() >= 96 {
                return false;
            }
            seen.push(d);
            let Some(definition) = arena.definitions.get(d) else {
                return false;
            };
            if definition.recursive {
                return false;
            }
            let DefinitionBody::Expression(body) = &definition.body else {
                return false;
            };
            nodes.push(body);
        } else if nodes.is_empty() {
            break;
        }
        while let Some(expr) = nodes.pop() {
            steps += 1;
            if steps > 1024 {
                return false;
            }
            let available = 1024 - steps - nodes.len();
            match expr {
                Expression::Literal {
                    value: Scalar::Int(_) | Scalar::Bool(_),
                }
                | Expression::Data { .. }
                | Expression::Bound { .. }
                | Expression::Parameter { .. } => {}
                Expression::Cup { left, right } if available >= 2 => {
                    nodes.push(left);
                    nodes.push(right);
                }
                Expression::Union { argument } if available > 0 => nodes.push(argument),
                Expression::MapSet { bounds, body } if bounds.len() < available => {
                    nodes.push(body);
                    for bound in bounds {
                        let room = 1024 - steps - nodes.len();
                        match &bound.domain {
                            Domain::Set { values } if (1..=room).contains(&values.len()) => {
                                nodes.extend(values);
                            }
                            Domain::Range { lower, upper } if room >= 2 => {
                                nodes.push(lower);
                                nodes.push(upper);
                            }
                            Domain::Value { value } if room > 0 => nodes.push(value),
                            _ => return false,
                        }
                    }
                }
                Expression::Tuple { values } | Expression::Set { values }
                    if values.len() <= available =>
                {
                    nodes.extend(values);
                }
                Expression::Record { fields } if fields.len() <= available => {
                    nodes.extend(fields.iter().map(|entry| &entry.1));
                }
                Expression::Call {
                    definition,
                    captures,
                    arguments,
                } if captures.is_empty() && arguments.len() <= available => {
                    pending.push(*definition);
                    nodes.extend(arguments);
                }
                _ => return false,
            }
        }
    }
    true
}
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct SingleKey {
    definition: usize,
    value: Scalar,
    hops: u16,
    depth: u16,
    forwarded: u16,
}
#[cfg(not(target_arch = "wasm32"))]
fn single_key<'p>(
    expr: &'p Expression,
    ctx: EvalContext<'_, 'p>,
    arena: &mut Arena<'p>,
) -> Option<SingleKey> {
    if ctx.prime || !ctx.reuse || ctx.recursive || ctx.old.is_some() || !arena.record_finite_pairs()
    {
        return None;
    }
    if !matches!(expr, Expression::MapSet { .. } | Expression::Union { .. })
        || !ctx.locals.is_empty()
    {
        return None;
    }
    let place = ctx.frame?.0.as_ref()?;
    if place.parameters != 1 || !place.rest.is_empty() {
        return None;
    }
    let (value, hops) = single_argument(ctx)?;
    let definition = std::ptr::from_ref(expr) as usize;
    if !matches!(value, Scalar::Int(_) | Scalar::Bool(_)) {
        return None;
    }
    let allowed = if let Some(flag) = arena.repeat_sets.allowed.get(&definition) {
        *flag
    } else {
        if arena.repeat_sets.allowed.len() >= 256 {
            return None;
        }
        let result = check_single_body(expr, arena);
        arena.repeat_sets.allowed.insert(definition, result);
        result
    };
    if !allowed {
        return None;
    }
    Some(SingleKey {
        definition,
        value,
        hops,
        depth: ctx.evaluation_depth,
        forwarded: ctx.forwarded,
    })
}

#[cfg(not(target_arch = "wasm32"))]
struct CompleteSet {
    epoch: u64,
    stamp: Option<ClosedValue<Scalar>>,
    value: Arc<MembershipSet>,
    work: u64,
}
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub(crate) struct RepeatSets {
    allowed: HashMap<usize, bool>,
    rows: HashMap<SingleKey, CompleteSet>,
    active: bool,
}
#[cfg(not(target_arch = "wasm32"))]
impl RepeatSets {
    fn evaluate<'p>(
        key: SingleKey,
        expression: &'p Expression,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Arc<MembershipSet>, CoreError> {
        let epoch = arena.memo_epoch;
        let stamp = arena.stamp();
        if let Some(row) = arena.repeat_sets.rows.get(&key)
            && row.epoch == epoch
            && row.stamp == stamp
            && let Ok(work) = usize::try_from(row.work)
        {
            let value = Arc::clone(&row.value);
            arena.consume(work)?;
            return Ok(value);
        }
        let before = arena.work - arena.registered_work;
        let reads = std::mem::take(&mut arena.state_reads);
        let next = std::mem::take(&mut arena.reads_next);
        arena.repeat_sets.active = true;
        let result = MembershipSet::eval_part(expression, ctx, arena);
        arena.repeat_sets.active = false;
        let work = arena.work - arena.registered_work - before;
        let clean = arena.state_reads == 0
            && !arena.reads_next
            && arena.memo_epoch == epoch
            && arena.stamp() == stamp
            && arena.record_finite_pairs();
        arena.state_reads |= reads;
        arena.reads_next |= next;
        if clean
            && work > 0
            && let Ok(out) = &result
            && matches!(out.kind, MembershipKind::Finite(_))
            && (arena.repeat_sets.rows.len() < 512 || arena.repeat_sets.rows.contains_key(&key))
        {
            arena.repeat_sets.rows.insert(
                key,
                CompleteSet {
                    epoch,
                    stamp,
                    value: Arc::clone(out),
                    work,
                },
            );
        }
        result
    }
}

impl MembershipSet {
    pub(crate) fn fingerprint(&self) -> u64 {
        self.hash
    }
    fn new(kind: MembershipKind, cacheable: bool) -> Arc<Self> {
        let mut hasher = DefaultHasher::new();
        kind.hash(&mut hasher);
        Arc::new(Self {
            kind,
            cacheable,
            hash: hasher.finish(),
        })
    }
    fn eval<'p>(
        expression: &'p Expression,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Arc<Self>, CoreError> {
        let mut ctx = ctx;
        ctx.descend(arena)?;
        #[cfg(not(target_arch = "wasm32"))]
        if !arena.repeat_sets.active
            && let Some(key) = single_key(expression, ctx, arena)
        {
            return RepeatSets::evaluate(key, expression, ctx, arena);
        }
        Self::eval_part(expression, ctx, arena)
    }
    fn eval_part<'p>(
        expression: &'p Expression,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Arc<Self>, CoreError> {
        if matches!(
            expression,
            Expression::Frame { .. }
                | Expression::Call { .. }
                | Expression::Parameter { .. }
                | Expression::Capture { .. }
        ) {
            return expression.eval_reference(ctx, arena, Self::eval);
        }
        if arena.metadata.is_some() && matches!(expression, Expression::If { .. }) {
            let mut node = expression;
            while let Expression::If {
                condition,
                consequent,
                alternative,
            } = node
            {
                if condition.eval(ctx, arena)?.boolean()? {
                    return Self::eval(consequent, ctx, arena);
                }
                node = alternative;
            }
            return Self::eval(node, ctx, arena);
        }
        let cached = arena.prepared_membership(expression);
        if let Some(Some(prepared)) = &cached {
            return Ok(Arc::clone(prepared));
        }
        let cacheable = if cached.is_some() {
            false
        } else {
            expression.is_context_free()
                && arena
                    .metadata
                    .as_ref()
                    .is_none_or(|metadata| metadata.is_context_free(expression))
        };
        let kind = match expression {
            Expression::MapSet { bounds, body }
                if matches!(
                    (bounds.as_slice(), body.as_ref()),
                    (
                        [Binding {
                            slot,
                            tuple_size: None,
                            domain: Domain::Range { .. },
                        }],
                        Expression::Bound { slot: body_slot }
                    ) if slot == body_slot
                ) =>
            {
                let Domain::Range { lower, upper } = &bounds[0].domain else {
                    unreachable!()
                };
                MembershipKind::Range {
                    lower: lower.eval(ctx, arena)?.integer()?,
                    upper: upper.eval(ctx, arena)?.integer()?,
                    interval: false,
                }
            }
            Expression::Interval { lower, upper } => MembershipKind::Range {
                lower: lower.eval(ctx, arena)?.integer()?,
                upper: upper.eval(ctx, arena)?.integer()?,
                interval: true,
            },
            Expression::SequenceSet { argument } => {
                MembershipKind::Sequences(Self::eval(argument, ctx, arena)?)
            }
            Expression::FunctionSet { left, right } => MembershipKind::Functions {
                domain: left.eval(ctx, arena)?,
                range: Self::eval(right, ctx, arena)?,
            },
            Expression::RecordSet { fields } => {
                let mut values = vec![];
                for (name, set) in fields {
                    let name = arena.string(name.clone())?;
                    values.push((name, Self::eval(set, ctx, arena)?));
                }
                values.sort_by(|left, right| arena.total(left.0, right.0));
                MembershipKind::Records(values)
            }
            Expression::Cup { left, right } | Expression::Difference { left, right } => {
                let left = Self::eval(left, ctx, arena)?;
                let right = Self::eval(right, ctx, arena)?;
                Self::binary(
                    left,
                    right,
                    matches!(expression, Expression::Cup { .. }),
                    arena,
                )?
            }
            Expression::Powerset { argument } => {
                MembershipKind::Subsets(argument.eval(ctx, arena)?)
            }
            _ => MembershipKind::Finite(expression.eval(ctx, arena)?),
        };
        let prepared = Self::new(kind, cacheable);
        if cached.is_none() {
            arena.cache_membership_type(expression, cacheable.then(|| Arc::clone(&prepared)));
        }
        Ok(prepared)
    }
    fn reducible_len(&self, arena: &Arena) -> Option<u64> {
        match self.kind {
            MembershipKind::Finite(set) => arena.set_len(set).map(|len| len as u64),
            MembershipKind::Range {
                lower,
                upper,
                interval: true,
            } => Some(interval_len(lower, upper)),
            _ => None,
        }
    }
    fn reducible_values(&self, arena: &mut Arena) -> Result<Values, CoreError> {
        match self.kind {
            MembershipKind::Finite(set) => {
                let len = arena.set_len(set).expect("reducible finite set");
                arena.consume(len)?;
                Ok(Values::Items(arena.members(set)?.into_iter()))
            }
            MembershipKind::Range { lower, upper, .. } => interval_values(lower, upper, arena),
            _ => unreachable!("only intervals and explicit finite sets are reducible"),
        }
    }
    fn binary(
        mut left: Arc<Self>,
        mut right: Arc<Self>,
        union: bool,
        arena: &mut Arena,
    ) -> Result<MembershipKind, CoreError> {
        if let (MembershipKind::Finite(a), MembershipKind::Finite(b)) = (&left.kind, &right.kind)
            && let Some(value) = arena.finite_membership_set(*a, *b, union)?
        {
            return Ok(MembershipKind::Finite(value));
        }
        let mut reducible = left.reducible_len(arena);
        if union && reducible.is_none() {
            reducible = right.reducible_len(arena);
            if reducible.is_some() {
                std::mem::swap(&mut left, &mut right);
            }
        }
        // TLC dispatches union to the first reducible operand, falling back to
        // the second. Its eager unions and differences check the operands
        // before testing the caller's candidate.
        if let Some(len) = reducible {
            if union {
                if len == 0 {
                    return Ok(right.kind.clone());
                }
                if matches!(left.kind, MembershipKind::Range { .. }) && len > i32::MAX as u64 {
                    return Err(CoreError::protocol("Integer interval size overflow"));
                }
                if right.reducible_len(arena).is_some() {
                    let mut values: Vec<_> = left.reducible_values(arena)?.collect();
                    for value in right.reducible_values(arena)? {
                        if !left.contains(value, arena)? {
                            values.push(value);
                        }
                    }
                    return arena.set(values).map(MembershipKind::Finite);
                }
            } else {
                let mut values = Vec::new();
                for value in left.reducible_values(arena)? {
                    if !right.contains(value, arena)? {
                        values.push(value);
                    }
                }
                return arena.set(values).map(MembershipKind::Finite);
            }
        }
        Ok(MembershipKind::Binary { left, right, union })
    }
    fn contains(self: &Arc<Self>, value: Scalar, arena: &mut Arena) -> Result<bool, CoreError> {
        let cacheable = self.cacheable && matches!(self.kind, MembershipKind::Records(_));
        if cacheable && let Some(result) = arena.membership_result(self, value) {
            return Ok(result);
        }
        let result = self.contains_uncached(value, arena)?;
        if cacheable {
            arena.cache_membership_result(Arc::clone(self), value, result);
        }
        Ok(result)
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn remap(self: &Arc<Self>, mapping: &ValueRemap) -> Arc<Self> {
        self.remap_once(mapping, &mut HashMap::new())
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn remap_once(
        self: &Arc<Self>,
        mapping: &ValueRemap,
        seen: &mut HashMap<*const Self, Arc<Self>>,
    ) -> Arc<Self> {
        let key = Arc::as_ptr(self);
        if let Some(found) = seen.get(&key) {
            return Arc::clone(found);
        }
        let mut changed = false;
        let mut scalar = |old| {
            let new = mapping.get(old);
            changed |= new != old;
            new
        };
        let kind = match &self.kind {
            MembershipKind::Finite(value) => MembershipKind::Finite(scalar(*value)),
            MembershipKind::Subsets(value) => MembershipKind::Subsets(scalar(*value)),
            MembershipKind::Range { .. } => return Arc::clone(self),
            MembershipKind::Binary { left, right, union } => {
                let mapped_left = left.remap_once(mapping, seen);
                let mapped_right = right.remap_once(mapping, seen);
                changed = !Arc::ptr_eq(left, &mapped_left) || !Arc::ptr_eq(right, &mapped_right);
                MembershipKind::Binary {
                    left: mapped_left,
                    right: mapped_right,
                    union: *union,
                }
            }
            MembershipKind::Sequences(set) => {
                let mapped = set.remap_once(mapping, seen);
                changed = !Arc::ptr_eq(set, &mapped);
                MembershipKind::Sequences(mapped)
            }
            MembershipKind::Functions { domain, range } => {
                let domain = scalar(*domain);
                let mapped = range.remap_once(mapping, seen);
                changed |= !Arc::ptr_eq(range, &mapped);
                MembershipKind::Functions {
                    domain,
                    range: mapped,
                }
            }
            MembershipKind::Records(fields) => {
                let mut mapped_fields = Vec::with_capacity(fields.len());
                for (key, set) in fields {
                    let mapped_key = mapping.get(*key);
                    let mapped_set = set.remap_once(mapping, seen);
                    changed |= *key != mapped_key || !Arc::ptr_eq(set, &mapped_set);
                    mapped_fields.push((mapped_key, mapped_set));
                }
                MembershipKind::Records(mapped_fields)
            }
        };
        let mapped = if changed {
            Self::new(kind, self.cacheable)
        } else {
            Arc::clone(self)
        };
        seen.insert(key, Arc::clone(&mapped));
        mapped
    }
    fn contains_uncached(&self, value: Scalar, arena: &mut Arena) -> Result<bool, CoreError> {
        if !matches!(
            self.kind,
            MembershipKind::Finite(_)
                | MembershipKind::Subsets(_)
                | MembershipKind::Range { .. }
                | MembershipKind::Binary { .. }
        ) && arena.model_membership(value)?
        {
            return Ok(false);
        }
        match &self.kind {
            MembershipKind::Finite(set) => arena.contains(value, *set),
            MembershipKind::Range { lower, upper, .. } => {
                if lower > upper {
                    return Ok(false);
                }
                if arena.model_membership(value)? {
                    return Ok(false);
                }
                let value = value.integer()?;
                Ok(*lower <= value && value <= *upper)
            }
            MembershipKind::Binary { left, right, union } => {
                arena.tick()?;
                let holds = left.contains(value, arena)?;
                if holds == *union {
                    Ok(holds)
                } else {
                    Ok(right.contains(value, arena)? == *union)
                }
            }
            MembershipKind::Subsets(set) => {
                for element in arena.members(value)? {
                    arena.tick()?;
                    if !arena.contains(element, *set)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            MembershipKind::Sequences(set) => {
                for element in arena.sequence_values(value)? {
                    arena.tick()?;
                    if !set.contains(element, arena)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            MembershipKind::Functions { domain, range } => {
                if !arena.has_domain(value, *domain)? {
                    return Ok(false);
                }
                if let MembershipKind::Finite(set) = range.kind
                    && let Some(count) = arena.binary_function_membership(value, set)
                {
                    arena.consume(count)?;
                    return Ok(true);
                }
                for element in arena.function_values(value)? {
                    arena.tick()?;
                    if !range.contains(element, arena)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            MembershipKind::Records(fields) => {
                let entries = arena.entries(value)?;
                if entries.iter().any(|(key, _)| arena.text(*key).is_none()) {
                    return Err(CoreError::protocol(
                        "Record membership requires string keys",
                    ));
                }
                if entries.len() != fields.len() {
                    return Ok(false);
                }
                for (key, set) in fields {
                    let Some(element) = arena.select(value, *key)? else {
                        return Ok(false);
                    };
                    arena.tick()?;
                    if !set.contains(element, arena)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
        }
    }
}

pub(crate) fn visit_bindings<'p>(
    bindings: &'p [Binding],
    position: usize,
    ctx: EvalContext<'_, 'p>,
    arena: &mut Arena<'p>,
    visitor: &mut impl FnMut(EvalContext<'_, 'p>, &mut Arena<'p>) -> Result<bool, CoreError>,
) -> Result<bool, CoreError> {
    let mut ctx = ctx;
    ctx.descend(arena)?;
    let Some(binding) = bindings.get(position) else {
        return visitor(ctx, arena);
    };
    let values = binding.domain.values(ctx, arena)?;
    let mut locals = Vec::with_capacity(ctx.locals.len() + 1);
    locals.extend_from_slice(ctx.locals);
    if binding.slot != locals.len() {
        return Err(CoreError::protocol("Unbound variable slot"));
    }
    for value in values {
        arena.tick()?;
        arena.check_tuple(value, binding.tuple_size)?;
        locals.push(value);
        let keep = visit_bindings(
            bindings,
            position + 1,
            EvalContext {
                locals: &locals,
                ..ctx
            },
            arena,
            visitor,
        )?;
        locals.pop();
        if !keep {
            return Ok(false);
        }
    }
    Ok(true)
}

fn enumerate_functions(
    keys: &[Scalar],
    ranges: &[&[Scalar]],
    arena: &mut Arena,
    output: &mut Vec<Scalar>,
) -> Result<(), CoreError> {
    if ranges.iter().any(|range| range.is_empty()) {
        return Ok(());
    }
    let mut positions = vec![0; keys.len()];
    loop {
        arena.tick()?;
        let mut entries = Vec::with_capacity(keys.len());
        for (index, key) in keys.iter().enumerate() {
            arena.tick()?;
            entries.push((*key, ranges[index][positions[index]]));
        }
        output.push(arena.function(entries)?);
        let mut index = keys.len();
        loop {
            if index == 0 {
                return Ok(());
            }
            index -= 1;
            positions[index] += 1;
            if positions[index] < ranges[index].len() {
                break;
            }
            positions[index] = 0;
        }
    }
}

type BranchVisitor<'a, 'p> =
    dyn FnMut(&mut [Option<Scalar>], &mut Arena<'p>) -> Result<bool, CoreError> + 'a;

#[derive(Default)]
pub(crate) struct CandidateSets {
    shapes: Vec<CandidateShape>,
    records: usize,
    slots: usize,
}
struct CandidateShape {
    position: usize,
    depth: u16,
    mask: u64,
    rows: HashMap<Vec<Scalar>, CandidateSet>,
}
#[derive(Clone, Copy)]
struct CandidateSet {
    set: Scalar,
    work: usize,
    epoch: u64,
    stamp: Option<ClosedValue<Scalar>>,
}
impl CandidateSets {
    fn read(
        &self,
        site: usize,
        ctx: EvalContext<'_, '_>,
        arena: &Arena,
    ) -> Option<(u64, CandidateSet)> {
        for shape in &self.shapes {
            if shape.position != site || shape.depth != ctx.nesting_depth() {
                continue;
            }
            let key = Self::key(shape.mask, ctx.current);
            if let Some(row) = shape.rows.get(&key)
                && row.epoch == arena.memo_epoch
                && row.stamp == arena.stamp()
                && arena.allows_local_skip(row.work)
            {
                return Some((shape.mask, *row));
            }
        }
        None
    }
    fn key(mut mask: u64, values: &[Scalar]) -> Vec<Scalar> {
        let mut key = Vec::with_capacity(mask.count_ones() as usize);
        while mask != 0 {
            key.push(values[mask.trailing_zeros() as usize]);
            mask &= mask - 1;
        }
        key
    }
    fn save(&mut self, site: usize, ctx: EvalContext<'_, '_>, mask: u64, row: CandidateSet) {
        let i = self.shapes.iter().position(|shape| {
            shape.position == site && shape.depth == ctx.nesting_depth() && shape.mask == mask
        });
        let index = if let Some(i) = i {
            i
        } else if self.shapes.len() < 8 {
            self.shapes.push(CandidateShape {
                position: site,
                depth: ctx.nesting_depth(),
                mask,
                rows: HashMap::new(),
            });
            self.shapes.len() - 1
        } else {
            return;
        };
        let key = Self::key(mask, ctx.current);
        let table = &mut self.shapes[index].rows;
        if let Some(old) = table.get_mut(&key) {
            *old = row;
        } else if self.records < 40_000 && self.slots + key.len() <= 262_144 {
            self.records += 1;
            self.slots += key.len();
            table.insert(key, row);
        }
    }
}
impl Domain {
    fn guarded_values<'p>(
        &'p self,
        ctx: EvalContext<'_, 'p>,
        arena: &mut Arena<'p>,
    ) -> Result<Values, CoreError> {
        let Domain::Value { value } = self else {
            return self.values(ctx, arena);
        };
        let Expression::Call {
            definition,
            arguments,
            captures,
        } = value.as_ref()
        else {
            return self.values(ctx, arena);
        };
        if !captures.is_empty()
            || arguments.is_empty()
            || !ctx.reuse
            || ctx.forwarded != 0
            || ctx.current.len() > 64
            || !arguments
                .iter()
                .all(|p| matches!(p, Expression::Read { next: false, .. }))
            || arena
                .definitions
                .get(*definition)
                .is_none_or(|d| d.recursive)
        {
            return self.values(ctx, arena);
        }
        let site = std::ptr::from_ref(self) as usize;
        if let Some((mask, hit)) = arena.candidate_sets.read(site, ctx, arena) {
            arena.consume(hit.work)?;
            arena.state_reads |= mask;
            return Ok(Values::Items(arena.members(hit.set)?.into_iter()));
        }
        let old = std::mem::take(&mut arena.state_reads);
        let prime = std::mem::take(&mut arena.reads_next);
        let before = arena.work - arena.registered_work;
        let epoch = arena.memo_epoch;
        let stamp = arena.stamp();
        let output = value.eval(ctx, arena);
        let mask = arena.state_reads;
        let stable = !arena.reads_next
            && mask != u64::MAX
            && epoch == arena.memo_epoch
            && stamp == arena.stamp();
        arena.state_reads |= old;
        arena.reads_next |= prime;
        let set = output?;
        let elements = arena.members(set)?;
        if stable && let Ok(work) = usize::try_from(arena.work - arena.registered_work - before) {
            arena.candidate_sets.save(
                site,
                ctx,
                mask,
                CandidateSet {
                    set,
                    work,
                    epoch,
                    stamp,
                },
            );
        }
        Ok(Values::Items(elements.into_iter()))
    }
}

fn independent_guards(branch: &Branch) -> Option<(&Expression, &Expression)> {
    fn fixed(expr: &Expression) -> bool {
        matches!(expr,Expression::Call{arguments,captures,..} if arguments.is_empty()&&captures.is_empty())
    }
    let [
        Step::Bind { slot: 0, .. },
        Step::Guard { expression: first },
        Step::Guard { expression: second },
        ..,
    ] = branch.steps.as_slice()
    else {
        return None;
    };
    let Expression::Lt { left, right } = second else {
        return None;
    };
    (fixed(first) && matches!(left.as_ref(), Expression::Read { next: false, .. }) && fixed(right))
        .then_some((first, second))
}

fn check_guards<'a, 'p>(
    pair: (&'p Expression, &'p Expression),
    mut ctx: EvalContext<'a, 'p>,
    next: &[Option<Scalar>],
    arena: &mut Arena<'p>,
) -> Result<(bool, EvalContext<'a, 'p>), CoreError> {
    for expression in [pair.0, pair.1] {
        ctx.descend(arena)?;
        arena.tick()?;
        if !expression
            .eval(EvalContext { next, ..ctx }, arena)?
            .boolean()?
        {
            return Ok((false, ctx));
        }
    }
    Ok((true, ctx))
}

#[inline(never)]
fn visit_guarded_binding<'p>(
    branch: &'p Branch,
    tests: (&'p Expression, &'p Expression),
    ctx: EvalContext<'_, 'p>,
    next: &mut [Option<Scalar>],
    arena: &mut Arena<'p>,
    visitor: &mut BranchVisitor<'_, 'p>,
) -> Result<bool, CoreError> {
    let Some(Step::Bind {
        slot: 0,
        domain,
        tuple_size,
    }) = branch.steps.first()
    else {
        return Err(CoreError::protocol("Expected guarded binding"));
    };
    let values = domain.guarded_values(EvalContext { next, ..ctx }, arena)?;
    let mut pair = Some(tests);
    let mut rejected = None;
    for value in values {
        arena.check_tuple(value, *tuple_size)?;
        if let Some(cost) = rejected
            && arena.allows_local_skip(cost)
        {
            arena.consume(cost)?;
            continue;
        }
        let locals = [value];
        let mut inside = EvalContext {
            locals: &locals,
            ..ctx
        };
        let mut start = 1;
        if let Some(guards) = pair {
            let before = arena.work - arena.registered_work;
            let epoch = arena.memo_epoch;
            let stamp = arena.stamp();
            let reads = std::mem::take(&mut arena.state_reads);
            let prime = std::mem::take(&mut arena.reads_next);
            let observation = check_guards(guards, inside, next, arena);
            let stable = arena.state_reads != u64::MAX
                && !arena.reads_next
                && epoch == arena.memo_epoch
                && stamp == arena.stamp();
            arena.reads_next |= prime;
            arena.state_reads |= reads;
            let (passed, inner) = observation?;
            if !passed {
                if stable {
                    rejected = usize::try_from(arena.work - arena.registered_work - before).ok();
                }

                continue;
            }
            pair = None;
            start += 2;
            inside = inner;
        }
        let found = visit_branch(branch, start, inside, next, arena, visitor)?;
        if found {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn visit_branch<'p>(
    branch: &'p Branch,
    position: usize,
    ctx: EvalContext<'_, 'p>,
    next: &mut [Option<Scalar>],
    arena: &mut Arena<'p>,
    visitor: &mut BranchVisitor<'_, 'p>,
) -> Result<bool, CoreError> {
    let mut ctx = ctx;
    ctx.descend(arena)?;
    arena.tick()?;
    let Some(step) = branch.steps.get(position) else {
        return visitor(next, arena);
    };
    let context = EvalContext { next, ..ctx };
    match step {
        Step::Call {
            definition,
            arguments,
            captures,
        } => {
            arena.consume(1)?;
            let definition = arena
                .definitions
                .get(*definition)
                .ok_or_else(|| CoreError::protocol("Unknown safety definition"))?;
            let DefinitionBody::Action(branches) = &definition.body else {
                return Err(CoreError::protocol("Invalid safety call body kind"));
            };
            let frame = CallFrame::new(arguments, captures, context);
            let inner = EvalContext {
                recursive: ctx.recursive || definition.recursive,
                locals: &[],
                frame: Some(&frame),
                old: None,
                ..ctx
            };
            for inner_branch in branches {
                if visit_branch(inner_branch, 0, inner, next, arena, &mut |next, arena| {
                    visit_branch(branch, position + 1, ctx, next, arena, visitor)
                })? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Step::Frame {
            arguments,
            captures,
            branches,
            ..
        } => {
            arena.consume(1)?;
            let frame = CallFrame::new(arguments, captures, context);
            let inner = EvalContext {
                locals: &[],
                frame: Some(&frame),
                old: None,
                ..ctx
            };
            for inner_branch in branches {
                if visit_branch(inner_branch, 0, inner, next, arena, &mut |next, arena| {
                    visit_branch(branch, position + 1, ctx, next, arena, visitor)
                })? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Step::Guard { expression } => {
            if expression.eval(context, arena)?.boolean()? {
                visit_branch(branch, position + 1, ctx, next, arena, visitor)
            } else {
                Ok(false)
            }
        }
        Step::Assign { slot, value } => {
            let value = value.eval(context, arena)?;
            let previous = next[*slot];
            if let Some(previous) = previous
                && !arena.equal(previous, value)?
            {
                return Ok(false);
            }
            next[*slot] = Some(value);
            let result = visit_branch(branch, position + 1, ctx, next, arena, visitor);
            next[*slot] = previous;
            result
        }
        Step::Choose { slot, domain } => {
            if let Some(value) = next[*slot] {
                return if domain.contains(value, context, arena)? {
                    visit_branch(branch, position + 1, ctx, next, arena, visitor)
                } else {
                    Ok(false)
                };
            }
            for value in domain.values(context, arena)? {
                next[*slot] = Some(value);
                let found = visit_branch(branch, position + 1, ctx, next, arena, visitor)?;
                next[*slot] = None;
                if found {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Step::Bind {
            slot,
            domain,
            tuple_size,
        } => {
            if let Some(run) = arena.bind_run(branch, position) {
                let mut locals = ctx.locals.to_vec();
                return visit_bind_run(
                    branch,
                    position,
                    run,
                    ctx,
                    &mut locals,
                    next,
                    arena,
                    visitor,
                    &mut Continuations::default(),
                );
            }
            if position == 0
                && !ctx.current.is_empty()
                && ctx.locals.is_empty()
                && !ctx.recursive
                && !ctx.prime
                && ctx.evaluation_depth <= 2
                && arena.allows_local_skip(0)
                && let Some(pair) = independent_guards(branch)
            {
                return visit_guarded_binding(branch, pair, ctx, next, arena, visitor);
            }
            let values = domain.values(context, arena)?;
            let mut locals = ctx.locals.to_vec();
            if *slot != locals.len() {
                return Err(CoreError::protocol("Unbound action variable"));
            }
            for value in values {
                arena.check_tuple(value, *tuple_size)?;
                locals.push(value);
                let found = visit_branch(
                    branch,
                    position + 1,
                    EvalContext {
                        locals: &locals,
                        ..ctx
                    },
                    next,
                    arena,
                    visitor,
                )?;
                locals.pop();
                if found {
                    return Ok(true);
                }
            }
            Ok(false)
        }
    }
}

pub(crate) struct BindRun {
    end: usize,
    read: Vec<usize>,
}

const RECORDED_SUCCESSORS_PER_RUN: usize = 4096;
const RECORDED_SUCCESSORS_PER_CONTINUATION: usize = 64;
const RECORDED_CONTINUATIONS_PER_RUN: usize = 4096;
const UNREPLAYED_CONTINUATIONS_BEFORE_GIVING_UP: usize = 256;

type Successors = Vec<Vec<Option<Scalar>>>;

#[derive(Default)]
struct Continuations {
    entries: HashMap<Vec<Scalar>, Option<Successors>>,
    recorded: usize,
    replayed: usize,
}

enum ReadWork<'a> {
    Expression(&'a Expression),
    Expressions(std::slice::Iter<'a, Expression>),
    Children(std::vec::IntoIter<&'a Expression>),
    Steps(std::slice::Iter<'a, Step>),
    Branches(std::slice::Iter<'a, Branch>),
}

fn push<'a>(work: &mut Vec<ReadWork<'a>>, item: ReadWork<'a>) {
    read_work::count();
    work.push(item);
}

#[cfg(test)]
pub(crate) mod read_work {
    use std::cell::Cell;

    thread_local! {
        static PUSHED: Cell<u64> = const { Cell::new(0) };
    }

    pub(crate) fn count() {
        PUSHED.with(|pushed| pushed.set(pushed.get() + 1));
    }

    pub(crate) fn take() -> u64 {
        PUSHED.with(|pushed| pushed.replace(0))
    }
}

#[cfg(not(test))]
mod read_work {
    #[inline(always)]
    pub(super) fn count() {}
}

fn step_reads(steps: &[Step], reads: &mut Vec<usize>) -> bool {
    let mut work = vec![];
    push(&mut work, ReadWork::Steps(steps.iter()));
    while let Some(item) = work.pop() {
        match item {
            ReadWork::Expression(expression) => match expression {
                Expression::Bound { slot } => reads.push(*slot),
                Expression::Enabled { .. } => return false,
                _ => push(
                    &mut work,
                    ReadWork::Children(expression.children().into_iter()),
                ),
            },
            ReadWork::Expressions(mut remaining) => {
                if let Some(expression) = remaining.next() {
                    push(&mut work, ReadWork::Expressions(remaining));
                    push(&mut work, ReadWork::Expression(expression));
                }
            }
            ReadWork::Children(mut remaining) => {
                if let Some(expression) = remaining.next() {
                    push(&mut work, ReadWork::Children(remaining));
                    push(&mut work, ReadWork::Expression(expression));
                }
            }
            ReadWork::Steps(mut remaining) => {
                let Some(step) = remaining.next() else {
                    continue;
                };
                push(&mut work, ReadWork::Steps(remaining));
                match step {
                    Step::Guard { expression } => push(&mut work, ReadWork::Expression(expression)),
                    Step::Assign { value, .. } => push(&mut work, ReadWork::Expression(value)),
                    Step::Choose { domain, .. } | Step::Bind { domain, .. } => {
                        push(&mut work, ReadWork::Children(domain.children().into_iter()));
                    }
                    Step::Call {
                        arguments,
                        captures,
                        ..
                    } => {
                        push(&mut work, ReadWork::Expressions(captures.iter()));
                        push(&mut work, ReadWork::Expressions(arguments.iter()));
                    }
                    Step::Frame {
                        arguments,
                        captures,
                        branches,
                        ..
                    } => {
                        push(&mut work, ReadWork::Branches(branches.iter()));
                        push(&mut work, ReadWork::Expressions(captures.iter()));
                        push(&mut work, ReadWork::Expressions(arguments.iter()));
                    }
                }
            }
            ReadWork::Branches(mut remaining) => {
                if let Some(branch) = remaining.next() {
                    push(&mut work, ReadWork::Branches(remaining));
                    push(&mut work, ReadWork::Steps(branch.steps.iter()));
                }
            }
        }
    }
    true
}

pub(crate) fn can_repeat_suffix(branch: &Branch) -> bool {
    let [Step::Bind { slot: 0, .. }, Step::Guard { .. }, suffix @ ..] = branch.steps.as_slice()
    else {
        return false;
    };
    if suffix.is_empty() {
        return false;
    }
    let mut reads = vec![];
    if !step_reads(&branch.steps[1..2], &mut reads) || !reads.contains(&0) {
        return false;
    }
    reads.clear();
    step_reads(suffix, &mut reads) && !reads.contains(&0)
}

fn plan_bind_run(branch: &Branch, position: usize) -> Option<BindRun> {
    let Some(Step::Bind { slot: first, .. }) = branch.steps.get(position) else {
        return None;
    };
    let end = position
        + branch.steps[position..]
            .iter()
            .take_while(|step| matches!(step, Step::Bind { .. }))
            .count();
    if end == branch.steps.len() {
        return None;
    }
    let mut reads = vec![];
    if !step_reads(&branch.steps[end..], &mut reads) {
        return None;
    }
    let slots = *first..first.checked_add(end - position)?;
    let read: Vec<usize> = slots.clone().filter(|slot| reads.contains(slot)).collect();
    (read.len() < slots.len()).then_some(BindRun { end, read })
}

pub(crate) fn plan_bind_runs<'a>(
    branches: &'a [Branch],
    register: &mut impl FnMut(&'a Branch, usize, BindRun),
) {
    let mut pending = vec![branches];
    while let Some(branches) = pending.pop() {
        for branch in branches {
            for (position, step) in branch.steps.iter().enumerate() {
                if let Step::Frame { branches, .. } = step {
                    pending.push(branches);
                }
                if let Some(run) = plan_bind_run(branch, position) {
                    register(branch, position, run);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn visit_bind_run<'p>(
    branch: &'p Branch,
    position: usize,
    run: &BindRun,
    ctx: EvalContext<'_, 'p>,
    locals: &mut Vec<Scalar>,
    next: &mut [Option<Scalar>],
    arena: &mut Arena<'p>,
    visitor: &mut BranchVisitor<'_, 'p>,
    continuations: &mut Continuations,
) -> Result<bool, CoreError> {
    if position == run.end {
        return visit_continuation(
            branch,
            run,
            ctx,
            locals,
            next,
            arena,
            visitor,
            continuations,
        );
    }
    let mut ctx = ctx;
    if locals.len() > ctx.locals.len() {
        ctx.descend(arena)?;
        arena.tick()?;
    }
    let Some(Step::Bind {
        slot,
        domain,
        tuple_size,
    }) = branch.steps.get(position)
    else {
        return Err(CoreError::protocol("Invalid bound variable run"));
    };
    let values = domain.values(
        EvalContext {
            next,
            locals,
            ..ctx
        },
        arena,
    )?;
    if *slot != locals.len() {
        return Err(CoreError::protocol("Unbound action variable"));
    }
    for value in values {
        arena.check_tuple(value, *tuple_size)?;
        locals.push(value);
        let found = visit_bind_run(
            branch,
            position + 1,
            run,
            ctx,
            locals,
            next,
            arena,
            visitor,
            continuations,
        )?;
        locals.pop();
        if found {
            return Ok(true);
        }
    }
    Ok(false)
}

#[allow(clippy::too_many_arguments)]
fn visit_continuation<'p>(
    branch: &'p Branch,
    run: &BindRun,
    ctx: EvalContext<'_, 'p>,
    locals: &[Scalar],
    next: &mut [Option<Scalar>],
    arena: &mut Arena<'p>,
    visitor: &mut BranchVisitor<'_, 'p>,
    continuations: &mut Continuations,
) -> Result<bool, CoreError> {
    let key: Vec<Scalar> = run.read.iter().map(|slot| locals[*slot]).collect();
    if let Some(Some(successors)) = continuations.entries.get(&key) {
        continuations.replayed += 1;
        arena.tick()?;
        for successor in successors.clone() {
            let mut successor = successor;
            arena.tick()?;
            if visitor(&mut successor, arena)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    let known = continuations.entries.contains_key(&key);
    let unproductive = continuations.replayed == 0
        && continuations.entries.len() >= UNREPLAYED_CONTINUATIONS_BEFORE_GIVING_UP;
    if !known && (unproductive || continuations.entries.len() >= RECORDED_CONTINUATIONS_PER_RUN) {
        return visit_branch(
            branch,
            run.end,
            EvalContext { locals, ..ctx },
            next,
            arena,
            visitor,
        );
    }
    let mut recording =
        (!known && continuations.recorded < RECORDED_SUCCESSORS_PER_RUN).then(Vec::new);
    let capacity = RECORDED_SUCCESSORS_PER_CONTINUATION
        .min(RECORDED_SUCCESSORS_PER_RUN.saturating_sub(continuations.recorded));
    let found = visit_branch(
        branch,
        run.end,
        EvalContext { locals, ..ctx },
        next,
        arena,
        &mut |values, arena| {
            if let Some(successors) = &mut recording {
                if successors.len() < capacity {
                    successors.push(values.to_vec());
                } else {
                    recording = None;
                }
            }
            visitor(values, arena)
        },
    )?;
    if !known && !found {
        continuations.recorded += recording.as_ref().map_or(0, Vec::len);
        continuations.entries.insert(key, recording);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::EvalContext;
    use crate::Value;
    use crate::ir::{Expression, Scalar};
    use crate::safety_values::Arena;

    #[test]
    fn first_binding_lives_in_the_call_frame() {
        use super::{CallFrame, Reference};
        use std::mem::size_of_val;
        use std::ptr::from_ref;

        let cells = [Expression::Literal {
            value: Scalar::Int(7),
        }];
        for (arguments, captures, reference) in [
            (cells.as_slice(), &[][..], Reference::argument(0)),
            (&[][..], cells.as_slice(), Reference::capture(0)),
            (cells.as_slice(), cells.as_slice(), Reference::argument(0)),
        ] {
            let frame = CallFrame::new(arguments, captures, EvalContext::new(&[], &[]));
            let (owner, first) = frame.holder_binding(reference).unwrap();
            let start = from_ref(owner).addr();
            let address = from_ref(first).addr();
            assert!(
                start <= address && address + size_of_val(first) <= start + size_of_val(owner),
                "first binding stored separately"
            );
        }
    }

    #[test]
    fn first_binding_keeps_argument_and_capture_indices_separate() {
        use super::{CallFrame, Reference};

        let values = [0, 1, 2, 3, 4, 5].map(|n| Expression::Literal {
            value: Scalar::Int(n),
        });
        for nargs in 0..=3 {
            for ncaps in 0..=3 {
                let arguments = &values[..nargs];
                let captures = &values[3..3 + ncaps];
                let frame = CallFrame::new(arguments, captures, EvalContext::new(&[], &[]));
                assert_eq!(frame.is_empty(), nargs == 0 && ncaps == 0);
                for slot in [0, 1, 2, 3, 4, 5, usize::MAX - 1, usize::MAX] {
                    for (reference, expected) in [
                        (Reference::argument(slot), arguments.get(slot)),
                        (Reference::capture(slot), captures.get(slot)),
                    ] {
                        let actual = frame.binding(reference);
                        match expected {
                            Some(expr) => assert!(std::ptr::eq(actual.unwrap().expression, expr)),
                            None => assert!(actual.is_err()),
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn first_binding_forwards_both_kinds_of_reference() {
        use super::{CallFrame, Reference};
        use std::rc::Rc;

        let argument = [Expression::Literal {
            value: Scalar::Int(4),
        }];
        let capture = [Expression::Literal {
            value: Scalar::Int(6),
        }];
        let parent = CallFrame::new(&argument, &capture, EvalContext::new(&[], &[]));
        let forwarded = [
            Expression::Capture { slot: 0 },
            Expression::Parameter { slot: 0 },
        ];
        let child = CallFrame::new(
            &[],
            &forwarded,
            EvalContext {
                frame: Some(&parent),
                ..EvalContext::new(&[], &[])
            },
        );
        for (slot, captured) in [(0, true), (1, false)] {
            let (frame, item) = child.holder_binding(Reference::capture(slot)).unwrap();
            let origin = item.origin(frame).unwrap();
            assert!(Rc::ptr_eq(&origin.frame, parent.0.as_ref().unwrap()));
            assert_eq!((origin.slot, origin.captured), (0, captured));
        }
    }

    #[test]
    fn capture_key_separates_slots_at_the_same_position() {
        use super::{CallFrame, LetStart, RowState, let_begin, let_finish, let_request};
        let binding = [Expression::Literal {
            value: Scalar::Int(8),
        }];
        let frame = CallFrame::new(&binding, &binding, EvalContext::new(&[], &[]));
        let ctx = EvalContext {
            frame: Some(&frame),
            ..EvalContext::new(&[], &[])
        };
        let parameter = [Expression::Parameter { slot: 0 }];
        let capture = [Expression::Capture { slot: 0 }];
        let first = let_request::<Scalar>(2, &parameter, ctx).unwrap();
        let (place, id) = (first.place, first.id);
        assert!(matches!(let_begin::<Scalar>(first), LetStart::Record));
        let_finish(place, id, Some(RowState::Value(Scalar::Int(11))));
        assert!(matches!(
            let_begin::<Scalar>(let_request::<Scalar>(2, &parameter, ctx).unwrap()),
            LetStart::Hit(Scalar::Int(11))
        ));
        assert!(
            matches!(
                let_begin::<Scalar>(let_request::<Scalar>(2, &capture, ctx).unwrap()),
                LetStart::Record
            ),
            "argument reused as capture"
        );
        let_finish(place, id, None);
    }

    #[test]
    fn capture_key_preserves_order_length_and_values() {
        use super::{CallFrame, let_request};
        let binding = [Expression::Literal {
            value: Scalar::Int(8),
        }];
        let frame = CallFrame::new(&binding, &[], EvalContext::new(&[], &[]));
        let locals = [Scalar::Int(0), Scalar::Bool(false), Scalar::Int(-1)];
        let ctx = EvalContext {
            frame: Some(&frame),
            locals: &locals,
            old: Some(Scalar::Int(0)),
            ..EvalContext::new(&[], &[])
        };
        let key = |slots: &[usize]| {
            let captures: Vec<_> = slots
                .iter()
                .map(|&slot| Expression::Bound { slot })
                .collect();
            let_request::<Scalar>(2, &captures, ctx).unwrap().key
        };
        let rows: &[&[usize]] = &[
            &[],
            &[0],
            &[1],
            &[0, 0],
            &[0, 1],
            &[1, 0],
            &[0, 1, 0],
            &[0, 1, 2],
            &[0, 1, 2, 0],
        ];
        for left in rows {
            for right in rows {
                assert_eq!(key(left) == key(right), left == right);
            }
        }
        assert!(
            key(&[0])
                == let_request::<Scalar>(2, &[Expression::Old], ctx)
                    .unwrap()
                    .key
        );
        let no_old = EvalContext { old: None, ..ctx };
        assert!(let_request::<Scalar>(2, &[Expression::Old], no_old).is_none());
        for count in 0..4 {
            let mut invalid: Vec<_> = (0..count).map(|_| Expression::Bound { slot: 0 }).collect();
            invalid.push(Expression::Bound { slot: 3 });
            assert!(let_request::<Scalar>(2, &invalid, ctx).is_none());
        }
    }

    #[test]
    fn capture_key_places_forwarded_bindings_at_their_origin() {
        use super::{CallFrame, let_request};
        let binding = [Expression::Literal {
            value: Scalar::Int(1),
        }];
        let outer = CallFrame::new(&binding, &[], EvalContext::new(&[], &[]));
        let parent = EvalContext {
            frame: Some(&outer),
            ..EvalContext::new(&[], &[])
        };
        let forwarded = [Expression::Parameter { slot: 0 }];
        let inner = CallFrame::new(&binding, &forwarded, parent);
        let child = EvalContext {
            frame: Some(&inner),
            ..parent
        };
        let original = let_request::<Scalar>(4, &forwarded, parent).unwrap();
        let through = let_request::<Scalar>(4, &[Expression::Capture { slot: 0 }], child).unwrap();
        let current = let_request::<Scalar>(4, &forwarded, child).unwrap();
        assert!(std::ptr::eq(original.place, through.place));
        assert!(original.key == through.key);
        assert!(!std::ptr::eq(original.place, current.place));
        assert!(original.key != current.key);
        for both in [
            [
                Expression::Capture { slot: 0 },
                Expression::Parameter { slot: 0 },
            ],
            [
                Expression::Parameter { slot: 0 },
                Expression::Capture { slot: 0 },
            ],
        ] {
            let mixed = let_request::<Scalar>(4, &both, child).unwrap();
            assert!(std::ptr::eq(mixed.place, current.place));
        }
        assert!(let_request::<Scalar>(4, &[Expression::Parameter { slot: 1 }], child).is_none());
        assert!(let_request::<Scalar>(4, &[Expression::Capture { slot: 1 }], child).is_none());
        assert!(let_request::<Scalar>(4, &binding, child).is_none());
    }

    #[test]
    fn forwarded_capture_switches_between_argument_and_capture_zero() {
        use super::{CallFrame, CallSite, eval_let_call};
        let parameter = [Expression::Literal {
            value: Scalar::Int(7),
        }];
        let capture = [Expression::Literal {
            value: Scalar::Int(13),
        }];
        let frame = CallFrame::new(&parameter, &capture, EvalContext::new(&[], &[]));
        let ctx = EvalContext {
            frame: Some(&frame),
            ..EvalContext::new(&[], &[])
        };
        let first = [Expression::Parameter { slot: 0 }];
        let second = [Expression::Capture { slot: 0 }];
        let body = Expression::Capture { slot: 0 };
        let mut arena = Arena::new(6);
        for (source, value, work) in [
            (&first, 7, 2),
            (&first, 7, 2),
            (&second, 13, 4),
            (&second, 13, 4),
            (&first, 7, 6),
        ] {
            let call = CallSite {
                arguments: &[],
                captures: source,
                body: &body,
                recursive: false,
            };
            let observed = eval_let_call(3, call, ctx, &mut arena, Expression::eval).unwrap();
            assert_eq!(observed, Scalar::Int(value), "forwarded capture alias");
            assert_eq!(arena.work, work);
        }
    }

    #[test]
    fn a_continuation_crossing_the_run_wide_budget_is_not_recorded_and_not_replayed() {
        use super::{BindRun, Continuations, RECORDED_SUCCESSORS_PER_RUN, visit_continuation};
        use crate::ir::{Branch, Domain, Step};
        let literal = |value| Expression::Literal {
            value: Scalar::Int(value),
        };
        let branch = Branch {
            name: "Two".into(),
            steps: vec![
                Step::Bind {
                    slot: 0,
                    domain: Domain::Set {
                        values: vec![literal(0)],
                    },
                    tuple_size: None,
                },
                Step::Choose {
                    slot: 0,
                    domain: Domain::Set {
                        values: vec![literal(1), literal(2)],
                    },
                },
            ],
        };
        let run = BindRun {
            end: 1,
            read: vec![],
        };
        let current = [Scalar::Int(0)];
        let locals = [Scalar::Int(0)];
        let mut continuations = Continuations {
            recorded: RECORDED_SUCCESSORS_PER_RUN - 1,
            ..Continuations::default()
        };
        let visits = |continuations: &mut Continuations| {
            let mut arena = Arena::new(1000);
            let mut seen = vec![];
            let found = visit_continuation(
                &branch,
                &run,
                EvalContext {
                    locals: &locals,
                    ..EvalContext::new(&current, &[])
                },
                &locals,
                &mut [None],
                &mut arena,
                &mut |values, _| {
                    seen.push(values.to_vec());
                    Ok(false)
                },
                continuations,
            )
            .unwrap();
            assert!(!found);
            seen
        };
        let expected = vec![vec![Some(Scalar::Int(1))], vec![Some(Scalar::Int(2))]];
        assert_eq!(visits(&mut continuations), expected);
        assert_eq!(continuations.recorded, RECORDED_SUCCESSORS_PER_RUN - 1);
        assert!(matches!(continuations.entries.get(&vec![]), Some(None)));
        assert_eq!(visits(&mut continuations), expected);
        assert_eq!(continuations.replayed, 0);
    }

    #[test]
    fn v1_enabled_subscript_keeps_the_existing_long_branch_limit() {
        use crate::ir::{Branch, Step};
        let mut steps = vec![Step::Assign {
            slot: 0,
            value: Expression::Read {
                slot: 0,
                next: false,
            },
        }];
        steps.extend((0..129).map(|_| Step::Guard {
            expression: Expression::Literal {
                value: Scalar::Bool(true),
            },
        }));
        let expression = Expression::Enabled {
            branches: vec![Branch {
                name: "Long".into(),
                steps,
            }],
            subscript: Some(Box::new(Expression::Read {
                slot: 0,
                next: false,
            })),
        };
        assert_eq!(
            expression
                .eval(
                    EvalContext::new(&[Scalar::Int(0)], &[]),
                    &mut Arena::new(1000)
                )
                .unwrap(),
            Scalar::Bool(false)
        );
    }

    fn fold(
        order: &str,
        initial: serde_json::Value,
        collection: serde_json::Value,
        body: serde_json::Value,
    ) -> Expression {
        serde_json::from_value(serde_json::json!({"op":"fold","accumulator":0,"order":order,"initial":initial,"collection":collection,"body":body})).unwrap()
    }

    #[test]
    fn fold_charges_each_iteration_and_exhaustion_is_an_error() {
        use serde_json::json;
        for (order, value) in [
            (
                "set-members",
                Value::Set(vec![Value::Int("1".into()), Value::Int("2".into())]),
            ),
            (
                "sequence-left",
                Value::List(vec![Value::Int("1".into()), Value::Int("2".into())]),
            ),
        ] {
            let expression = fold(
                order,
                json!({"op":"literal","value":{"type":"int","value":"0"}}),
                json!({"op":"read","slot":0,"next":false}),
                json!({"op":"bound","slot":0}),
            );
            let mut arena = Arena::new(100);
            let source = arena.data(&value).unwrap();
            let before = arena.work;
            expression
                .eval(EvalContext::new(&[source], &[]), &mut arena)
                .unwrap();
            assert_eq!(arena.work - before, 2);
            let mut limited = Arena::new(before + 1);
            let source = limited.data(&value).unwrap();
            let error = expression
                .eval(EvalContext::new(&[source], &[]), &mut limited)
                .unwrap_err();
            assert!(error.message.contains("work budget"), "{error}");
            assert_eq!(limited.work, before + 1);
        }
    }

    #[test]
    fn fold_reserves_two_slots_without_raising_the_bound_limit() {
        use serde_json::json;
        for (count, accepted) in [(38, true), (39, false)] {
            let bindings: Vec<_> = (0..count)
                .map(|slot| json!({"slot":slot,"domain":{"kind":"set","values":[]}}))
                .collect();
            let expression: Expression = serde_json::from_value(json!({"op":"forall","bounds":bindings,"body":{"op":"fold","accumulator":count,"initial":{"op":"literal","value":{"type":"bool","value":true}},"collection":{"op":"set","values":[]},"order":"set-members","body":{"op":"bound","slot":count+1}}})).unwrap();
            assert_eq!(expression.validate(0, 3, 0).is_ok(), accepted);
        }
    }

    #[test]
    fn fold_slots_are_scoped_and_collection_uses_outer_scope() {
        use serde_json::json;
        let valid = fold(
            "set-members",
            json!({"op":"literal","value":{"type":"int","value":"0"}}),
            json!({"op":"set","values":[]}),
            json!({"op":"bound","slot":1}),
        );
        for (field, value) in [
            ("accumulator", json!(1)),
            ("accumulator", json!(40)),
            ("initial", json!({"op":"bound","slot":0})),
            ("collection", json!({"op":"bound","slot":1})),
            ("body", json!({"op":"bound","slot":2})),
        ] {
            let mut invalid = serde_json::to_value(&valid).unwrap();
            invalid[field] = value;
            let invalid: Expression = serde_json::from_value(invalid).unwrap();
            assert!(invalid.validate(0, 3, 0).is_err());
        }
        for (field, value) in [("order", json!("right")), ("extra", json!(true))] {
            let mut invalid = serde_json::to_value(&valid).unwrap();
            invalid[field] = value;
            assert!(serde_json::from_value::<Expression>(invalid).is_err());
        }
    }

    fn membership(element: Expression) -> Expression {
        record_field_membership(Expression::Set {
            values: vec![element],
        })
    }

    fn record_field_membership(set: Expression) -> Expression {
        Expression::FunctionIn {
            left: Box::new(Expression::Read {
                slot: 0,
                next: false,
            }),
            right: Box::new(Expression::RecordSet {
                fields: vec![("value".into(), set)],
            }),
        }
    }

    #[test]
    fn successful_record_type_checks_reuse_their_work() {
        let mut arena = Arena::new(1000);
        let value = arena
            .data(&Value::Record(vec![(
                "value".into(),
                Value::Int("0".into()),
            )]))
            .unwrap();
        let expression = membership(Expression::Literal {
            value: Scalar::Int(0),
        });
        assert!(
            expression
                .eval(EvalContext::new(&[value], &[]), &mut arena)
                .unwrap()
                .boolean()
                .unwrap()
        );
        let work = arena.work;
        for _ in 0..10 {
            assert!(
                expression
                    .eval(EvalContext::new(&[value], &[]), &mut arena)
                    .unwrap()
                    .boolean()
                    .unwrap()
            );
        }
        assert_eq!(arena.work, work);
    }

    #[test]
    fn cached_type_results_compare_descriptors_after_hash_collisions() {
        use super::{MembershipKind, MembershipSet};
        use std::sync::Arc;
        let mut arena = Arena::new(1000);
        let key = arena.string("value".into()).unwrap();
        let value = arena.function(vec![(key, Scalar::Int(0))]).unwrap();
        let zero = arena.set(vec![Scalar::Int(0)]).unwrap();
        let one = arena.set(vec![Scalar::Int(1)]).unwrap();
        let first = Arc::new(MembershipSet {
            hash: 7,
            cacheable: true,
            kind: MembershipKind::Records(vec![(
                key,
                MembershipSet::new(MembershipKind::Finite(zero), true),
            )]),
        });
        let second = Arc::new(MembershipSet {
            hash: 7,
            cacheable: true,
            kind: MembershipKind::Records(vec![(
                key,
                MembershipSet::new(MembershipKind::Finite(one), true),
            )]),
        });
        arena.cache_membership_result(Arc::clone(&first), value, true);
        arena.cache_membership_result(Arc::clone(&second), value, false);
        assert_eq!(arena.membership_result(&first, value), Some(true));
        assert_eq!(arena.membership_result(&second, value), Some(false));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn cached_membership_values_and_descriptors_remap_with_worker_references() {
        use crate::safety_work::WorkBudget;
        let mut base = Arena::new(1000);
        let budget = WorkBudget::new(2 * crate::safety_work::WORK_BLOCK);
        let first = membership(Expression::Literal {
            value: Scalar::Int(1),
        });
        let second = record_field_membership(Expression::Cup {
            left: Box::new(Expression::Set {
                values: vec![Expression::Literal {
                    value: Scalar::Int(2),
                }],
            }),
            right: Box::new(Expression::RecordSet {
                fields: vec![("other".into(), Expression::Set { values: vec![] })],
            }),
        });
        let mut left = base.fork(&budget);
        let mut right = base.fork(&budget);
        let left_value = left
            .data(&Value::Record(vec![(
                "value".into(),
                Value::Int("1".into()),
            )]))
            .unwrap();
        let right_value = right
            .data(&Value::Record(vec![(
                "value".into(),
                Value::Int("2".into()),
            )]))
            .unwrap();
        assert_eq!(left_value, right_value);
        assert!(
            first
                .eval(EvalContext::new(&[left_value], &[]), &mut left)
                .unwrap()
                .boolean()
                .unwrap()
        );
        assert!(
            second
                .eval(EvalContext::new(&[right_value], &[]), &mut right)
                .unwrap()
                .boolean()
                .unwrap()
        );
        let left = left.into_delta();
        let right = right.into_delta();
        let left_map = base.merge(left).unwrap();
        let right_map = base.merge(right).unwrap();
        let left_value = left_map.get(left_value);
        let right_value = right_map.get(right_value);
        assert_ne!(left_value, right_value);
        assert!(
            first
                .eval(EvalContext::new(&[left_value], &[]), &mut base)
                .unwrap()
                .boolean()
                .unwrap()
        );
        assert!(
            second
                .eval(EvalContext::new(&[right_value], &[]), &mut base)
                .unwrap()
                .boolean()
                .unwrap()
        );
        assert!(
            !first
                .eval(EvalContext::new(&[right_value], &[]), &mut base)
                .unwrap()
                .boolean()
                .unwrap()
        );
    }

    #[test]
    fn record_types_depending_on_bound_variables_are_not_reused() {
        let mut arena = Arena::new(1000);
        let value = arena
            .data(&Value::Record(vec![(
                "value".into(),
                Value::Int("0".into()),
            )]))
            .unwrap();
        let expression = membership(Expression::Bound { slot: 0 });
        for (number, expected) in [(0, true), (1, false), (0, true)] {
            let current = [value];
            let locals = [Scalar::Int(number)];
            let context = EvalContext {
                locals: &locals,
                ..EvalContext::new(&current, &[])
            };
            assert_eq!(
                expression
                    .eval(context, &mut arena)
                    .unwrap()
                    .boolean()
                    .unwrap(),
                expected
            );
        }
    }

    #[test]
    fn preparing_types_does_not_evaluate_an_unreached_branch_or_cache_an_error() {
        let mut arena = Arena::new(1000);
        let value = arena
            .data(&Value::Record(vec![(
                "value".into(),
                Value::Int("0".into()),
            )]))
            .unwrap();
        let invalid = membership(Expression::Head {
            argument: Box::new(Expression::Tuple { values: vec![] }),
        });
        let expression = Expression::If {
            condition: Box::new(Expression::Literal {
                value: Scalar::Bool(false),
            }),
            consequent: Box::new(invalid.clone()),
            alternative: Box::new(Expression::Literal {
                value: Scalar::Bool(true),
            }),
        };
        assert!(
            expression
                .eval(EvalContext::new(&[value], &[]), &mut arena)
                .unwrap()
                .boolean()
                .unwrap()
        );
        assert!(
            invalid
                .eval(EvalContext::new(&[value], &[]), &mut arena)
                .is_err()
        );
        assert!(
            invalid
                .eval(EvalContext::new(&[value], &[]), &mut arena)
                .is_err()
        );
    }
    #[test]
    fn leaf_evaluation_preserves_context_errors_and_lazy_branches() {
        let current = [Scalar::Int(3)];
        let next = [Some(Scalar::Int(7))];
        let locals = [Scalar::Bool(true)];
        let context = EvalContext {
            current: &current,
            next: &next,
            locals: &locals,
            old: Some(Scalar::Int(-1)),
            prime: false,
            frame: None,
            evaluation_depth: 0,
            forwarded: 0,
            recursive: false,
            reuse: true,
        };
        let values = [
            (
                Expression::Literal {
                    value: Scalar::Bool(false),
                },
                Scalar::Bool(false),
            ),
            (
                Expression::Read {
                    slot: 0,
                    next: false,
                },
                Scalar::Int(3),
            ),
            (
                Expression::Read {
                    slot: 0,
                    next: true,
                },
                Scalar::Int(7),
            ),
            (Expression::Bound { slot: 0 }, Scalar::Bool(true)),
            (Expression::Old, Scalar::Int(-1)),
            (
                Expression::Prime {
                    argument: Box::new(Expression::Read {
                        slot: 0,
                        next: false,
                    }),
                },
                Scalar::Int(7),
            ),
        ];
        let errors = [
            (
                Expression::Read {
                    slot: 0,
                    next: false,
                },
                "Read of a missing current variable",
            ),
            (
                Expression::Read {
                    slot: 0,
                    next: true,
                },
                "Read of an unassigned next variable",
            ),
            (Expression::Bound { slot: 0 }, "Unbound quantified variable"),
            (Expression::Old, "Unbound EXCEPT @"),
        ];
        let mut arena = Arena::new(0);
        for (expression, expected) in &values {
            assert_eq!(expression.eval(context, &mut arena).unwrap(), *expected);
        }
        let empty = EvalContext::new(&[], &[]);
        for (expression, expected) in &errors {
            assert_eq!(
                expression.eval(empty, &mut arena).unwrap_err().message,
                *expected
            );
        }
        let expression = Expression::If {
            condition: Box::new(Expression::Literal {
                value: Scalar::Bool(false),
            }),
            consequent: Box::new(Expression::Old),
            alternative: Box::new(Expression::Literal {
                value: Scalar::Int(42),
            }),
        };
        assert_eq!(expression.eval(empty, &mut arena).unwrap(), Scalar::Int(42));
        assert_eq!(arena.work, 0);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod repeated_comparison_work {
    use super::{MembershipKind, MembershipSet};
    use crate::CoreError;
    use crate::ir::Scalar;
    use crate::safety_values::{Arena, candidates};
    use crate::safety_work::WorkBudget;

    fn combine(
        arena: &mut Arena,
        left: Scalar,
        right: Scalar,
        union: bool,
    ) -> Result<Scalar, CoreError> {
        let finite = |value| MembershipSet::new(MembershipKind::Finite(value), false);
        let result = MembershipSet::binary(finite(left), finite(right), union, arena)?;
        let MembershipKind::Finite(value) = result else {
            unreachable!()
        };
        Ok(value)
    }

    #[test]
    fn repeated_tuple_membership_charges_the_examined_prefix() {
        for (field, union_cost, difference_cost) in [(0, 3, 2), (1, 4, 3), (2, 5, 4)] {
            let mut root = Arena::new(1000);
            let mut items = vec![Scalar::Int(0); 3];
            let a = root.tuple(items.clone()).unwrap();
            items[field] = Scalar::Int(1);
            let b = root.tuple(items).unwrap();
            let left = root.set(vec![a]).unwrap();
            let right = root.set(vec![b]).unwrap();
            let both = root.set(vec![a, b]).unwrap();
            let cases = [(true, union_cost, both), (false, difference_cost, left)];
            for (union, cost, expected) in cases {
                for limit in [2 * cost - 1, 2 * cost] {
                    let budget = WorkBudget::new(limit);
                    let mut child = root.fork(&budget);
                    let result = combine(&mut child, left, right, union).unwrap();
                    assert_eq!(result, expected);
                    assert_eq!(child.work, cost);
                    let repeated = combine(&mut child, left, right, union);
                    if limit == 2 * cost {
                        assert_eq!(repeated.unwrap(), expected);
                    } else {
                        assert_eq!(repeated.unwrap_err().code, "budget");
                    }
                    assert_eq!(child.work, limit);
                }
            }
        }
    }

    #[test]
    fn nested_pairs_reuse_the_search_and_charge_the_full_cost_at_every_limit() {
        let mut root = Arena::new(1000);
        let x = root.tuple(vec![Scalar::Int(1), Scalar::Int(2)]).unwrap();
        let y = root.tuple(vec![Scalar::Int(1), Scalar::Int(3)]).unwrap();
        let a = root.tuple(vec![Scalar::Int(0), x]).unwrap();
        let b = root.tuple(vec![Scalar::Int(0), y]).unwrap();
        let left = root.set(vec![a]).unwrap();
        let right = root.set(vec![b]).unwrap();
        let both = root.set(vec![a, b]).unwrap();
        for (union, cost, expected) in [(true, 6, both), (false, 5, left)] {
            for extra in 0..=cost {
                let budget = WorkBudget::new(cost + extra);
                let mut child = root.fork(&budget);
                candidates::take();
                let value = combine(&mut child, left, right, union).unwrap();
                assert_eq!(value, expected);
                assert_eq!(child.work, cost);
                assert_eq!(candidates::take(), 1);
                let repeated = combine(&mut child, left, right, union);
                if extra == cost {
                    assert_eq!(repeated.unwrap(), expected);
                } else {
                    assert_eq!(repeated.unwrap_err().code, "budget");
                }
                assert_eq!(child.work, cost + extra);
                assert_eq!(candidates::take(), 0);
            }
        }
    }

    #[test]
    fn repeated_scalar_pairs_still_skip_the_search() {
        let mut root = Arena::new(1000);
        let left = root.set(vec![Scalar::Int(1)]).unwrap();
        let right = root.set(vec![Scalar::Int(2)]).unwrap();
        let budget = WorkBudget::new(5);
        let mut child = root.fork(&budget);
        candidates::take();
        let both = combine(&mut child, left, right, true).unwrap();
        assert_eq!(child.work, 3);
        assert_eq!(candidates::take(), 1);
        assert_eq!(combine(&mut child, left, right, true).unwrap(), both);
        assert_eq!(candidates::take(), 0);
        assert_eq!(child.work, 5);
    }

    #[test]
    fn the_set_operands_and_operation_are_local_to_each_worker() {
        let mut root = Arena::new(100);
        let a = root.set(vec![Scalar::Int(1)]).unwrap();
        let b = root.set(vec![Scalar::Int(2)]).unwrap();
        let both = root.set(vec![Scalar::Int(1), Scalar::Int(2)]).unwrap();
        let budget = WorkBudget::new(2 * crate::safety_work::WORK_BLOCK);
        for _ in 0..2 {
            let mut child = root.fork(&budget);
            for (left, right, union, expected) in
                [(a, b, true, both), (a, b, false, a), (b, a, false, b)]
            {
                candidates::take();
                for searches in [1, 0] {
                    let result = combine(&mut child, left, right, union).unwrap();
                    assert_eq!(result, expected);
                    assert_eq!(candidates::take(), searches);
                }
            }
            assert_eq!(child.work, 8);
        }
    }

    #[test]
    fn a_serial_search_reuses_only_the_successful_result_and_charges_every_comparison() {
        for union in [false, true] {
            let width = if union { 2 } else { 1 };
            let extra = u64::from(union);
            let work = width + 2;
            for left_over in 0..=work {
                let limit = 4 + work + extra + left_over;
                let mut arena = Arena::new(limit);
                let (left, right) = tuple_sets(&mut arena);
                assert_eq!(arena.work, 4);
                candidates::take();
                let both = combine(&mut arena, left, right, union).unwrap();
                assert_eq!(arena.work, 4 + work + extra);
                assert_eq!(candidates::take(), 1);
                let repeated = combine(&mut arena, left, right, union);
                if left_over == work {
                    assert_eq!(repeated.unwrap(), both);
                } else {
                    assert_eq!(repeated.unwrap_err().code, "budget");
                }
                assert_eq!(arena.work, limit);
                assert_eq!(candidates::take(), 0);
            }
        }
    }

    fn tuple_sets(arena: &mut Arena) -> (Scalar, Scalar) {
        let a = arena.tuple(vec![Scalar::Int(2), Scalar::Int(3)]).unwrap();
        let b = arena.tuple(vec![Scalar::Int(2), Scalar::Int(4)]).unwrap();
        let left = arena.set(vec![a]).unwrap();
        let right = arena.set(vec![b]).unwrap();
        (left, right)
    }

    #[test]
    fn introducing_a_model_value_reinstates_the_linear_lookup() {
        let mut root = Arena::new(1000);
        let left = root
            .set(vec![Scalar::Int(1), Scalar::Int(2), Scalar::Int(3)])
            .unwrap();
        let right = root.set(vec![Scalar::Int(2)]).unwrap();
        assert_eq!(combine(&mut root, left, right, true).unwrap(), left);
        root.data(&crate::Value::ModelValue("M1".into())).unwrap();
        let budget = WorkBudget::new(100);
        let mut child = root.fork(&budget);
        let expect_linear = |a: &mut Arena| {
            candidates::take();
            assert_eq!(combine(a, left, right, true).unwrap(), left);
            assert_eq!(candidates::take(), 2);
        };
        expect_linear(&mut child);
        drop(child);
        expect_linear(&mut root);
    }

    #[test]
    fn two_forks_can_reuse_cell_numbers_for_different_results() {
        let base = Arena::new(1000);
        let budget = WorkBudget::new(2 * crate::safety_work::WORK_BLOCK);
        for worker in 0..2 {
            let mut arena = base.fork(&budget);
            let first = Scalar::Int(1);
            let second = if worker == 0 { Scalar::Int(2) } else { first };
            let left = arena.set(vec![first]).unwrap();
            let right = arena.set(vec![second, Scalar::Int(3)]).unwrap();
            let expected = if worker == 0 { vec![first] } else { vec![] };
            for _ in 0..2 {
                let result = combine(&mut arena, left, right, false).unwrap();
                assert_eq!(arena.members(result).unwrap(), expected);
            }
        }
    }

    #[test]
    fn a_refusal_or_a_mismatch_is_never_reused_as_a_value() {
        let mut arena = Arena::new(1000);
        let x = arena.set(vec![Scalar::Int(0)]).unwrap();
        let y = arena.set(vec![Scalar::Bool(false)]).unwrap();
        let empty = arena.set(vec![]).unwrap();
        for _ in 0..2 {
            for union in [true, false] {
                candidates::take();
                let message = combine(&mut arena, x, y, union).unwrap_err().message;
                assert!(message.contains("Incomparable TLA values"));
                assert_eq!(candidates::take(), 1);
                let before = arena.work;
                let result = combine(&mut arena, empty, x, union).unwrap();
                assert_eq!(result, if union { x } else { empty });
                assert_eq!(arena.work, before);
            }
        }
    }

    #[test]
    fn independent_pairs_remain_distinct_when_entries_are_replaced() {
        let mut arena = Arena::new(100_000);
        let one = Scalar::Int(0);
        let left = arena.set(vec![one]).unwrap();
        for i in (1..=2049).chain((1..=2049).rev()) {
            let other = Scalar::Int(i);
            let right = arena.set(vec![other]).unwrap();
            let result = combine(&mut arena, left, right, true).unwrap();
            assert_eq!(arena.members(result).unwrap(), [one, other]);
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn repeated_membership_uses_the_recorded_lengths() {
        let mut arena = Arena::new(100);
        let left = arena.set(vec![Scalar::Int(0), Scalar::Int(1)]).unwrap();
        let right = arena
            .set(vec![Scalar::Int(1), Scalar::Int(2), Scalar::Int(3)])
            .unwrap();
        for union in [true, false] {
            candidates::take_lengths();
            let value = combine(&mut arena, left, right, union).unwrap();
            assert!(candidates::take_lengths() > 0);
            assert_eq!(combine(&mut arena, left, right, union).unwrap(), value);
            assert_eq!(candidates::take_lengths(), 0);
        }
    }

    #[test]
    fn unequal_widths_charge_both_sides_only_for_union() {
        let mut root = Arena::new(100);
        let n = Scalar::Int;
        let left = root.set(vec![n(0), n(1)]).unwrap();
        let right = root.set(vec![n(1), n(2), n(3)]).unwrap();
        let all = root.set(vec![n(0), n(1), n(2), n(3)]).unwrap();
        let first = root.set(vec![n(0)]).unwrap();
        for (union, cost, expected) in [(true, 5, all), (false, 2, first)] {
            for extra in 0..=cost {
                let budget = WorkBudget::new(cost + extra);
                let mut child = root.fork(&budget);
                let result = combine(&mut child, left, right, union).unwrap();
                assert_eq!(result, expected);
                assert_eq!(child.work, cost);
                let repeated = combine(&mut child, left, right, union);
                if extra == cost {
                    assert_eq!(repeated.unwrap(), expected);
                } else {
                    assert_eq!(repeated.unwrap_err().code, "budget");
                }
                assert_eq!(child.work, cost + extra);
            }
        }
    }
}
