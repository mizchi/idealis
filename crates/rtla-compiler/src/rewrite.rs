use crate::{Result, unsupported};
use rtla::ast::{
    Bound, Definition, DefinitionKind, ExceptPath, Expression, ExpressionKind as E, Pattern,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) type Names = BTreeMap<String, Expression>;

/// Operators, and the standard modules that export each of them.
pub(crate) const STANDARD_OPERATORS: &[(&[&str], &[&str])] = &[
    (
        &[
            "+", "-", "*", "\\div", "%", "^", "<", "<=", "\\leq", ">", ">=", "\\geq", "..", "Nat",
        ],
        &["Naturals", "Integers"],
    ),
    (&["Int", "-."], &["Integers"]),
    (
        &[
            "Seq",
            "Len",
            "Head",
            "Tail",
            "Append",
            "SubSeq",
            "SelectSeq",
            "\\o",
        ],
        &["Sequences"],
    ),
    (&["Cardinality"], &["FiniteSets"]),
    (&["SortSeq", "Assert"], &["TLC"]),
    (
        &["ApaFoldSet", "ApaFoldSeqLeft", "SetAsFun", "MkSeq", ":="],
        &["Apalache"],
    ),
    (
        &["Variant", "VariantTag", "VariantGetUnsafe"],
        &["Variants"],
    ),
];

pub(crate) fn identifier(name: &str, location: rtla::ast::Location) -> Expression {
    Expression {
        node: E::Identifier { name: name.into() },
        location,
    }
}

pub(crate) struct Rewriter {
    pub next: usize,
    pub strict: bool,
    pub imports: BTreeSet<String>,
    pub labels: BTreeMap<String, String>,
    pub depth: usize,
    pub namespaces: BTreeMap<String, usize>,
    pub translated: BTreeSet<String>,
    pub enabled_aliases: BTreeSet<String>,
}

impl Rewriter {
    // TLC ENABLED binds the original variable symbols in its witness even
    // when two of them read the same current variable after INSTANCE.
    fn enabled_alias_witness(
        &mut self,
        value: &Expression,
        names: &Names,
    ) -> Result<Option<Expression>> {
        fn prime_name(value: &Expression) -> Option<&str> {
            let E::Prime { expression } = &value.node else {
                return None;
            };
            let E::Identifier { name } = &expression.node else {
                return None;
            };
            Some(name)
        }
        fn primes(value: &Expression) -> Vec<&Expression> {
            use crate::analysis::{Node, analysis_children};
            let mut pending = vec![value];
            let mut result = vec![];
            while let Some(value) = pending.pop() {
                if matches!(value.node, E::Prime { .. }) {
                    result.push(value);
                } else {
                    pending.extend(
                        analysis_children(Node::Source(value))
                            .into_iter()
                            .filter_map(|edge| match edge.node {
                                Node::Source(child) => Some(child),
                                _ => None,
                            }),
                    );
                }
            }
            result
        }
        if self.enabled_aliases.is_empty() {
            return Ok(None);
        }
        let mut seen = BTreeMap::new();
        let mut collision = false;
        for prime in primes(value) {
            if let Some(symbol) = prime_name(prime)
                && self.enabled_aliases.contains(symbol)
                && let Some(Expression {
                    node: E::Identifier { name },
                    ..
                }) = names.get(symbol)
            {
                collision |= seen
                    .insert(name, symbol.to_owned())
                    .is_some_and(|prior| prior != symbol);
            }
        }
        if !collision {
            return Ok(None);
        }
        let mut operands = vec![];
        let mut pending = vec![value];
        while let Some(operand) = pending.pop() {
            if let E::And {
                operands: nested, ..
            } = &operand.node
            {
                pending.extend(nested.iter().rev());
            } else {
                operands.push(operand);
            }
        }
        let mut bound = BTreeMap::<String, String>::new();
        let mut steps = vec![];
        for operand in operands {
            let location = operand.location;
            let assignment = match &operand.node {
                E::Apply { operator, args } if operator == "=" && args.len() == 2 => {
                    prime_name(&args[0])
                        .map(|symbol| (symbol, &args[1]))
                        .or_else(|| prime_name(&args[1]).map(|symbol| (symbol, &args[0])))
                }
                _ => None,
            };
            if let Some((symbol, rhs)) = assignment
                && self.enabled_aliases.contains(symbol)
                && names
                    .get(symbol)
                    .is_some_and(|value| matches!(value.node, E::Identifier { .. }))
                && primes(rhs).is_empty()
            {
                if let Some(local) = bound.get(symbol) {
                    steps.push((
                        None,
                        Expression {
                            location,
                            node: E::Apply {
                                operator: "=".into(),
                                args: vec![identifier(local, location), rhs.clone()],
                            },
                        },
                    ));
                } else {
                    let local = self.fresh();
                    bound.insert(symbol.to_owned(), local.clone());
                    steps.push((Some(local), rhs.clone()));
                }
            } else if primes(operand).is_empty() {
                steps.push((None, operand.clone()));
            } else {
                return unsupported(
                    "ENABLED with aliased INSTANCE variables requires conjunctive assignments and state predicates",
                );
            }
        }
        let mut body = identifier("TRUE", value.location);
        for (binding, expression) in steps.into_iter().rev() {
            let location = expression.location;
            body = Expression {
                location,
                node: if let Some(name) = binding {
                    E::Exists {
                        bounds: vec![Bound {
                            pattern: Pattern::Name { name },
                            set: Expression {
                                location,
                                node: E::SetEnumeration {
                                    elements: vec![expression],
                                },
                            },
                        }],
                        body: Box::new(body),
                    }
                } else {
                    E::And {
                        operands: vec![expression, body],
                        is_bulleted: false,
                    }
                },
            };
        }
        Ok(Some(body))
    }

