use crate::syntax::{Binary, Expr, Module, Mult, Parent, Quantifier, Signature, Unary};
use crate::{Command, Error, ErrorKind, Kind, Scope, SignatureScope};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
enum Type {
    Boolean,
    Relation(Vec<u32>),
    /// An integer value (plan 0082).
    Integer,
}
impl Type {
    fn columns(self) -> Result<Vec<u32>, Error> {
        match self {
            Self::Relation(columns) => Ok(columns),
            _ => Err(Error::new(ErrorKind::Type, "expected relation")),
        }
    }
    /// An integer, or a unary relation summed into one.
    fn integer(self) -> Result<(), Error> {
        match self {
            Self::Integer => Ok(()),
            Self::Relation(columns) if columns.len() == 1 => Ok(()),
            _ => Err(Error::new(ErrorKind::Type, "expected integer")),
        }
    }
    fn boolean(self) -> Result<(), Error> {
        if matches!(self, Self::Boolean) {
            Ok(())
        } else {
            Err(Error::new(ErrorKind::Type, "expected formula"))
        }
    }
}

/// Relations of higher arity are rejected as unsupported.
const MAX_ARITY: usize = 4;

/// The deepest level type checking walks, the body of each pred or fun
/// counted at each of its calls, as the backends expand it. Evaluation and
/// the SAT encoding recurse once per level.
const MAX_DEPTH: usize = 64;

fn too_deep() -> Error {
    Error::new(ErrorKind::Resource, "type checking limit")
}

struct Checker<'a> {
    module: &'a Module,
    globals: BTreeMap<String, Type>,
    visiting: BTreeSet<String>,
    /// Result types of the preds and funs checked so far.
    validated: BTreeMap<String, Type>,
    /// How many levels below its call each of them reaches, the bodies of
    /// the preds it calls included.
    heights: BTreeMap<String, usize>,
    /// The deepest level the checking reached so far.
    deepest: usize,
    work: usize,
    /// Set by a quantifier over several columns, which only skolemization
    /// can solve (`skolem`): facts and commands may not keep one.
    relational: bool,
    /// The preds and funs that quantify over several columns.
    relational_predicates: BTreeSet<String>,
}

