//! SANY's scopes: a name is visible only after its declaration or import.
//!
//! The linker resolves the names of a module or LET all at once, so it also
//! finds a declaration that comes too late. It also lets operator symbols pass
//! that no declaration and no imported module defines. This pass reads the same
//! sources in order and reports both. Like the linker, it starts at the root
//! and reads only what that imports: there the linker has resolved every other
//! name, refused cyclic imports and limited the depth.

use crate::levels::children;
use crate::link::STANDARD;
use crate::rewrite::STANDARD_OPERATORS;
use crate::symbols::builtin;
use crate::{Result, unsupported};
use rtla::ast::{
    Bound, Declaration, Definition, DefinitionKind, Expression, ExpressionKind as E, Instance,
    Location, Module, Pattern,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// Operators that TLC exports and that this frontend does not compile.
const UNCOMPILED: (&[&str], &[&str]) = (&[":>", "@@"], &["TLC"]);

fn standard_operators()
-> impl Iterator<Item = &'static (&'static [&'static str], &'static [&'static str])> {
    STANDARD_OPERATORS.iter().chain([&UNCOMPILED])
}

/// What a module gives to those that import it.
#[derive(Default)]
struct Interface<'a> {
    /// Constants and variables: EXTENDS shares them, INSTANCE substitutes them.
    parameters: BTreeSet<&'a str>,
    /// Operators and named instances.
    names: BTreeSet<&'a str>,
}

/// A part of a module or LET that reads or declares names.
#[derive(Clone, Copy)]
enum Unit<'a> {
    Declaration(&'a Declaration),
    Definition(&'a Definition),
    Instance(&'a Instance),
    Assumption(&'a Expression),
}

impl Unit<'_> {
    fn location(self) -> Location {
        match self {
            Self::Declaration(unit) => unit.location,
            Self::Definition(unit) => unit.location,
            Self::Instance(unit) => unit.location,
            Self::Assumption(unit) => unit.location,
        }
    }
}

struct Order<'a> {
    modules: BTreeMap<&'a str, &'a Module>,
    interfaces: BTreeMap<&'a str, Rc<Interface<'a>>>,
    /// Modules that something read so far imports, still to be read.
    imported: Vec<&'a Module>,
    module: &'a str,
    /// The names in scope here, with the number of declarations of each.
    visible: HashMap<&'a str, usize>,
    /// The same names in the order of their declarations.
    entered: Vec<&'a str>,
    /// Every name that the enclosing scopes declare anywhere, inner scope last.
    declared: Vec<HashMap<&'a str, Location>>,
}

fn names(pattern: &Pattern) -> &[String] {
    match pattern {
        Pattern::Name { name } => std::slice::from_ref(name),
        Pattern::Tuple { names } => names,
    }
}

/// The part of a name to look up: `I!Op` needs only I; `!!` is an operator.
fn head(name: &str) -> &str {
    match name.split_once('!') {
        Some((instance, _)) if !instance.is_empty() => instance,
        _ => name,
    }
}

impl<'a> Order<'a> {
    fn interface(&mut self, name: &'a str) -> Rc<Interface<'a>> {
        if let Some(interface) = self.interfaces.get(name) {
            return interface.clone();
        }
        let mut result = Interface::default();
        if STANDARD.contains(&name) {
            for (operators, _) in
                standard_operators().filter(|(_, modules)| modules.contains(&name))
            {
                result.names.extend(*operators);
            }
        } else if let Some(module) = self.modules.get(name).copied() {
            self.imported.push(module);
            for extended in &module.extends {
                let extended = self.interface(extended);
                result.parameters.extend(&extended.parameters);
                result.names.extend(&extended.names);
            }
            result.parameters.extend(
                module
                    .constants
                    .iter()
                    .chain(&module.variables)
                    .map(|declaration| declaration.name.as_str()),
            );
            result.names.extend(
                module
                    .definitions
                    .iter()
                    .filter(|definition| !definition.is_local)
                    .map(|definition| definition.name.as_str()),
            );
            for instance in module.instances.iter().filter(|entry| !entry.is_local) {
                result.names.extend(self.introduced(instance));
            }
        }
        let result = Rc::new(result);
        self.interfaces.insert(name, result.clone());
        result
    }

    fn introduced(&mut self, instance: &'a Instance) -> BTreeSet<&'a str> {
        match &instance.name {
            Some(name) => BTreeSet::from([name.as_str()]),
            None => self.interface(&instance.module).names.clone(),
        }
    }

    fn enter(&mut self, name: &'a str) {
        *self.visible.entry(name).or_default() += 1;
        self.entered.push(name);
    }

    fn leave(&mut self, mark: usize) {
        for name in self.entered.drain(mark..) {
            if let Some(count) = self.visible.get_mut(name) {
                *count -= 1;
                if *count == 0 {
                    self.visible.remove(name);
                }
            }
        }
    }

    fn is_visible(&self, name: &str) -> bool {
        self.visible.contains_key(head(name))
    }

    /// Why a name that is declared somewhere is not in scope here.
    fn too_early(&self, name: &str, at: Location) -> Option<String> {
        if self.is_visible(name) {
            return None;
        }
        let declared = self
            .declared
            .iter()
            .rev()
            .find_map(|scope| scope.get(head(name)))?;
        let relation = if declared.start > at.start {
            "declared later"
        } else {
            "used in its own declaration"
        };
        Some(format!("{relation}, at line {}", declared.line))
    }

    /// Why nothing defines a name. The linker has done this for all but the
    /// operator symbols and the names of the standard modules.
    fn undefined(&self, name: &str) -> Option<String> {
        if self.is_visible(name) || builtin(name) {
            return None;
        }
        if let Some((_, modules)) = standard_operators().find(|(names, _)| names.contains(&name)) {
            return Some(format!("defined in {}, which is not imported", modules[0]));
        }
        name.starts_with(|first: char| !first.is_alphanumeric() && first != '_')
            .then(|| "not defined".into())
    }

    fn refuse(&self, problem: String, at: Location, reason: String) -> Result<()> {
        unsupported(format!(
            "{problem}. Module {}, line {}, column {}: {reason}",
            self.module, at.line, at.column
        ))
    }

    fn reference(&self, name: &str, at: Location) -> Result<()> {
        match self.too_early(name, at).or_else(|| self.undefined(name)) {
            Some(reason) => self.refuse(format!("Unknown operator: `{name}'"), at, reason),
            None => Ok(()),
        }
    }

    fn module(&mut self, module: &'a Module) -> Result<()> {
        self.module = &module.name;
        for extended in &module.extends {
            let extended = self.interface(extended);
            for name in extended.parameters.iter().chain(&extended.names) {
                self.enter(name);
            }
        }
        self.scope(
            [&module.constants, &module.variables, &module.recursive]
                .into_iter()
                .flatten()
                .map(Unit::Declaration)
                .chain(module.definitions.iter().map(Unit::Definition))
                .chain(module.instances.iter().map(Unit::Instance))
                .chain(
                    module
                        .assumptions
                        .iter()
                        .map(|assumption| Unit::Assumption(&assumption.expression)),
                )
                .collect(),
            None,
        )?;
        self.leave(0);
        Ok(())
    }

    /// Read the units of a module or LET in order, then the body of the LET.
    fn scope(&mut self, mut units: Vec<Unit<'a>>, body: Option<&'a Expression>) -> Result<()> {
        units.sort_by_key(|unit| unit.location().start);
        let mark = self.entered.len();
        let mut declared = HashMap::new();
        let mut introduced = vec![];
        for unit in &units {
            let names = match *unit {
                Unit::Declaration(unit) => BTreeSet::from([unit.name.as_str()]),
                Unit::Definition(unit) => BTreeSet::from([unit.name.as_str()]),
                Unit::Instance(unit) => self.introduced(unit),
                Unit::Assumption(_) => BTreeSet::new(),
            };
            for name in &names {
                declared.entry(*name).or_insert(unit.location());
            }
            introduced.push(names);
        }
        self.declared.push(declared);
        for (unit, names) in units.into_iter().zip(introduced) {
            let inner = self.entered.len();
            match unit {
                Unit::Declaration(_) => {}
                Unit::Definition(unit) => self.definition(unit)?,
                Unit::Instance(unit) => self.instance(unit)?,
                Unit::Assumption(expression) => self.expression(expression)?,
            }
            self.leave(inner);
            for name in names {
                self.enter(name);
            }
        }
        if let Some(body) = body {
            self.expression(body)?;
        }
        self.declared.pop();
        self.leave(mark);
        Ok(())
    }

    fn definition(&mut self, definition: &'a Definition) -> Result<()> {
        match &definition.head {
            DefinitionKind::Operator { params } => {
                for param in params {
                    self.enter(&param.name);
                }
            }
            // A function may call itself in its body, not in its domain.
            DefinitionKind::Function { bounds } => {
                self.bounds(bounds, definition.location)?;
                self.enter(&definition.name);
            }
        }
        self.expression(&definition.body)
    }

    fn instance(&mut self, instance: &'a Instance) -> Result<()> {
        for param in &instance.params {
            self.enter(&param.name);
        }
        for substitution in &instance.substitutions {
            self.expression(&substitution.expression)?;
        }
        // A parameter without a substitution takes the name in scope here.
        for name in &self.interface(&instance.module).parameters {
            if !instance.substitutions.iter().any(|by| by.name == **name)
                && let Some(reason) = self.too_early(name, instance.location)
            {
                return self.refuse(
                    format!(
                        "Substitution missing for symbol {name} of module {}",
                        instance.module
                    ),
                    instance.location,
                    reason,
                );
            }
        }
        Ok(())
    }

    /// Read the sets of a group of bounds, then bring its names into scope.
    fn bounds(&mut self, bounds: &'a [Bound], at: Location) -> Result<()> {
        self.bind(
            bounds
                .iter()
                .flat_map(|bound| names(&bound.pattern))
                .collect(),
            bounds.iter().map(|bound| &bound.set),
            at,
        )
    }

    fn bind(
        &mut self,
        names: Vec<&'a String>,
        sets: impl IntoIterator<Item = &'a Expression>,
        at: Location,
    ) -> Result<()> {
        self.declared
            .push(names.iter().map(|name| (name.as_str(), at)).collect());
        for set in sets {
            self.expression(set)?;
        }
        self.declared.pop();
        for name in names {
            self.enter(name);
        }
        Ok(())
    }

    fn expression(&mut self, value: &'a Expression) -> Result<()> {
        let at = value.location;
        let mark = self.entered.len();
        match &value.node {
            E::Identifier { name } => self.reference(name, at)?,
            E::Apply { operator, args } => {
                self.reference(operator, at)?;
                for argument in args {
                    self.expression(argument)?;
                }
            }
            E::Let { definitions, body } => self.scope(
                definitions.iter().map(Unit::Definition).collect(),
                Some(body),
            )?,
            E::LetModule {
                definitions,
                instances,
                recursive,
                body,
            } => self.scope(
                recursive
                    .iter()
                    .map(Unit::Declaration)
                    .chain(definitions.iter().map(Unit::Definition))
                    .chain(instances.iter().map(Unit::Instance))
                    .collect(),
                Some(body),
            )?,
            E::Lambda { params, body } => {
                for param in params {
                    self.enter(&param.name);
                }
                self.expression(body)?;
            }
            E::Forall { bounds, body }
            | E::Exists { bounds, body }
            | E::FunctionConstruction { bounds, body }
            | E::SetMap {
                bounds,
                expression: body,
            } => {
                self.bounds(bounds, at)?;
                self.expression(body)?;
            }
            E::SetFilter { bound, predicate } => {
                self.bounds(std::slice::from_ref(&**bound), at)?;
                self.expression(predicate)?;
            }
            E::Choose { pattern, set, body } => {
                self.bind(names(pattern).iter().collect(), set.as_deref(), at)?;
                self.expression(body)?;
            }
            E::UnboundedQuantifier { names, body, .. } => {
                for name in names {
                    self.enter(name);
                }
                self.expression(body)?;
            }
            _ => {
                for child in children(value) {
                    self.expression(child)?;
                }
            }
        }
        self.leave(mark);
        Ok(())
    }
}

pub(crate) fn validate(root: &Module, dependencies: &[Module]) -> Result<()> {
    let mut order = Order {
        modules: dependencies
            .iter()
            .map(|module| (module.name.as_str(), module))
            .collect(),
        interfaces: BTreeMap::new(),
        imported: vec![],
        module: &root.name,
        visible: HashMap::new(),
        entered: vec![],
        declared: vec![],
    };
    order.module(root)?;
    while let Some(module) = order.imported.pop() {
        order.module(module)?;
    }
    Ok(())
}
