use rtlc::Value;
use rtlc::ir::{
    BodyKind, Branch, Definition, DefinitionBody, Domain, Expression as E, SafetyProgram, Scalar,
    Step, Update,
};
use std::collections::{BTreeMap, BTreeSet};

fn expr(defs: &[Definition], id: usize) -> Option<&E> {
    let d = defs.get(id)?;
    let DefinitionBody::Expression(body) = &d.body else {
        return None;
    };
    (!d.recursive && d.id == id).then_some(body)
}
fn text(x: &E) -> Option<&str> {
    let E::Data {
        value: Value::String(s),
    } = x
    else {
        return None;
    };
    Some(s)
}
fn int(x: &E) -> Option<i32> {
    let E::Literal {
        value: Scalar::Int(n),
    } = x
    else {
        return None;
    };
    Some(*n)
}
fn current(x: &E) -> Option<usize> {
    let E::Read { slot, next: false } = x else {
        return None;
    };
    Some(*slot)
}
fn field(path: &[E]) -> Option<&str> {
    let [key] = path else { return None };
    text(key)
}
fn parameters(x: &E) -> bool {
    let E::If {
        condition,
        consequent,
        alternative,
    } = x
    else {
        return false;
    };
    let (E::Gt { left, right }
    | E::Ge { left, right }
    | E::Lt { left, right }
    | E::Le { left, right }) = condition.as_ref()
    else {
        return false;
    };
    matches!(left.as_ref(), E::Parameter { slot: 0 })
        && matches!(right.as_ref(), E::Parameter { slot: 1 })
        && consequent == left
        && alternative == right
}
type Domains = BTreeMap<usize, BTreeSet<i32>>;
struct Frame<'a, 'p> {
    arguments: &'p [E],
    captures: &'p [E],
    parent: Option<&'a Frame<'a, 'p>>,
}
struct Field<'p> {
    defs: &'p [Definition],
    key: &'p str,
    slot: usize,
    budget: usize,
}
impl<'p> Field<'p> {
    fn preserves(
        &mut self,
        x: &'p E,
        path: &[&'p str],
        env: Option<&Frame<'_, 'p>>,
        depth: usize,
        context: Context<'_>,
    ) -> Option<()> {
        self.budget = self.budget.checked_sub(1)?;
        if depth >= 100 {
            return None;
        }
        match x {
            E::Read { slot, next: false }
                if !matches!(context, Context::Start)
                    && *slot == self.slot
                    && path == [self.key] =>
            {
                Some(())
            }
            E::Bound { slot }
                if env.is_none()
                    && path.is_empty()
                    && matches!(context,Context::Action(domains)if domains.contains_key(slot)) =>
            {
                Some(())
            }
            E::Literal {
                value: Scalar::Int(_),
            } if path.is_empty() => Some(()),
            E::UnmatchedCase { .. } => Some(()),
            E::Call {
                definition,
                arguments,
                captures,
            } => {
                let frame = Frame {
                    arguments,
                    captures,
                    parent: env,
                };
                self.preserves(
                    expr(self.defs, *definition)?,
                    path,
                    Some(&frame),
                    depth + 1,
                    context,
                )
            }
            E::Capture { slot } | E::Parameter { slot } => {
                let frame = env?;
                let values = if matches!(x, E::Parameter { .. }) {
                    frame.arguments
                } else {
                    frame.captures
                };
                self.preserves(values.get(*slot)?, path, frame.parent, depth + 1, context)
            }
            E::If {
                consequent,
                alternative,
                ..
            } => {
                self.preserves(consequent, path, env, depth + 1, context)?;
                self.preserves(alternative, path, env, depth + 1, context)
            }
            E::Record { fields } => {
                let (first, rest) = path.split_first()?;
                let mut items = fields.iter().filter(|(k, _)| k == *first);
                let item = &items.next()?.1;
                if items.next().is_some() {
                    return None;
                }
                self.preserves(item, rest, env, depth + 1, context)
            }
            E::At { target, key } => {
                let mut next = vec![text(key)?];
                next.extend_from_slice(path);
                self.preserves(target, &next, env, depth + 1, context)
            }
            E::Update { target, updates } => {
                let (first, rest) = path.split_first()?;
                self.preserves(target, path, env, depth + 1, context)?;
                for change in updates {
                    if field(&change.path)? == *first {
                        self.preserves(&change.value, rest, env, depth + 1, context)?;
                    }
                }
                Some(())
            }
            _ => None,
        }
    }
    fn branch(&mut self, steps: &'p [Step], context: Context<'_>) -> Option<()> {
        let mut found = None;
        for step in steps {
            match step {
                Step::Assign { slot, value } if *slot == self.slot => {
                    if found.replace(value).is_some() {
                        return None;
                    }
                }
                Step::Assign { .. } | Step::Bind { .. } | Step::Guard { .. } => {}
                _ => return None,
            }
        }
        self.preserves(found?, &[self.key], None, 0, context)
    }
}
#[derive(Copy, Clone)]
enum Context<'a> {
    Start,
    Action(&'a Domains),
    Other,
}
struct Action<'p> {
    program: &'p SafetyProgram,
    defs: &'p [Definition],
    action: &'p Definition,
    steps: &'p [Step],
    domains: Domains,
}
impl<'p> Action<'p> {
    fn total(&self, base: &'p E, updates: &'p [Update], inputs: &[E]) -> Option<()> {
        let [E::Bound { slot }] = inputs else {
            return None;
        };
        self.domains.get(slot)?;
        let [change] = updates else { return None };
        let name = field(&change.path)?;
        let E::Call {
            definition,
            arguments,
            captures,
        } = &change.value
        else {
            return None;
        };
        let [E::At { target, key }, E::Capture { slot: 0 }] = arguments.as_slice() else {
            return None;
        };
        let d = self.defs.get(*definition)?;
        if target.as_ref() != base
            || text(key)? != name
            || !captures.is_empty()
            || d.local_scope != 0
            || d.parameter_count != 2
            || d.capture_count != 0
            || !parameters(expr(self.defs, *definition)?)
        {
            return None;
        }
        let mut invariant = Field {
            key: name,
            slot: current(base)?,
            defs: self.defs,
            budget: 65536,
        };
        for branch in &self.program.initial {
            invariant.branch(&branch.steps, Context::Start)?;
        }
        for branch in &self.program.next {
            if !matches!(branch.steps.last(), Some(Step::Call { .. })) {
                invariant.branch(&branch.steps, Context::Other)?;
            }
        }
        invariant.branch(self.steps, Context::Action(&self.domains))
    }
}