/// The shapes of `var sig` ralloy solves: a var signature has no fields, is
/// no field's column, is not abstract nor inside an abstract one, and has no
/// static signature inside it.
fn refuse_var_signatures(module: &Module) -> Result<(), Error> {
    let var = |name: &str| {
        module
            .signatures
            .iter()
            .any(|signature| signature.name == name && signature.var)
    };
    let abstract_ = |name: &str| {
        module
            .signatures
            .iter()
            .any(|signature| signature.name == name && signature.abstract_)
    };
    let refuse = |message: String| Err(Error::new(ErrorKind::Unsupported, message));
    for signature in &module.signatures {
        let parent = signature.parent.as_ref().map(|(_, parent)| parent.as_str());
        if signature.var {
            if signature.abstract_ || parent.is_some_and(abstract_) {
                return refuse(format!("the abstract var signature {}", signature.name));
            }
        } else if parent.is_some_and(var) {
            return refuse(format!(
                "the static signature {} inside a var signature",
                signature.name
            ));
        }
    }
    for field in &module.fields {
        if var(&field.owner) {
            return refuse(format!("the field {} of a var signature", field.name));
        }
        if field.columns.iter().any(|column| var(column)) {
            return refuse(format!(
                "the field {} ranging over a var signature",
                field.name
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate(module: &Module) -> Result<Vec<Command>, Error> {
    if !module.other_parents.is_empty() {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "subset signatures of several parents",
        ));
    }
    let mut checker = Checker {
        module,
        globals: BTreeMap::new(),
        visiting: BTreeSet::new(),
        validated: BTreeMap::new(),
        heights: BTreeMap::new(),
        deepest: 0,
        work: 0,
        relational: false,
        relational_predicates: BTreeSet::new(),
    };
    for (index, name) in module
        .signatures
        .iter()
        .map(|signature| signature.name.as_str())
        .chain(["Int", "String"])
        .enumerate()
    {
        if checker
            .globals
            .insert(name.to_owned(), Type::Relation(vec![1 << index]))
            .is_some()
        {
            return Err(Error::new(
                ErrorKind::Type,
                format!("duplicate signature {name}"),
            ));
        }
    }
    let order = hierarchy(module)?;
    refuse_var_signatures(module)?;
    let all = (1 << (module.signatures.len() + 2)) - 1;
    checker
        .globals
        .insert("univ".into(), Type::Relation(vec![all]));
    checker
        .globals
        .insert("none".into(), Type::Relation(vec![all]));
    checker
        .globals
        .insert("iden".into(), Type::Relation(vec![all, all]));
    for field in &module.fields {
        let owner = checker
            .globals
            .get(&field.owner)
            .cloned()
            .ok_or_else(|| Error::new(ErrorKind::Type, "unknown owner"))?
            .columns()?[0];
        let mut columns = vec![owner];
        for column in &field.columns {
            if !module
                .signatures
                .iter()
                .any(|signature| &signature.name == column)
                && !["Int", "String", "univ"].contains(&column.as_str())
            {
                return Err(Error::new(
                    ErrorKind::Type,
                    format!("unknown field range {column}"),
                ));
            }
            columns.push(checker.globals[column].clone().columns()?[0]);
        }
        if checker
            .globals
            .insert(field.name.clone(), Type::Relation(columns))
            .is_some()
        {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "overloaded or duplicate field names",
            ));
        }
    }
    for name in module.predicates.keys().chain(module.assertions.keys()) {
        if checker.globals.contains_key(name)
            || module.predicates.contains_key(name) && module.assertions.contains_key(name)
        {
            return Err(Error::new(
                ErrorKind::Type,
                format!("duplicate declaration {name}"),
            ));
        }
    }
    for name in module.predicates.keys() {
        checker.predicate(name, 0)?;
    }
    for expression in module.facts.iter() {
        checker.relational = false;
        checker
            .expression(expression, &BTreeMap::new(), 0)?
            .boolean()?;
        checker.refuse_relational()?;
    }
    // An assertion's quantifiers over relations are skolemized when a check
    // names it; one that cannot be is refused with its command.
    for expression in module.assertions.values() {
        checker
            .expression(expression, &BTreeMap::new(), 0)?
            .boolean()?;
    }
    let mut commands = Vec::new();
    for command in &module.commands {
        let body = if let (Kind::Check, Expr::Name(name)) = (command.kind, &command.body) {
            module
                .assertions
                .get(name)
                .ok_or_else(|| Error::new(ErrorKind::Type, format!("unknown assertion {name}")))?
        } else {
            &command.body
        };
        checker.relational = false;
        checker.expression(body, &BTreeMap::new(), 0)?.boolean()?;
        checker.refuse_relational()?;
        if command.scope.bitwidth > 5 || command.scope.overall.is_some_and(|maximum| maximum > 8) {
            return Err(Error::new(
                ErrorKind::Resource,
                "supported scope: 0-8 atoms per signature, 0-5 integer bits",
            ));
        }
        let mut explicit = BTreeMap::new();
        for (name, maximum, exact) in &command.scope.entries {
            let signature = module
                .signatures
                .iter()
                .find(|signature| &signature.name == name)
                .ok_or_else(|| {
                    Error::new(ErrorKind::Scope, format!("unknown scoped signature {name}"))
                })?;
            if *maximum > 8 {
                return Err(Error::new(ErrorKind::Resource, "signature scope exceeds 8"));
            }
            if explicit.insert(name.clone(), (*maximum, *exact)).is_some() {
                return Err(Error::new(ErrorKind::Scope, "duplicate signature scope"));
            }
            if signature.mult == Mult::One && *maximum != 1
                || signature.mult == Mult::Lone && *maximum > 1
                || signature.mult == Mult::Some && *maximum == 0
            {
                return Err(Error::new(
                    ErrorKind::Scope,
                    "scope conflicts with signature multiplicity",
                ));
            }
        }
        let subset = |signature: &Signature| {
            signature
                .parent
                .as_ref()
                .is_some_and(|(kind, _)| *kind == Parent::In)
        };
        if module
            .signatures
            .iter()
            .any(|signature| subset(signature) && explicit.contains_key(&signature.name))
        {
            return Err(Error::new(ErrorKind::Scope, "scope for a subset signature"));
        }
        let derived = derive_scopes(module, &explicit, command.scope.overall)?;
        // Parents first: a subset signature takes its parent's bound, and no
        // signature exceeds its parent's bound (plan 0080).
        let mut bounds: BTreeMap<&str, (usize, bool)> = BTreeMap::new();
        for &index in &order {
            let signature = &module.signatures[index];
            let parent = signature
                .parent
                .as_ref()
                .map(|(_, parent)| bounds[parent.as_str()].0);
            let (maximum, exact) = match (subset(signature), signature.mult) {
                (_, Mult::One) => (1, true),
                (true, Mult::Lone) => (1, false),
                (true, _) => (parent.expect("a subset signature has a parent"), false),
                (false, _) => (
                    derived[signature.name.as_str()],
                    explicit
                        .get(&signature.name)
                        .is_some_and(|(_, exact)| *exact),
                ),
            };
            let maximum = parent.map_or(maximum, |bound| maximum.min(bound));
            if signature.var
                && (explicit
                    .get(&signature.name)
                    .is_some_and(|(_, exact)| *exact)
                    || module.exact_signatures.contains(&signature.name))
            {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    format!("an exact scope for the var signature {}", signature.name),
                ));
            }
            let exact = exact || module.exact_signatures.contains(&signature.name);
            bounds.insert(&signature.name, (maximum, exact));
        }
        // Children with exact counts (one sigs, `exactly N`) grow their
        // parent to fit them, as Alloy's ScopeComputer does; other explicit
        // child scopes stay capped by the parent.
        for &index in order.iter().rev() {
            let name = module.signatures[index].name.as_str();
            let required: usize = module
                .signatures
                .iter()
                .filter(|child| {
                    child
                        .parent
                        .as_ref()
                        .is_some_and(|(kind, parent)| *kind == Parent::Extends && parent == name)
                })
                .map(|child| bounds[child.name.as_str()])
                .filter(|(_, exact)| *exact)
                .map(|(maximum, _)| maximum)
                .sum();
            let bound = bounds.get_mut(name).expect("bounded signature");
            bound.0 = bound.0.max(required);
        }
        let signatures: Vec<_> = module
            .signatures
            .iter()
            .map(|signature| {
                let (maximum, exact) = bounds[signature.name.as_str()];
                SignatureScope {
                    name: signature.name.clone(),
                    maximum,
                    exact,
                }
            })
            .collect();
        let integer_atoms = if command.scope.bitwidth == 0 {
            0
        } else {
            1 << command.scope.bitwidth
        };
        // A field of several columns chooses, per owner atom, a subset of the
        // product of its column signatures, kept as a 64-bit mask.
        for field in module.fields.iter().filter(|field| field.columns.len() > 1) {
            let space = field
                .columns
                .iter()
                .map(|column| match column.as_str() {
                    "Int" => integer_atoms,
                    "String" => 0,
                    name => signatures
                        .iter()
                        .find(|signature| signature.name == name)
                        .map_or(0, |signature| signature.maximum),
                })
                .product::<usize>();
            if space > 64 {
                return Err(Error::new(
                    ErrorKind::Resource,
                    format!("field {} exceeds 64 tuples per owner atom", field.name),
                ));
            }
        }
        if module
            .signatures
            .iter()
            .zip(&signatures)
            .filter(|(signature, _)| signature.parent.is_none())
            .map(|(_, scope)| scope.maximum)
            .sum::<usize>()
            + integer_atoms
            > 64
        {
            return Err(Error::new(ErrorKind::Resource, "universe exceeds 64 atoms"));
        }
        // Alloy's default trace bound is 10 steps (plan 0090).
        let steps = module
            .temporal_for(body)
            .then(|| command.scope.steps.unwrap_or(10));
        if steps.is_some_and(|steps| steps == 0 || steps > 32) {
            return Err(Error::new(ErrorKind::Resource, "supported steps: 1-32"));
        }
        commands.push(Command {
            label: command.label.clone(),
            kind: command.kind,
            scope: Scope {
                signatures,
                integer_bitwidth: command.scope.bitwidth,
                steps,
            },
            expect: command.expect,
        });
    }
    Ok(commands)
}