    fn qualifier_arguments(&self, name: &str) -> Result<()> {
        for (index, _) in name.match_indices('!') {
            if self
                .namespaces
                .get(&name[..index])
                .is_some_and(|arity| *arity != 0)
            {
                return unsupported(format!(
                    "missing arguments for module namespace {}",
                    &name[..index]
                ));
            }
        }
        Ok(())
    }

    fn namespace_selection(
        &mut self,
        value: &Expression,
        names: &Names,
    ) -> Result<Option<Expression>> {
        let E::Selection {
            expression,
            selectors,
        } = &value.node
        else {
            return Ok(None);
        };
        let (path, args) = match &expression.node {
            E::Identifier { name } => (name, vec![]),
            E::Apply { operator, args } => (operator, args.clone()),
            _ => return Ok(None),
        };
        let Some(arity) = self.namespaces.get(path) else {
            return Ok(None);
        };
        self.qualifier_arguments(path)?;
        if args.len() != *arity {
            return unsupported(format!("module namespace {path} expects {arity} arguments"));
        }
        let mut path = path.clone();
        let mut arguments = args;
        for (index, selector) in selectors.iter().enumerate() {
            let rtla::ast::Selector::Name { name, args } = selector else {
                return unsupported("expected a member name after module namespace");
            };
            path.push('!');
            path.push_str(name);
            arguments.extend(args.clone());
            if let Some(arity) = self.namespaces.get(&path) {
                if args.len() != *arity {
                    return unsupported(format!(
                        "module namespace {path} expects {arity} arguments"
                    ));
                }
                continue;
            }
            let Some(Expression {
                node: E::Identifier { name },
                ..
            }) = names.get(&path)
            else {
                return unsupported(format!("unknown module member {path}"));
            };
            let mut result = Expression {
                location: value.location,
                node: E::Apply {
                    operator: name.clone(),
                    args: arguments,
                },
            };
            if index + 1 < selectors.len() {
                result = Expression {
                    location: value.location,
                    node: E::Selection {
                        expression: Box::new(result),
                        selectors: selectors[index + 1..].to_vec(),
                    },
                };
            }
            self.expression(&mut result, names)?;
            return Ok(Some(result));
        }
        unsupported("module namespace is not an executable expression")
    }
    fn selection(
        &self,
        name: &str,
        args: Vec<Expression>,
        names: &Names,
        location: rtla::ast::Location,
    ) -> Option<Expression> {
        for (index, _) in name.match_indices('!').rev() {
            if let Some(expression) = names.get(&name[..index]) {
                let mut selectors: Vec<_> = name[index + 1..]
                    .split('!')
                    .map(|name| rtla::ast::Selector::Name {
                        name: name.into(),
                        args: vec![],
                    })
                    .collect();
                if let Some(rtla::ast::Selector::Name { args: actuals, .. }) = selectors.last_mut()
                {
                    *actuals = args;
                }
                return Some(Expression {
                    location,
                    node: E::Selection {
                        expression: Box::new(expression.clone()),
                        selectors,
                    },
                });
            }
        }
        None
    }
    fn imported(&self, operator: &str) -> Result<()> {
        if !self.strict {
            return Ok(());
        }
        let permitted = STANDARD_OPERATORS
            .iter()
            .find(|(operators, _)| operators.contains(&operator))
            .is_none_or(|(_, modules)| {
                let imported = |name: &&str| self.imports.contains(*name);
                // The compile functions also take the arithmetic that Sequences
                // and FiniteSets use without exporting it. An analysis does not:
                // `order` refuses it.
                modules.iter().any(imported)
                    || modules.contains(&"Naturals")
                        && ["Sequences", "FiniteSets"].iter().any(imported)
            });
        if !permitted {
            return unsupported(format!(
                "operator {operator} is not imported in its defining module"
            ));
        }
        Ok(())
    }
    pub fn fresh(&mut self) -> String {
        let name = format!("$linked{}", self.next);
        self.next += 1;
        name
    }