#[derive(Default, Clone)]
struct Height {
    maximum: usize,
    inputs: BTreeMap<usize, usize>,
}

impl Height {
    fn input(slot: usize) -> Self {
        Self {
            maximum: 1,
            inputs: BTreeMap::from([(slot, 1)]),
        }
    }

    fn include(&mut self, child: Self, offset: usize) {
        self.maximum = self.maximum.max(offset + child.maximum).min(256);
        for (slot, distance) in child.inputs {
            let prior = self.inputs.entry(slot).or_default();
            *prior = (*prior).max(offset + distance).min(256);
        }
    }

    fn descend(&mut self, levels: usize) {
        self.maximum = (self.maximum + levels).min(256);
        for distance in self.inputs.values_mut() {
            *distance = (*distance + levels).min(256);
        }
    }
}

struct Usage<'p> {
    defs: &'p [Definition],
    variables: usize,
    reads: BTreeMap<usize, (bool, Height)>,
    budget: usize,
}
impl<'p> Usage<'p> {
    fn new(defs: &'p [Definition], variables: usize) -> Self {
        Self {
            defs,
            variables,
            reads: BTreeMap::new(),
            budget: 16384,
        }
    }
    fn analyze(&mut self, x: &E, scope: (usize, usize, usize)) -> Option<Height> {
        let mut pending = Vec::new();
        let mut visiting = BTreeSet::new();
        let mut remaining = self.budget;
        let mut schedule = |body: &E, pending: &mut Vec<(usize, bool)>| {
            let ids = crate::typed::call_ids(crate::analysis::Node::Expression(body));
            remaining = remaining.checked_sub(ids.len())?;
            let mut ids: Vec<_> = ids.into_iter().collect();
            ids.sort_unstable();
            pending.extend(ids.into_iter().rev().map(|id| (id, false)));
            Some(())
        };
        schedule(x, &mut pending)?;
        while let Some((id, ready)) = pending.pop() {
            if self.reads.contains_key(&id) {
                continue;
            }
            let d = self.defs.get(id)?;
            let body = expr(self.defs, id)?;
            if !ready {
                if visiting.len() >= 96
                    || visiting.len() + self.reads.len() >= 512
                    || !visiting.insert(id)
                {
                    return None;
                }
                pending.push((id, true));
                schedule(body, &mut pending)?;
                continue;
            }
            visiting.remove(&id);
            let mut uses = false;
            let height = self.height(
                body,
                (d.parameter_count, d.capture_count, d.local_scope),
                &mut uses,
                0,
            )?;
            self.reads.insert(id, (uses, height));
        }
        self.height(x, scope, &mut false, 0)
    }
    fn visit(&mut self, x: &E, scope: (usize, usize, usize)) -> Option<()> {
        self.analyze(x, scope).map(|_| ())
    }
    fn height(
        &mut self,
        x: &E,
        scope: (usize, usize, usize),
        uses: &mut bool,
        depth: usize,
    ) -> Option<Height> {
        self.budget = self.budget.checked_sub(1)?;
        if depth >= 128 {
            return None;
        }
        let variables = self.variables;
        let mut height = Height::default();
        let mut walk = |v: &E| {
            height.include(self.height(v, scope, uses, depth + 1)?, 1);
            Some(())
        };
        match x {
            E::Data { .. } | E::Literal { .. } | E::UnmatchedCase { .. } => {}
            E::Read { slot, next: false } if *slot < variables => *uses = true,
            E::Capture { slot } if *slot < scope.1 => {
                height = Height::input(scope.0.checked_add(*slot)?)
            }
            E::Parameter { slot } if *slot < scope.0 => height = Height::input(*slot),
            E::Bound { slot } if *slot < scope.2 => {}
            E::Call {
                definition,
                arguments,
                captures,
            } => {
                let d = self.defs.get(*definition)?;
                if arguments.len() != d.parameter_count || captures.len() != d.capture_count {
                    return None;
                }
                let (reads, body) = self.reads.get(definition)?.clone();
                *uses |= reads;
                height.maximum = (1 + body.maximum).min(256);
                for (slot, item) in arguments.iter().chain(captures).enumerate() {
                    let child = self.height(item, scope, uses, depth + 1)?;
                    let offset = match (body.inputs.get(&slot), item) {
                        (Some(distance), E::Parameter { .. } | E::Capture { .. }) => *distance,
                        (Some(distance), _) => distance + 1,
                        (None, _) => 1,
                    };
                    height.include(child, offset);
                }
            }
            E::Record { fields } => {
                for (_, v) in fields {
                    walk(v)?;
                }
            }
            E::Update { target, updates } => {
                walk(target)?;
                for change in updates {
                    for v in &change.path {
                        walk(v)?;
                    }
                    walk(&change.value)?;
                }
            }
            E::Set { values } | E::Tuple { values } => {
                for value in values {
                    walk(value)?;
                }
            }
            E::Domain { argument }
            | E::Not { argument }
            | E::Cardinality { argument }
            | E::Len { argument }
            | E::Union { argument } => walk(argument)?,
            E::If {
                condition,
                consequent,
                alternative,
            } => {
                walk(condition)?;
                walk(consequent)?;
                walk(alternative)?;
            }
            E::Eq { left, right }
            | E::Ne { left, right }
            | E::Lt { left, right }
            | E::Le { left, right }
            | E::Gt { left, right }
            | E::Ge { left, right }
            | E::Add { left, right }
            | E::Sub { left, right }
            | E::Mod { left, right }
            | E::Div { left, right }
            | E::And { left, right }
            | E::Or { left, right }
            | E::Cup { left, right }
            | E::SubsetEq { left, right }
            | E::Difference { left, right }
            | E::At {
                target: left,
                key: right,
            } => {
                walk(left)?;
                walk(right)?;
            }
            E::In { value, domain } => {
                walk(value)?;
                domain_values(domain, walk)?;
                height.descend(1);
            }
            E::Exists { bounds, body } | E::MapSet { bounds, body } => {
                for binding in bounds {
                    domain_values(&binding.domain, &mut walk)?;
                }
                walk(body)?;
                height.descend(bounds.len() + 1);
            }
            _ => return None,
        }
        Some(height)
    }
    fn outside(&mut self, steps: &[Step], action: &Definition, allow: bool) -> Option<bool> {
        let mut calls = false;
        let mut first = true;
        for step in steps {
            match step {
                Step::Bind { domain, .. } => {
                    first = false;
                    domain_values(domain, |x| self.visit(x, (0, 0, usize::MAX)))?;
                }
                Step::Guard { expression } => self.visit(expression, (0, 0, usize::MAX))?,
                Step::Assign { value, .. } => {
                    first = false;
                    self.visit(value, (0, 0, usize::MAX))?;
                }
                Step::Call {
                    definition,
                    arguments,
                    captures,
                } if allow
                    && first
                    && *definition == action.id
                    && arguments.len() == action.parameter_count
                    && captures.is_empty()
                    && arguments.iter().all(|v| int(v).is_some()) =>
                {
                    if calls || steps.last() != Some(step) {
                        return None;
                    }
                    calls = true;
                }
                _ => return None,
            }
        }
        Some(calls)
    }
}
fn domain_values(d: &Domain, mut f: impl FnMut(&E) -> Option<()>) -> Option<()> {
    match d {
        Domain::Set { values } => {
            for v in values {
                f(v)?;
            }
        }
        Domain::Value { value } => f(value)?,
        Domain::Range { lower, upper } => {
            f(lower)?;
            f(upper)?;
        }
    }
    Some(())
}
fn projection(x: &E) -> Option<&E> {
    let E::At { target, key } = x else {
        return None;
    };
    text(key)?;
    matches!(target.as_ref(),E::Call{arguments,..} if arguments.is_empty()).then_some(target)
}
fn choice(condition: &E) -> Option<(&E, i32)> {
    let E::Eq { left, right } = condition else {
        return None;
    };
    Some((left, int(right)?))
}
fn assignment(step: &Step) -> Option<(usize, &E)> {
    let Step::Assign { slot, value } = step else {
        return None;
    };
    Some((*slot, value))
}
fn contains(x: &E, target: &E) -> bool {
    x == target
        || match x {
            E::Call {
                arguments,
                captures,
                ..
            } => arguments
                .iter()
                .chain(captures)
                .any(|v| contains(v, target)),
            E::At {
                target: left,
                key: right,
            }
            | E::Eq { left, right }
            | E::Lt { left, right }
            | E::And { left, right } => contains(left, target) || contains(right, target),
            _ => false,
        }
}