/// The scope of every signature `extends` builds, as Alloy 6.2.0's
/// ScopeComputer derives it (#211). The command's scopes come first, a one
/// signature has one atom and a lone one at most one unless scoped 0. Then
/// each rule runs until it changes nothing, and the abstract rule is tried
/// again after any change: an abstract signature whose children are all
/// scoped gets their sum, the one child a scoped abstract signature leaves
/// unscoped gets what the others leave (never below 0), a top-level
/// signature gets the overall scope, and a child gets its parent's scope.
/// A signature no rule reaches is refused, as Alloy refuses it.
fn derive_scopes<'m>(
    module: &'m Module,
    explicit: &BTreeMap<String, (usize, bool)>,
    overall: Option<usize>,
) -> Result<BTreeMap<&'m str, usize>, Error> {
    let primitive: Vec<&Signature> = module
        .signatures
        .iter()
        .filter(|signature| {
            signature
                .parent
                .as_ref()
                .is_none_or(|(kind, _)| *kind == Parent::Extends)
        })
        .collect();
    fn parent(signature: &Signature) -> Option<&str> {
        signature.parent.as_ref().map(|(_, parent)| parent.as_str())
    }
    let missing = |name: &str| Error::new(ErrorKind::Scope, format!("missing scope for {name}"));
    let mut scopes: BTreeMap<&str, usize> = BTreeMap::new();
    for signature in &primitive {
        let given = explicit.get(&signature.name).map(|(maximum, _)| *maximum);
        let scope = match signature.mult {
            Mult::One => Some(1),
            Mult::Lone => Some(given.unwrap_or(1)),
            _ => given,
        };
        if let Some(scope) = scope {
            scopes.insert(&signature.name, scope);
        }
    }
    let from_children = |scopes: &mut BTreeMap<&'m str, usize>| {
        let mut changed = false;
        'signatures: for signature in primitive.iter().filter(|signature| signature.abstract_) {
            let (mut sum, mut unscoped, mut children) = (0, None, 0);
            for child in primitive
                .iter()
                .filter(|child| parent(child) == Some(signature.name.as_str()))
            {
                children += 1;
                match scopes.get(child.name.as_str()) {
                    Some(scope) => sum += scope,
                    None if unscoped.is_none() => unscoped = Some(child.name.as_str()),
                    None => continue 'signatures,
                }
            }
            if children == 0 {
                continue;
            }
            match (scopes.get(signature.name.as_str()).copied(), unscoped) {
                (None, None) => scopes.insert(&signature.name, sum),
                (Some(scope), Some(child)) => scopes.insert(child, scope.saturating_sub(sum)),
                _ => continue,
            };
            changed = true;
        }
        changed
    };
    let from_overall = |scopes: &mut BTreeMap<&'m str, usize>| {
        let mut changed = false;
        for signature in primitive
            .iter()
            .filter(|signature| signature.parent.is_none())
        {
            if !scopes.contains_key(signature.name.as_str()) {
                let overall = overall.ok_or_else(|| missing(&signature.name))?;
                scopes.insert(&signature.name, overall);
                changed = true;
            }
        }
        Ok::<_, Error>(changed)
    };
    let from_parent = |scopes: &mut BTreeMap<&'m str, usize>| {
        let (mut changed, mut unreached) = (false, None);
        for signature in &primitive {
            let Some(parent) = parent(signature) else {
                continue;
            };
            if scopes.contains_key(signature.name.as_str()) {
                continue;
            }
            match scopes.get(parent).copied() {
                Some(scope) => {
                    scopes.insert(&signature.name, scope);
                    changed = true;
                }
                None => unreached = Some(signature.name.as_str()),
            }
        }
        match unreached {
            Some(name) if !changed => Err(missing(name)),
            _ => Ok(changed),
        }
    };
    loop {
        if from_children(&mut scopes) {
            while from_children(&mut scopes) {}
            continue;
        }
        if from_overall(&mut scopes)? {
            while from_overall(&mut scopes)? {}
            continue;
        }
        if from_parent(&mut scopes)? {
            while from_parent(&mut scopes)? {}
            continue;
        }
        break;
    }
    match primitive
        .iter()
        .find(|signature| !scopes.contains_key(signature.name.as_str()))
    {
        Some(signature) => Err(missing(&signature.name)),
        None => Ok(scopes),
    }
}