    fn pattern(
        &mut self,
        pattern: &mut Pattern,
        names: &mut Names,
        location: rtla::ast::Location,
    ) -> Result<()> {
        let entries = match pattern {
            Pattern::Name { name } => std::slice::from_mut(name),
            Pattern::Tuple { names } => names.as_mut_slice(),
        };
        for name in entries {
            if self.strict && names.contains_key(name) {
                return unsupported(format!("duplicate bound name {name}"));
            }
            let fresh = self.fresh();
            names.insert(name.clone(), identifier(&fresh, location));
            *name = fresh;
        }
        Ok(())
    }

    fn bounds(&mut self, bounds: &mut [Bound], names: &mut Names) -> Result<()> {
        for bound in bounds {
            self.expression(&mut bound.set, names)?;
            self.pattern(&mut bound.pattern, names, bound.set.location)?;
        }
        Ok(())
    }

    pub fn definition(&mut self, definition: &mut Definition, names: &Names) -> Result<()> {
        let mut names = names.clone();
        match &mut definition.head {
            DefinitionKind::Operator { params } => {
                for param in params {
                    if self.strict && names.contains_key(&param.name) {
                        return unsupported(format!("duplicate lexical parameter {}", param.name));
                    }
                    let fresh = self.fresh();
                    names.insert(param.name.clone(), identifier(&fresh, param.location));
                    param.name = fresh;
                }
            }
            DefinitionKind::Function { bounds } => self.bounds(bounds, &mut names)?,
        }
        self.expression(&mut definition.body, &names)
    }

    pub fn expression(&mut self, value: &mut Expression, names: &Names) -> Result<()> {
        if self.depth >= 64 {
            return unsupported("module AST depth exceeds 64");
        }
        self.depth += 1;
        let result = self.expression_inner(value, names);
        self.depth -= 1;
        result
    }

    fn let_definitions(
        &mut self,
        definitions: &mut [Definition],
        body: &mut Expression,
        names: &Names,
    ) -> Result<()> {
        let mut names = names.clone();
        for definition in definitions.iter_mut() {
            let standard = match definition.name.as_str() {
                "SelectSeq" => self.imports.contains("Sequences"),
                "SortSeq" | "Assert" => self.imports.contains("TLC"),
                _ => false,
            };
            if self.strict && (names.contains_key(&definition.name) || standard) {
                return unsupported(format!("duplicate LET definition {}", definition.name));
            }
            let fresh = self.fresh();
            if self.translated.contains(&definition.name) {
                self.translated.insert(fresh.clone());
            }
            let label = self
                .labels
                .get(&definition.name)
                .unwrap_or(&definition.name)
                .clone();
            self.labels.insert(fresh.clone(), label);
            names.insert(
                definition.name.clone(),
                identifier(&fresh, definition.location),
            );
            definition.name = fresh;
        }
        for definition in definitions {
            let strict = self.strict;
            self.strict &= !self.translated.contains(&definition.name);
            let result = self.definition(definition, &names);
            self.strict = strict;
            result?;
        }
        self.expression(body, &names)?;
        Ok(())
    }