struct Layout<'p> {
    action: Action<'p>,
    uses: BTreeMap<usize, bool>,
    projections: Vec<&'p E>,
    conditions: usize,
    call_depth: usize,
}
fn layout(p: &SafetyProgram) -> Option<Layout<'_>> {
    if p.version != 2
        || p.initial.is_empty()
        || p.next.is_empty()
        || p.symmetry.is_some()
        || !p.properties.is_empty()
        || !p.initial_properties.is_empty()
        || !p.action_properties.is_empty()
        || !p.constraints.is_empty()
        || !p.action_constraints.is_empty()
        || !p.fairness.is_empty()
    {
        return None;
    }
    let defs = p.definitions.as_deref()?;
    let mut actions = defs.iter().filter(|d| d.body_kind != BodyKind::Expression);
    let action = actions.next()?;
    if actions.next().is_some()
        || action.recursive
        || action.capture_count != 0
        || !(1..=24).contains(&action.local_scope)
        || defs.iter().enumerate().any(|(i, d)| d.id != i)
    {
        return None;
    }
    let DefinitionBody::Action(branches) = &action.body else {
        return None;
    };
    let [Branch { steps, .. }] = branches.as_slice() else {
        return None;
    };
    let n = action.local_scope;
    if !matches!(steps.get(n), Some(Step::Guard { .. })) {
        return None;
    }
    let rest = steps.get(n + 1..)?;
    if rest.len() != p.variables.len() {
        return None;
    }
    let mut variables = BTreeSet::new();
    for step in rest {
        let (slot, _) = assignment(step)?;
        if slot >= p.variables.len() || !variables.insert(slot) {
            return None;
        }
    }
    let mut domains = Domains::new();
    for (i, step) in steps[..n].iter().enumerate() {
        let Step::Bind {
            slot,
            domain,
            tuple_size: None,
        } = step
        else {
            return None;
        };
        if i != *slot {
            return None;
        }
        if let Domain::Set { values } = domain
            && (1..=32).contains(&values.len())
        {
            let set = values.iter().map(int).collect::<Option<BTreeSet<_>>>()?;
            if set.len() != values.len() {
                return None;
            }
            domains.insert(i, set);
        }
    }
    let (
        _,
        E::If {
            condition,
            consequent: first,
            ..
        },
    ) = assignment(rest.first()?)?
    else {
        return None;
    };
    let target = projection(first)?;
    let (E::Bound { slot: selector }, _) = choice(condition)? else {
        return None;
    };
    let mut labels = BTreeSet::new();
    let mut projections = vec![first.as_ref()];
    let mut at = 0;
    while let (
        slot,
        E::If {
            condition,
            consequent,
            alternative,
        },
    ) = assignment(rest.get(at)?)?
    {
        let (E::Bound { slot: i }, label) = choice(condition)? else {
            return None;
        };
        if selector != i
            || !labels.insert(label)
            || consequent != first
            || current(alternative)? != slot
        {
            return None;
        }
        at += 1;
    }
    if labels.len() < 2 || domains.get(selector)? != &labels {
        return None;
    }
    let conditions = at;
    while let (_, x @ E::At { .. }) = assignment(rest.get(at)?)? {
        if projection(x)? != target || projections.contains(&x) {
            return None;
        }
        projections.push(x);
        at += 1;
    }
    if projections.len() < 2 {
        return None;
    }
    let (slot, joined @ E::Call { arguments, .. }) = assignment(rest.get(at)?)? else {
        return None;
    };
    if current(arguments.first()?)? != slot
        || !arguments.iter().skip(1).any(|v| contains(v, target))
    {
        return None;
    }
    projections.push(joined);
    let mut usage = Usage::new(defs, p.variables.len());
    let mut call_depth = None;
    for branch in &p.next {
        if usage.outside(&branch.steps, action, true)? {
            call_depth = call_depth.max(Some(branch.steps.len()));
        }
    }
    let call_depth = call_depth?;
    for branch in &p.initial {
        usage.outside(&branch.steps, action, false)?;
    }
    for predicate in p.invariants.iter().chain(&p.assumptions) {
        usage.visit(&predicate.expression, (0, 0, 0))?;
    }
    for (i, step) in steps.iter().enumerate() {
        let mut check = |x: &E| usage.visit(x, (action.parameter_count, 0, n.min(i)));
        match step {
            Step::Bind { domain, .. } => domain_values(domain, check)?,
            Step::Guard { expression } => check(expression)?,
            Step::Assign { value, .. } => check(value)?,
            _ => return None,
        }
    }
    Some(Layout {
        action: Action {
            program: p,
            defs,
            action,
            steps,
            domains,
        },
        uses: usage
            .reads
            .into_iter()
            .map(|(id, (reads, _))| (id, reads))
            .collect(),
        projections,
        conditions,
        call_depth,
    })
}
struct Local {
    original: usize,
    actual: Vec<E>,
    replacement: usize,
    required: Vec<E>,
}
struct Lift<'p> {
    layout: Layout<'p>,
    locals: Vec<Local>,
    fresh: Vec<Definition>,
    selector: bool,
    updated: bool,
    fuel: usize,
    nesting: usize,
}
fn reference(definition: usize, captures: Vec<E>) -> E {
    E::Call {
        definition,
        captures,
        arguments: vec![],
    }
}
fn capture(args: &mut Vec<E>, x: E) -> Option<E> {
    let slot = if let Some(i) = args.iter().position(|v| v == &x) {
        i
    } else {
        if args.len() >= 8 {
            return None;
        }
        args.push(x);
        args.len() - 1
    };
    Some(E::Capture { slot })
}
fn resolve(x: &E, outer: Option<&[E]>) -> Option<E> {
    match x {
        E::Capture { slot } => outer?.get(*slot).cloned(),
        E::Read { next: false, .. } => Some(x.clone()),
        E::Parameter { .. } | E::Bound { .. } if outer.is_none() => Some(x.clone()),
        _ => None,
    }
}
impl<'p> Lift<'p> {
    fn declare(&mut self, body: E, args: &[E]) -> Option<usize> {
        if self.fresh.len() >= 24 || args.len() > 8 {
            return None;
        }
        let id = self.layout.action.defs.len() + self.fresh.len();
        self.fresh.push(Definition {
            id,
            parameter_count: 0,
            capture_count: args.len(),
            local_scope: 0,
            recursive: false,
            body_kind: BodyKind::Expression,
            body: DefinitionBody::Expression(body),
        });
        Some(id)
    }
    fn local(&mut self, i: usize, frame: Vec<E>, args: &mut Vec<E>) -> Option<E> {
        let defs = self.layout.action.defs;
        let d = defs.get(i)?;
        if d.local_scope != 0 || d.parameter_count != 0 || d.capture_count != frame.len() {
            return None;
        }
        let body = expr(defs, i)?;
        if let E::If {
            condition,
            consequent,
            alternative,
        } = body
            && matches!(consequent.as_ref(), E::Read { .. })
            && matches!(alternative.as_ref(), E::Read { .. })
        {
            let (E::Capture { slot: 0 }, k) = choice(condition)? else {
                return None;
            };
            let [E::Bound { slot }] = frame.as_slice() else {
                return None;
            };
            if !self.layout.action.domains.get(slot)?.contains(&k) {
                return None;
            }
            self.selector = true;
            return capture(args, reference(i, frame));
        }
        if let E::Update { target, updates } = body {
            self.layout.action.total(target, updates, &frame)?;
            self.updated = true;
            return capture(args, reference(i, frame));
        }
        if !self
            .locals
            .iter()
            .any(|l| l.original == i && l.actual == frame)
        {
            let mut required = vec![];
            let mut mapped = body.clone();
            self.rewrite(&mut mapped, Some(&frame), &mut required)?;
            let replacement = self.declare(mapped, &required)?;
            self.locals.push(Local {
                original: i,
                actual: frame.clone(),
                replacement,
                required,
            });
        }
        let item = self
            .locals
            .iter()
            .find(|l| l.original == i && l.actual == frame)?;
        let captures = item
            .required
            .iter()
            .map(|v| capture(args, v.clone()))
            .collect::<Option<Vec<_>>>()?;
        Some(reference(item.replacement, captures))
    }
    fn rewrite(&mut self, x: &mut E, outer: Option<&[E]>, args: &mut Vec<E>) -> Option<()> {
        self.fuel = self.fuel.checked_sub(1)?;
        self.nesting = self.nesting.checked_sub(1)?;
        match x {
            E::Bound { .. } | E::Read { .. } | E::Capture { .. } | E::Parameter { .. } => {
                *x = capture(args, resolve(x, outer)?)?
            }
            E::Call {
                definition,
                arguments,
                captures,
            } if *self.layout.uses.get(definition)? => {
                if !arguments.is_empty() {
                    return None;
                }
                let frame = captures
                    .iter()
                    .map(|r| resolve(r, outer))
                    .collect::<Option<Vec<_>>>()?;
                *x = self.local(*definition, frame, args)?;
            }
            E::Call {
                arguments,
                captures,
                ..
            } => {
                for v in arguments.iter_mut().chain(captures) {
                    self.rewrite(v, outer, args)?;
                }
            }
            E::If {
                condition,
                consequent,
                alternative,
            } => {
                for v in [condition, consequent, alternative] {
                    self.rewrite(v, outer, args)?;
                }
            }
            E::Update { target, updates } => {
                self.rewrite(target, outer, args)?;
                for change in updates {
                    for k in &mut change.path {
                        self.rewrite(k, outer, args)?;
                    }
                    self.rewrite(&mut change.value, outer, args)?;
                }
            }
            E::At {
                target: left,
                key: right,
            }
            | E::Eq { left, right }
            | E::Lt { left, right }
            | E::And { left, right } => {
                self.rewrite(left, outer, args)?;
                self.rewrite(right, outer, args)?;
            }
            E::Data { .. } | E::Literal { .. } => {}
            E::Tuple { values } => {
                for value in values {
                    self.rewrite(value, outer, args)?;
                }
            }
            _ => return None,
        }
        self.nesting += 1;
        Some(())
    }
}