/// Signature indices with every parent before its children. Parents must be
/// declared, acyclic, and an `extends` parent must not be a subset signature.
pub(crate) fn hierarchy(module: &Module) -> Result<Vec<usize>, Error> {
    let position = |name: &str| {
        module
            .signatures
            .iter()
            .position(|signature| signature.name == name)
    };
    let mut order = Vec::new();
    let mut placed = vec![false; module.signatures.len()];
    while order.len() < module.signatures.len() {
        let before = order.len();
        for (index, signature) in module.signatures.iter().enumerate() {
            if placed[index] {
                continue;
            }
            let ready = match &signature.parent {
                None => true,
                Some((kind, parent)) => {
                    let parent_index = position(parent).ok_or_else(|| {
                        Error::new(ErrorKind::Type, format!("unknown parent {parent}"))
                    })?;
                    if *kind == Parent::Extends
                        && module.signatures[parent_index]
                            .parent
                            .as_ref()
                            .is_some_and(|(kind, _)| *kind == Parent::In)
                    {
                        return Err(Error::new(
                            ErrorKind::Type,
                            "a signature cannot extend a subset signature",
                        ));
                    }
                    placed[parent_index]
                }
            };
            if ready {
                placed[index] = true;
                order.push(index);
            }
        }
        if order.len() == before {
            return Err(Error::new(ErrorKind::Type, "cyclic signature hierarchy"));
        }
    }
    Ok(order)
}