    fn expression_inner(&mut self, value: &mut Expression, names: &Names) -> Result<()> {
        if let Some(result) = self.namespace_selection(value, names)? {
            *value = result;
            return Ok(());
        }
        match &mut value.node {
            E::Identifier { name } => {
                if let Some(replacement) = names.get(name) {
                    *value = replacement.clone();
                } else if let Some(selection) = self.selection(name, vec![], names, value.location)
                {
                    *value = selection;
                } else if self.strict
                    && !["TRUE", "FALSE", "BOOLEAN", "STRING", "Nat", "Int"]
                        .contains(&name.as_str())
                    && !matches!(
                        name.as_str(),
                        "DOMAIN"
                            | "SUBSET"
                            | "UNION"
                            | "ENABLED"
                            | "UNCHANGED"
                            | "Len"
                            | "Head"
                            | "Tail"
                            | "Append"
                            | "Cardinality"
                            | "SetAsFun"
                    )
                    && name.starts_with(char::is_alphabetic)
                {
                    return unsupported(format!("unresolved module identifier {name}"));
                } else {
                    self.imported(name)?;
                }
            }
            E::Apply { operator, args } => {
                self.qualifier_arguments(operator)?;
                for argument in args.iter_mut() {
                    self.expression(argument, names)?;
                }
                if let Some(replacement) = names.get(operator) {
                    if let E::Identifier { name } = &replacement.node {
                        *operator = name.clone();
                    } else if let E::Apply {
                        operator: target,
                        args: leading,
                    } = &replacement.node
                    {
                        let mut arguments = leading.clone();
                        arguments.append(args);
                        *operator = target.clone();
                        *args = arguments;
                    } else if let E::Lambda { params, body } = &replacement.node {
                        if params.len() != args.len() {
                            return unsupported(
                                "INSTANCE operator replacement has the wrong arity",
                            );
                        }
                        let name = self.fresh();
                        let call = Expression {
                            location: value.location,
                            node: E::Apply {
                                operator: name.clone(),
                                args: args.clone(),
                            },
                        };
                        let definition = Definition {
                            name,
                            head: DefinitionKind::Operator {
                                params: params.clone(),
                            },
                            body: *body.clone(),
                            is_local: false,
                            is_recursive: false,
                            location: value.location,
                        };
                        value.node = E::Let {
                            definitions: vec![definition],
                            body: Box::new(call),
                        };
                    } else if args.is_empty() {
                        *value = replacement.clone();
                    } else {
                        return unsupported("INSTANCE replacement is not an operator");
                    }
                } else if let Some(selection) =
                    self.selection(operator, args.clone(), names, value.location)
                {
                    *value = selection;
                } else if self.strict
                    && operator.starts_with(char::is_alphabetic)
                    && ![
                        "Cardinality",
                        "DOMAIN",
                        "SUBSET",
                        "UNION",
                        "Len",
                        "Head",
                        "Tail",
                        "Append",
                        "SubSeq",
                        "SelectSeq",
                        "SortSeq",
                        "Assert",
                        "Seq",
                        "ApaFoldSet",
                        "ApaFoldSeqLeft",
                        "SetAsFun",
                        "MkSeq",
                        "Variant",
                        "VariantTag",
                        "VariantGetUnsafe",
                    ]
                    .contains(&operator.as_str())
                {
                    return unsupported(format!("unresolved module operator {operator}"));
                } else {
                    self.imported(operator)?;
                }
            }
            E::Lambda { params, body } => {
                let mut names = names.clone();
                for param in params {
                    if self.strict && names.contains_key(&param.name) {
                        return unsupported(format!("duplicate lexical parameter {}", param.name));
                    }
                    let fresh = self.fresh();
                    names.insert(param.name.clone(), identifier(&fresh, param.location));
                    param.name = fresh;
                }
                self.expression(body, &names)?;
            }
            E::LetModule {
                definitions,
                instances,
                body,
                ..
            } => {
                if instances
                    .iter()
                    .any(|instance| instance.module != "$linked")
                {
                    return unsupported("unresolved LET module definitions");
                }
                let previous = self.namespaces.clone();
                for instance in instances {
                    if let Some(name) = &instance.name {
                        self.namespaces.insert(name.clone(), instance.params.len());
                    }
                }
                let result = self.let_definitions(definitions, body, names);
                self.namespaces = previous;
                result?;
                value.node = E::Let {
                    definitions: definitions.clone(),
                    body: body.clone(),
                };
            }
            E::AssumeProve { .. } => {
                return unsupported("ASSUME/PROVE is a proof statement, not an executable value");
            }
            E::Selection {
                expression,
                selectors,
            } => {
                self.expression(expression, names)?;
                for selector in selectors {
                    if let rtla::ast::Selector::Name { args, .. }
                    | rtla::ast::Selector::Arguments { args } = selector
                    {
                        for argument in args {
                            self.expression(argument, names)?;
                        }
                    }
                }
            }
            E::And { operands, .. } | E::Or { operands, .. } => {
                for operand in operands {
                    self.expression(operand, names)?;
                }
            }
            E::Enabled { expression } => {
                if let Some(mut witness) = self.enabled_alias_witness(expression, names)? {
                    self.expression(&mut witness, names)?;
                    **expression = witness;
                } else {
                    self.expression(expression, names)?;
                }
            }
            E::Prime { expression }
            | E::Unchanged { expression }
            | E::Always { expression }
            | E::Eventually { expression } => self.expression(expression, names)?,
            E::If {
                condition,
                consequent,
                alternative,
            } => {
                self.expression(condition, names)?;
                self.expression(consequent, names)?;
                self.expression(alternative, names)?;
            }
            E::Case { arms, other } => {
                for arm in arms {
                    self.expression(&mut arm.condition, names)?;
                    self.expression(&mut arm.body, names)?;
                }
                if let Some(other) = other {
                    self.expression(other, names)?;
                }
            }
            E::Let { definitions, body } => self.let_definitions(definitions, body, names)?,
            E::Forall { bounds, body }
            | E::Exists { bounds, body }
            | E::FunctionConstruction { bounds, body } => {
                let mut names = names.clone();
                self.bounds(bounds, &mut names)?;
                self.expression(body, &names)?;
            }
            E::UnboundedQuantifier { .. } => return unsupported("unbounded module quantification"),
            E::Choose { pattern, set, body } => {
                if let Some(set) = set {
                    self.expression(set, names)?;
                }
                let mut names = names.clone();
                self.pattern(pattern, &mut names, value.location)?;
                self.expression(body, &names)?;
            }
            E::SetEnumeration { elements } | E::Tuple { elements } => {
                for element in elements {
                    self.expression(element, names)?;
                }
            }
            E::SetFilter { bound, predicate } => {
                let mut names = names.clone();
                self.bounds(std::slice::from_mut(bound), &mut names)?;
                self.expression(predicate, &names)?;
            }
            E::SetMap { expression, bounds } => {
                let mut names = names.clone();
                self.bounds(bounds, &mut names)?;
                self.expression(expression, &names)?;
            }
            E::FunctionSet { domain, range } => {
                self.expression(domain, names)?;
                self.expression(range, names)?;
            }
            E::Record { fields } | E::RecordSet { fields } => {
                for field in fields {
                    self.expression(&mut field.value, names)?;
                }
            }
            E::Except { function, updates } => {
                self.expression(function, names)?;
                for update in updates {
                    for path in &mut update.path {
                        if let ExceptPath::Index { args } = path {
                            for argument in args {
                                self.expression(argument, names)?;
                            }
                        }
                    }
                    self.expression(&mut update.value, names)?;
                }
            }
            E::FunctionApplication { function, args } => {
                self.expression(function, names)?;
                for argument in args {
                    self.expression(argument, names)?;
                }
            }
            E::Bracket { args } => {
                for argument in args {
                    self.expression(argument, names)?;
                }
            }
            E::FieldAccess { record, .. } => self.expression(record, names)?,
            E::Product { factors } => {
                for factor in factors {
                    self.expression(factor, names)?;
                }
            }
            E::BoxAction { action, subscript }
            | E::AngleAction { action, subscript }
            | E::WeakFairness { action, subscript }
            | E::StrongFairness { action, subscript } => {
                self.expression(action, names)?;
                self.expression(subscript, names)?;
            }
            E::Label { body, params, .. } => {
                for param in params {
                    if let Some(replacement) = names.get(param) {
                        let E::Identifier { name } = &replacement.node else {
                            return unsupported("label parameter is not a lexical name");
                        };
                        *param = name.clone();
                    }
                }
                self.expression(body, names)?;
            }
            E::Number { .. }
            | E::Integer { .. }
            | E::Decimal { .. }
            | E::String { .. }
            | E::ExceptAt => {}
        }
        Ok(())
    }
}