fn bind(scope: &mut usize, steps: &mut Vec<Step>, value: E) -> E {
    let slot = *scope;
    *scope += 1;
    steps.push(Step::Bind {
        slot,
        domain: Domain::Set {
            values: vec![value],
        },
        tuple_size: None,
    });
    E::Bound { slot }
}
fn build(layout: Layout<'_>) -> Option<(Definition, Vec<Definition>)> {
    let mut lift = Lift {
        layout,
        locals: vec![],
        fresh: vec![],
        updated: false,
        selector: false,
        fuel: 16384,
        nesting: 128,
    };
    let mut result = lift.layout.action.action.clone();
    let DefinitionBody::Action(branches) = &mut result.body else {
        return None;
    };
    let steps = &mut branches.first_mut()?.steps;
    let start = result.local_scope + 1;
    let mut inserted = vec![];
    let mut inputs: Vec<(E, E)> = vec![];
    let mut values = vec![];
    for projection in std::mem::take(&mut lift.layout.projections) {
        let mut body = projection.clone();
        let mut captures = vec![];
        lift.rewrite(&mut body, None, &mut captures)?;
        let id = lift.declare(body, &captures)?;
        for arg in &mut captures {
            if let Some((_, bound)) = inputs.iter().find(|(input, _)| *input == *arg) {
                *arg = bound.clone();
                continue;
            }
            if inputs.len() >= 8 {
                return None;
            }
            let bound = if matches!(arg, E::Bound { .. }) {
                arg.clone()
            } else {
                bind(&mut result.local_scope, &mut inserted, arg.clone())
            };
            inputs.push((arg.clone(), bound.clone()));
            *arg = bound;
        }
        values.push(reference(id, captures));
    }
    if !lift.selector || !lift.updated || inputs.len() < 2 {
        return None;
    }
    let mut values = values.into_iter();
    let selected = bind(&mut result.local_scope, &mut inserted, values.next()?);
    let visits = lift.layout.call_depth + steps.len() + inserted.len() + 1;
    if visits > 256 {
        return None;
    }
    let grouped = lift.layout.conditions;
    for step in steps.get_mut(start..start + grouped)? {
        let Step::Assign {
            value: E::If { consequent, .. },
            ..
        } = step
        else {
            return None;
        };
        **consequent = selected.clone();
    }
    for (i, output) in values.enumerate() {
        let Step::Assign { value, .. } = steps.get_mut(start + grouped + i)? else {
            return None;
        };
        *value = output;
    }
    steps.splice(start..start, inserted);
    Some((result, lift.fresh))
}
fn fits(
    defs: &[Definition],
    variables: usize,
    action: &Definition,
    start: usize,
    call_depth: usize,
) -> Option<()> {
    let DefinitionBody::Action(branches) = &action.body else {
        return None;
    };
    let mut usage = Usage::new(defs, variables);
    for (i, step) in branches.first()?.steps.iter().enumerate().skip(start) {
        let scope = (action.parameter_count, 0, action.local_scope.min(i));
        let mut check = |term: &E| {
            let additional = usage.analyze(term, scope)?;
            (call_depth + i + 1 + additional.maximum < 256).then_some(())
        };
        match step {
            Step::Bind { domain, .. } => domain_values(domain, check)?,
            Step::Assign { value, .. } => check(value)?,
            _ => return None,
        }
    }
    Some(())
}
pub(crate) fn share(p: &mut SafetyProgram) {
    let Some(layout) = layout(p) else { return };
    let call_depth = layout.call_depth;
    let start = layout.action.action.local_scope + 1;
    let Some((action, extra)) = build(layout) else {
        return;
    };
    let Some(defs) = &mut p.definitions else {
        return;
    };
    let original = defs.len();
    defs.extend(extra);
    if fits(defs, p.variables.len(), &action, start, call_depth).is_none() {
        defs.truncate(original);
        return;
    }
    let id = action.id;
    defs[id] = action;
}