impl Checker<'_> {
    /// The result type of a pred (formula) or fun (relation), checking its
    /// body once with the parameters typed by their domains.
    fn refuse_relational(&self) -> Result<(), Error> {
        if self.relational {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "quantifier domain must be unary (Alloy skolemizes only a some of a run, \
                 an all of a check and the parameters of a run pred)",
            ));
        }
        Ok(())
    }
    fn predicate(&mut self, name: &str, depth: usize) -> Result<Type, Error> {
        if let Some(kind) = self.validated.get(name) {
            // Both backends expand the body again at this call: it counts
            // as deep as when it was first checked.
            let reached = depth + self.heights[name];
            if reached > MAX_DEPTH {
                return Err(too_deep());
            }
            self.deepest = self.deepest.max(reached);
            self.relational |= self.relational_predicates.contains(name);
            return Ok(kind.clone());
        }
        let outer = std::mem::replace(&mut self.relational, false);
        let outer_deepest = std::mem::replace(&mut self.deepest, depth);
        let predicate = self
            .module
            .predicates
            .get(name)
            .ok_or_else(|| Error::new(ErrorKind::Type, format!("unknown predicate {name}")))?;
        if !self.visiting.insert(name.to_owned()) {
            return Err(Error::new(ErrorKind::Unsupported, "recursive predicates"));
        }
        let mut locals = BTreeMap::new();
        for (param, domain) in self.parameters(name, depth)? {
            locals.insert(param, Type::Relation(domain));
        }
        let kind = self.expression(&predicate.body, &locals, depth + 1)?;
        if predicate.function {
            kind.clone().columns()?;
        } else {
            kind.clone().boolean()?;
        }
        self.visiting.remove(name);
        self.validated.insert(name.to_owned(), kind.clone());
        self.heights.insert(name.to_owned(), self.deepest - depth);
        self.deepest = self.deepest.max(outer_deepest);
        if self.relational {
            self.relational_predicates.insert(name.to_owned());
        }
        self.relational |= outer;
        Ok(kind)
    }
    /// Each parameter name with the column types of its domain.
    fn parameters(&mut self, name: &str, depth: usize) -> Result<Vec<(String, Vec<u32>)>, Error> {
        let mut parameters = Vec::new();
        for param in &self.module.predicates[name].params {
            let domain = self
                .expression(&param.domain, &BTreeMap::new(), depth + 1)?
                .columns()?;
            for parameter in &param.names {
                parameters.push((parameter.clone(), domain.clone()));
            }
        }
        Ok(parameters)
    }
    fn expression(
        &mut self,
        expression: &Expr,
        locals: &BTreeMap<String, Type>,
        depth: usize,
    ) -> Result<Type, Error> {
        self.work += 1;
        if depth > MAX_DEPTH || self.work > 100_000 {
            return Err(too_deep());
        }
        self.deepest = self.deepest.max(depth);
        match expression {
            Expr::Name(name) => {
                if let Some(kind) = locals.get(name).or(self.globals.get(name)) {
                    Ok(kind.clone())
                } else {
                    if self
                        .module
                        .predicates
                        .get(name)
                        .is_some_and(|predicate| predicate.arity() > 0)
                    {
                        return Err(Error::new(
                            ErrorKind::Type,
                            format!("{name} needs arguments"),
                        ));
                    }
                    self.predicate(name, depth)
                }
            }
            Expr::Number(_) => Ok(Type::Integer),
            Expr::Apply(name, arguments)
                if !self.module.predicates.contains_key(name)
                    && crate::parser::BUILTINS.contains(&name.as_str()) =>
            {
                let expected = if name == "negate" { 1 } else { 2 };
                if arguments.len() != expected {
                    return Err(Error::new(
                        ErrorKind::Type,
                        format!("{name} takes {expected} arguments"),
                    ));
                }
                for argument in arguments {
                    self.expression(argument, locals, depth + 1)?.integer()?;
                }
                Ok(Type::Integer)
            }
            Expr::Apply(name, arguments) => {
                // An argument is evaluated in the calling state; Alloy
                // substitutes it into the body, so a temporal body would see
                // a var field's value at another state (review of #102).
                let bound: BTreeSet<String> = locals.keys().cloned().collect();
                if temporal_predicate(self.module, name, &mut BTreeSet::new())
                    && arguments.iter().any(|argument| {
                        reads_var(argument, self.module, &bound, &mut BTreeSet::new())
                    })
                {
                    return Err(Error::new(
                        ErrorKind::Unsupported,
                        format!(
                            "temporal predicate {name} called with an argument that reads a var field"
                        ),
                    ));
                }
                let kind = self.predicate(name, depth)?;
                let parameters = self.parameters(name, depth)?;
                if arguments.len() != parameters.len() {
                    return Err(Error::new(
                        ErrorKind::Type,
                        format!("{name} takes {} arguments", parameters.len()),
                    ));
                }
                for (argument, (_, domain)) in arguments.iter().zip(parameters) {
                    if self
                        .expression(argument, locals, depth + 1)?
                        .columns()?
                        .len()
                        != domain.len()
                    {
                        return Err(Error::new(ErrorKind::Type, "argument arity mismatch"));
                    }
                }
                Ok(kind)
            }
            Expr::Block(expressions) => {
                for expression in expressions {
                    self.expression(expression, locals, depth + 1)?.boolean()?;
                }
                Ok(Type::Boolean)
            }
            Expr::Unary(operator, child) => {
                let kind = self.expression(child, locals, depth + 1)?;
                match operator {
                    Unary::Not => {
                        kind.boolean()?;
                        Ok(Type::Boolean)
                    }
                    Unary::No | Unary::Some | Unary::One | Unary::Lone => {
                        kind.columns()?;
                        Ok(Type::Boolean)
                    }
                    Unary::Cardinality => {
                        kind.columns()?;
                        Ok(Type::Integer)
                    }
                    Unary::Always
                    | Unary::Eventually
                    | Unary::After
                    | Unary::Once
                    | Unary::Historically
                    | Unary::Before => {
                        kind.boolean()?;
                        Ok(Type::Boolean)
                    }
                    Unary::Prime => {
                        kind.clone().columns()?;
                        Ok(kind)
                    }
                    Unary::Transpose | Unary::Closure | Unary::Reflexive => {
                        let mut columns = kind.columns()?;
                        if columns.len() != 2 {
                            return Err(Error::new(
                                ErrorKind::Type,
                                "closure/transpose requires binary relation",
                            ));
                        }
                        if matches!(operator, Unary::Transpose) {
                            columns.swap(0, 1);
                        }
                        if matches!(operator, Unary::Reflexive) {
                            columns.fill(u32::MAX);
                        }
                        Ok(Type::Relation(columns))
                    }
                }
            }
            Expr::Conditional(test, yes, no) => {
                self.expression(test, locals, depth + 1)?.boolean()?;
                let yes = self.expression(yes, locals, depth + 1)?;
                let no = self.expression(no, locals, depth + 1)?;
                match (yes, no) {
                    (Type::Boolean, Type::Boolean) => Ok(Type::Boolean),
                    (Type::Integer, Type::Integer) => Ok(Type::Integer),
                    (Type::Relation(yes), Type::Relation(no)) if yes.len() == no.len() => Ok(
                        Type::Relation(yes.into_iter().zip(no).map(|(yes, no)| yes | no).collect()),
                    ),
                    _ => Err(Error::new(
                        ErrorKind::Type,
                        "conditional branches must have matching types or relation arities",
                    )),
                }
            }
            Expr::Binary(operator, left, right) => {
                let left = self.expression(left, locals, depth + 1)?;
                let right = self.expression(right, locals, depth + 1)?;
                if matches!(
                    operator,
                    Binary::And | Binary::Or | Binary::Implies | Binary::Iff
                ) || operator.temporal()
                {
                    left.boolean()?;
                    right.boolean()?;
                    return Ok(Type::Boolean);
                }
                let integers = matches!(left, Type::Integer) || matches!(right, Type::Integer);
                if matches!(
                    operator,
                    Binary::Less | Binary::LessEqual | Binary::Greater | Binary::GreaterEqual
                ) || integers && matches!(operator, Binary::Equal | Binary::NotEqual)
                {
                    left.integer()?;
                    right.integer()?;
                    return Ok(Type::Boolean);
                }
                let left_columns = left.columns()?;
                let right_columns = right.columns()?;
                if matches!(operator, Binary::Product) {
                    if left_columns.len() + right_columns.len() > MAX_ARITY {
                        return Err(Error::new(
                            ErrorKind::Unsupported,
                            "relations above arity four",
                        ));
                    }
                    return Ok(Type::Relation(
                        left_columns.into_iter().chain(right_columns).collect(),
                    ));
                }
                if matches!(operator, Binary::Join) {
                    // Alloy accepts a join of disjoint column types; it is
                    // empty. Only the arity is an error (plan 0079).
                    if left_columns.len() + right_columns.len() <= 2 {
                        return Err(Error::new(ErrorKind::Type, "ill-typed join"));
                    }
                    return Ok(Type::Relation(
                        left_columns[..left_columns.len() - 1]
                            .iter()
                            .chain(&right_columns[1..])
                            .copied()
                            .collect(),
                    ));
                }
                if matches!(operator, Binary::Domain | Binary::Range) {
                    let (set, relation) = if matches!(operator, Binary::Domain) {
                        (left_columns, right_columns)
                    } else {
                        (right_columns, left_columns)
                    };
                    if set.len() != 1 {
                        return Err(Error::new(ErrorKind::Type, "restriction requires a set"));
                    }
                    return Ok(Type::Relation(relation));
                }
                if left_columns.len() != right_columns.len() {
                    return Err(Error::new(ErrorKind::Type, "relation arity mismatch"));
                }
                if matches!(
                    operator,
                    Binary::Equal | Binary::NotEqual | Binary::In | Binary::NotIn
                ) {
                    return Ok(Type::Boolean);
                }
                Ok(Type::Relation(
                    left_columns
                        .into_iter()
                        .zip(right_columns)
                        .map(|(left, right)| left | right)
                        .collect(),
                ))
            }
            Expr::Quantified(quantifier, declarations, body) => {
                let comprehension = matches!(quantifier, Quantifier::Comprehension);
                let mut locals = locals.clone();
                let mut seen = BTreeSet::new();
                let mut columns = Vec::new();
                for declaration in declarations {
                    let domain = self
                        .expression(&declaration.domain, &locals, depth + 1)?
                        .columns()?;
                    if domain.len() != 1 {
                        if comprehension {
                            return Err(Error::new(
                                ErrorKind::Unsupported,
                                "a comprehension declares unary variables",
                            ));
                        }
                        self.relational = true;
                    }
                    for _ in &declaration.names {
                        columns.push(domain[0]);
                    }
                    for name in &declaration.names {
                        if !seen.insert(name) {
                            return Err(Error::new(
                                ErrorKind::Type,
                                "duplicate quantified variable",
                            ));
                        }
                        locals.insert(name.clone(), Type::Relation(domain.clone()));
                    }
                }
                self.expression(body, &locals, depth + 1)?.boolean()?;
                Ok(if comprehension {
                    Type::Relation(columns)
                } else {
                    Type::Boolean
                })
            }
        }
    }
}