#[cfg(test)]
mod sharing_depth {
    use super::*;
    use rtlc::{SafetyBounds, SafetyResult};

    fn integer(value: i32) -> E {
        E::Literal {
            value: Scalar::Int(value),
        }
    }

    fn plus_zero(value: E) -> E {
        E::Add {
            left: Box::new(value),
            right: Box::new(integer(0)),
        }
    }

    fn program(steps: usize) -> SafetyProgram {
        let mut p: SafetyProgram =
            serde_json::from_str(include_str!("shared_fields_base.json")).unwrap();
        let defs = p.definitions.as_mut().unwrap();
        let DefinitionBody::Action(branches) = &mut defs[0].body else {
            unreachable!()
        };
        let body = &mut branches[0].steps;
        assert!(steps >= body.len());
        for _ in body.len()..steps {
            let slot = p.variables.len();
            p.variables.push(format!("t{slot}"));
            p.initial[0].steps.push(Step::Assign {
                slot,
                value: integer(0),
            });
            body.push(Step::Assign {
                slot,
                value: E::Read { slot, next: false },
            });
        }
        p
    }

    fn guarded(two_sites: bool) -> SafetyProgram {
        let mut p = program(230);
        if two_sites {
            let mut other = p.next[0].clone();
            other.name = "Longer".into();
            p.next.push(other);
        }
        let site = p.next.last_mut().unwrap();
        let guard = Step::Guard {
            expression: E::Literal {
                value: Scalar::Bool(true),
            },
        };
        site.steps.splice(..0, vec![guard; 20]);
        p
    }

    fn division() -> E {
        E::Div {
            left: Box::new(integer(1)),
            right: Box::new(integer(0)),
        }
    }

    fn conditional(active: bool) -> SafetyProgram {
        let mut p = program(7);
        let defs = p.definitions.as_mut().unwrap();
        let DefinitionBody::Expression(E::Record { fields }) = &mut defs[3].body else {
            unreachable!()
        };
        fields[0].1 = E::If {
            condition: Box::new(E::Literal {
                value: Scalar::Bool(active),
            }),
            consequent: Box::new(division()),
            alternative: Box::new(fields[0].1.clone()),
        };
        p
    }

    fn unused() -> SafetyProgram {
        let mut p = program(7);
        let Step::Assign { value, .. } = &p.initial[0].steps[2] else {
            unreachable!()
        };
        let defs = p.definitions.as_mut().unwrap();
        let DefinitionBody::Expression(E::Update { updates, .. }) = &mut defs[2].body else {
            unreachable!()
        };
        updates[0].value = division();
        let DefinitionBody::Expression(E::Record { fields }) = &mut defs[3].body else {
            unreachable!()
        };
        fields[1].1 = value.clone();
        p
    }

    fn broken() -> SafetyProgram {
        let mut p = program(7);
        let E::Lt { right, .. } = &mut p.invariants[0].expression else {
            unreachable!()
        };
        **right = integer(1);
        p
    }

    fn last(p: &mut SafetyProgram) -> &mut E {
        let defs = p.definitions.as_mut().unwrap();
        let DefinitionBody::Action(branches) = &mut defs[0].body else {
            unreachable!()
        };
        let Step::Assign { value, .. } = branches[0].steps.last_mut().unwrap() else {
            unreachable!()
        };
        value
    }

    fn computed() -> SafetyProgram {
        let mut p = program(249);
        let value = last(&mut p);
        *value = plus_zero(value.clone());
        p
    }

    fn define(p: &mut SafetyProgram, parameters: usize, captures: usize, body: E) -> usize {
        let defs = p.definitions.as_mut().unwrap();
        let id = defs.len();
        defs.push(Definition {
            recursive: false,
            id,
            parameter_count: parameters,
            capture_count: captures,
            body_kind: BodyKind::Expression,
            local_scope: 0,
            body: DefinitionBody::Expression(body),
        });
        id
    }