/// Whether a predicate or function is temporal: its body uses a temporal
/// operator, or calls one that is (issue #107).
fn temporal_predicate(module: &Module, name: &str, visiting: &mut BTreeSet<String>) -> bool {
    /// Whether `expression` calls a temporal predicate; names bound by
    /// parameters and quantifiers are atoms, not calls (review of #110).
    fn calls(
        expression: &Expr,
        module: &Module,
        bound: &BTreeSet<String>,
        visiting: &mut BTreeSet<String>,
    ) -> bool {
        let call = |name: &str, visiting: &mut BTreeSet<String>| {
            !bound.contains(name)
                && module.predicates.contains_key(name)
                && temporal_predicate(module, name, visiting)
        };
        match expression {
            Expr::Name(name) => call(name, visiting),
            Expr::Number(_) => false,
            // An application always calls the predicate; only bare names
            // are shadowed by parameters (review of #110).
            Expr::Apply(name, arguments) => {
                (module.predicates.contains_key(name) && temporal_predicate(module, name, visiting))
                    || arguments
                        .iter()
                        .any(|argument| calls(argument, module, bound, visiting))
            }
            Expr::Block(expressions) => expressions
                .iter()
                .any(|expression| calls(expression, module, bound, visiting)),
            Expr::Unary(_, child) => calls(child, module, bound, visiting),
            Expr::Binary(_, left, right) => {
                calls(left, module, bound, visiting) || calls(right, module, bound, visiting)
            }
            Expr::Conditional(test, yes, no) => [test, yes, no]
                .into_iter()
                .any(|part| calls(part, module, bound, visiting)),
            Expr::Quantified(_, declarations, body) => {
                let mut inner = bound.clone();
                for declaration in declarations {
                    if calls(&declaration.domain, module, &inner, visiting) {
                        return true;
                    }
                    inner.extend(declaration.names.iter().cloned());
                }
                calls(body, module, &inner, visiting)
            }
        }
    }
    let Some(predicate) = module.predicates.get(name) else {
        return false;
    };
    if !visiting.insert(name.to_owned()) {
        return false;
    }
    let params: BTreeSet<String> = predicate
        .params
        .iter()
        .flat_map(|param| param.names.iter().cloned())
        .collect();
    crate::syntax::uses_temporal(&predicate.body)
        || calls(&predicate.body, module, &params, visiting)
}