    fn nested() -> SafetyProgram {
        let mut p = program(248);
        let body = plus_zero(E::Parameter { slot: 0 });
        let definition = define(&mut p, 1, 0, body);
        let value = last(&mut p);
        *value = E::Call {
            definition,
            arguments: vec![value.clone()],
            captures: vec![],
        };
        p
    }

    #[derive(Clone, Copy)]
    enum Input {
        Parameter,
        Capture,
    }

    impl Input {
        fn call(self, definition: usize, mut values: Vec<E>) -> E {
            let captures = match self {
                Self::Parameter => vec![],
                Self::Capture => vec![values.pop().unwrap()],
            };
            E::Call {
                definition,
                arguments: values,
                captures,
            }
        }

        fn reference(self, slot: usize) -> E {
            match self {
                Self::Parameter => E::Parameter { slot },
                Self::Capture => E::Capture { slot: 0 },
            }
        }

        fn define(self, p: &mut SafetyProgram, arity: usize, body: E) -> usize {
            let captures = usize::from(matches!(self, Self::Capture));
            define(p, arity - captures, captures, body)
        }
    }

    fn paths(input: Input, deep_actual: usize, deep_formal: usize) -> SafetyProgram {
        let mut p = program(240);
        let mut args = vec![last(&mut p).clone(), integer(0)];
        let mut uses = [E::Parameter { slot: 0 }, input.reference(1)];
        for _ in 0..5 {
            args[deep_actual] = plus_zero(args[deep_actual].clone());
            uses[deep_formal] = plus_zero(uses[deep_formal].clone());
        }
        let [left, right] = uses;
        let body = E::Add {
            left: Box::new(left),
            right: Box::new(right),
        };
        let definition = input.define(&mut p, 2, body);
        *last(&mut p) = input.call(definition, args);
        p
    }

    fn forwarded(input: Input, calls: usize, operand: bool) -> SafetyProgram {
        let mut p = program(240);
        let mut definition = input.define(&mut p, 1, input.reference(0));
        for position in 1..calls {
            let mut arg = input.reference(0);
            if operand && position == 1 {
                arg = plus_zero(arg);
            }
            let body = input.call(definition, vec![arg]);
            definition = input.define(&mut p, 1, body);
        }
        let value = last(&mut p);
        *value = input.call(definition, vec![value.clone()]);
        p
    }

    fn run(p: &SafetyProgram) -> Result<SafetyResult, String> {
        let bounds = SafetyBounds {
            max_depth: 16,
            max_states: 128,
            max_work: 1_000_000,
            max_temporal_nodes: None,
        };
        p.clone()
            .prepare()
            .and_then(|program| program.check(bounds))
            .map_err(|err| err.message)
    }

    fn length(p: &SafetyProgram) -> usize {
        let DefinitionBody::Action(body) = &p.definitions.as_ref().unwrap()[0].body else {
            unreachable!()
        };
        body[0].steps.len()
    }

    fn compare(mut p: SafetyProgram, status: &str, gain: usize) {
        let original = serde_json::to_vec(&p).unwrap();
        let n = length(&p);
        let expected = run(&p).expect("source must finish");
        assert_eq!(expected.status, status);
        share(&mut p);
        let result = run(&p).expect("sharing must preserve completion");
        assert_eq!(length(&p), n + gain);
        if gain == 0 {
            assert_eq!(original, serde_json::to_vec(&p).unwrap());
            assert_eq!(result, expected);
        } else {
            assert_eq!(
                SafetyResult {
                    work: expected.work,
                    ..result
                },
                expected
            );
            let once = serde_json::to_vec(&p).unwrap();
            share(&mut p);
            assert_eq!(once, serde_json::to_vec(&p).unwrap());
        }
    }

    #[test]
    fn too_many_steps_for_the_action() {
        compare(program(252), "complete", 0);
    }

    #[test]
    fn extra_guards_at_the_call_site() {
        compare(guarded(false), "complete", 0);
    }

    #[test]
    fn deepest_call_site_is_last() {
        compare(guarded(true), "complete", 0);
    }

    #[test]
    fn deepest_call_site_is_first() {
        let mut p = guarded(true);
        p.next.reverse();
        compare(p, "complete", 0);
    }

    #[test]
    fn last_assignment_evaluates_an_operand() {
        compare(computed(), "complete", 0);
    }

    #[test]
    fn last_assignment_enters_a_definition() {
        compare(nested(), "complete", 0);
    }

    #[test]
    fn last_visit_fits_exactly() {
        compare(program(249), "complete", 5);
    }

    #[test]
    fn partial_unused_argument_stays_lazy() {
        compare(unused(), "complete", 0);
    }

    #[test]
    fn dormant_arm_is_preserved() {
        compare(conditional(false), "complete", 5);
    }

    #[test]
    fn entered_arm_still_reports_the_error() {
        let mut p = conditional(true);
        let e = run(&p).expect_err("division must fail");
        assert!(e.contains("zero") || e.contains("positive divisor"), "{e}");
        share(&mut p);
        assert_eq!(length(&p), 12);
        assert_eq!(run(&p).unwrap_err(), e);
    }

    #[test]
    fn sharing_keeps_the_first_counterexample() {
        compare(broken(), "invariant-violation", 5);
    }

    #[test]
    fn parameter_second_separate() {
        compare(paths(Input::Parameter, 0, 1), "complete", 5);
    }