/// Whether an expression reads a var field, directly or through the
/// predicates and functions it calls. Names bound by quantifiers and
/// parameters are atoms, never fields (issue #107).
fn reads_var(
    expression: &Expr,
    module: &Module,
    bound: &BTreeSet<String>,
    visiting: &mut BTreeSet<String>,
) -> bool {
    let body_reads = |name: &str, visiting: &mut BTreeSet<String>| -> bool {
        let Some(predicate) = module.predicates.get(name) else {
            return false;
        };
        if !visiting.insert(name.to_owned()) {
            return false;
        }
        let params: BTreeSet<String> = predicate
            .params
            .iter()
            .flat_map(|param| param.names.iter().cloned())
            .collect();
        reads_var(&predicate.body, module, &params, visiting)
    };
    match expression {
        Expr::Name(name) if bound.contains(name) => false,
        Expr::Name(name) => {
            module
                .fields
                .iter()
                .any(|field| field.var && &field.name == name)
                || body_reads(name, visiting)
        }
        Expr::Number(_) => false,
        Expr::Apply(name, arguments) => {
            arguments
                .iter()
                .any(|argument| reads_var(argument, module, bound, visiting))
                || body_reads(name, visiting)
        }
        Expr::Block(expressions) => expressions
            .iter()
            .any(|expression| reads_var(expression, module, bound, visiting)),
        Expr::Unary(_, child) => reads_var(child, module, bound, visiting),
        Expr::Binary(_, left, right) => {
            reads_var(left, module, bound, visiting) || reads_var(right, module, bound, visiting)
        }
        Expr::Conditional(test, yes, no) => [test, yes, no]
            .into_iter()
            .any(|part| reads_var(part, module, bound, visiting)),
        Expr::Quantified(_, declarations, body) => {
            let mut inner = bound.clone();
            for declaration in declarations {
                if reads_var(&declaration.domain, module, &inner, visiting) {
                    return true;
                }
                inner.extend(declaration.names.iter().cloned());
            }
            reads_var(body, module, &inner, visiting)
        }
    }
}