    #[test]
    fn parameter_second_overlap() {
        compare(paths(Input::Parameter, 1, 1), "complete", 0);
    }

    #[test]
    fn parameter_first_separate() {
        compare(paths(Input::Parameter, 1, 0), "complete", 5);
    }

    #[test]
    fn parameter_first_overlap() {
        compare(paths(Input::Parameter, 0, 0), "complete", 0);
    }

    #[test]
    fn capture_second_separate() {
        compare(paths(Input::Capture, 0, 1), "complete", 5);
    }

    #[test]
    fn capture_second_overlap() {
        compare(paths(Input::Capture, 1, 1), "complete", 0);
    }

    #[test]
    fn capture_first_separate() {
        compare(paths(Input::Capture, 1, 0), "complete", 5);
    }

    #[test]
    fn capture_first_overlap() {
        compare(paths(Input::Capture, 0, 0), "complete", 0);
    }

    #[test]
    fn passed_parameter_exact() {
        compare(forwarded(Input::Parameter, 8, false), "complete", 5);
    }

    #[test]
    fn passed_parameter_overflow() {
        compare(forwarded(Input::Parameter, 9, false), "complete", 0);
    }

    #[test]
    fn passed_parameter_operand() {
        compare(forwarded(Input::Parameter, 7, true), "complete", 0);
    }

    #[test]
    fn passed_capture_exact() {
        compare(forwarded(Input::Capture, 8, false), "complete", 5);
    }

    #[test]
    fn passed_capture_overflow() {
        compare(forwarded(Input::Capture, 9, false), "complete", 0);
    }

    #[test]
    fn passed_capture_operand() {
        compare(forwarded(Input::Capture, 7, true), "complete", 0);
    }

    fn wrapped_choice(extra: usize) -> SafetyProgram {
        let mut p = program(7);
        let mut id = 1;
        for levels in [30 + extra, 30, 30, 30] {
            let mut body = reference(id, vec![E::Capture { slot: 0 }]);
            for _ in 0..levels {
                body = E::If {
                    condition: Box::new(E::Literal {
                        value: Scalar::Bool(false),
                    }),
                    consequent: Box::new(integer(0)),
                    alternative: Box::new(body),
                };
            }
            id = define(&mut p, 0, 1, body);
        }
        let defs = p.definitions.as_mut().unwrap();
        let DefinitionBody::Expression(E::Call { arguments, .. }) = &mut defs[4].body else {
            unreachable!()
        };
        arguments[0] = reference(id, vec![E::Capture { slot: 0 }]);
        p
    }

    #[test]
    fn expansion_counts_nested_local_bodies() {
        compare(wrapped_choice(0), "complete", 5);
        compare(wrapped_choice(1), "complete", 0);
    }

    fn with_fanout(width: usize) -> SafetyProgram {
        let mut p = program(8);
        let mut values = Vec::new();
        for _ in 0..width {
            let id = define(&mut p, 0, 0, integer(0));
            values.push(reference(id, vec![]));
        }
        let count = E::Len {
            argument: Box::new(E::Tuple { values }),
        };
        let parent = define(&mut p, 0, 0, count);
        *last(&mut p) = reference(parent, vec![]);
        p
    }

    #[test]
    fn pending_parents_count_toward_the_definition_limit() {
        compare(with_fanout(502), "complete", 5);
        compare(with_fanout(503), "complete", 0);
        compare(with_fanout(505), "complete", 0);
    }

    fn with_chain(count: usize) -> SafetyProgram {
        let mut p = program(8);
        let mut value = integer(0);
        for _ in 0..count {
            let id = define(&mut p, 0, 0, plus_zero(plus_zero(value)));
            value = reference(id, vec![]);
        }
        *last(&mut p) = E::If {
            condition: Box::new(E::Literal {
                value: Scalar::Bool(false),
            }),
            consequent: Box::new(value),
            alternative: Box::new(integer(0)),
        };
        p
    }

    #[test]
    fn nested_definitions_retain_the_full_evaluation_height() {
        compare(with_chain(80), "complete", 5);
        compare(with_chain(81), "complete", 0);
    }

    fn nested_list(levels: usize) -> E {
        E::Data {
            value: (0..levels).fold(Value::Bool(true), |value, _| Value::List(vec![value])),
        }
    }

    fn carried_list(levels: usize) -> SafetyProgram {
        let mut p = program(7);
        let Step::Assign { value, .. } = &mut p.initial[0].steps[3] else {
            unreachable!()
        };
        *value = nested_list(levels);
        p.definitions.as_mut().unwrap()[5].body =
            DefinitionBody::Expression(E::Parameter { slot: 0 });
        p
    }

    #[test]
    fn a_call_can_return_a_value_at_the_nesting_limit() {
        for levels in [63, 64] {
            compare(carried_list(levels), "complete", 5);
        }
    }

    #[test]
    fn selection_does_not_add_a_level_to_the_selected_field() {
        let mut p = program(7);
        let Step::Assign {
            value: E::Record { fields },
            ..
        } = &mut p.initial[0].steps[2]
        else {
            unreachable!()
        };
        fields[1].1 = nested_list(63);
        compare(p, "complete", 5);
    }

    #[test]
    fn excessive_value_nesting_is_still_refused() {
        let mut p = carried_list(65);
        let error = run(&p).unwrap_err();
        assert!(error.contains("TLA value nesting exceeds 64"), "{error}");
        share(&mut p);
        assert_eq!(length(&p), 12);
        assert_eq!(run(&p).unwrap_err(), error);
    }
}
