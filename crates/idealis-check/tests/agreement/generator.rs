//! Small random models from a fixed grammar (issue #286): one or two sorts,
//! sets of their atoms, an optional phase enum and an optional natural
//! number in a small scope, guards and updates drawn from a few forms, and a
//! short `steps` bound. Each model is a function of its seed alone.

/// splitmix64: no dependency, same sequence on every platform.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `low..=high`.
    fn range(&mut self, low: usize, high: usize) -> usize {
        low + (self.next() % (high - low + 1) as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.range(0, items.len() - 1)]
    }
}

#[derive(Clone, Debug)]
enum Var {
    Set { name: String, sort: usize },
    Phase,
    Nat,
}

impl Var {
    fn name(&self) -> &str {
        match self {
            Var::Set { name, .. } => name,
            Var::Phase => "ph",
            Var::Nat => "n",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Behavior {
    name: String,
    param: Option<usize>,
    guard: Vec<String>,
    update: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Property {
    pub name: String,
    /// The behavior a `transition ... on` property names.
    action: Option<String>,
    text: String,
}

/// A generated model, kept as parts so it can be shrunk.
#[derive(Clone, Debug)]
pub struct Generated {
    name: String,
    sorts: Vec<usize>,
    phases: Option<usize>,
    int_max: Option<usize>,
    vars: Vec<Var>,
    behaviors: Vec<Behavior>,
    properties: Vec<Property>,
    steps: usize,
}

const SORTS: [&str; 2] = ["A", "B"];
const PARAMS: [&str; 2] = ["x", "y"];

struct Context<'a> {
    model: &'a Generated,
    param: Option<usize>,
}

impl Context<'_> {
    fn sets(&self) -> Vec<(&str, usize)> {
        self.model
            .vars
            .iter()
            .filter_map(|v| match v {
                Var::Set { name, sort } => Some((name.as_str(), *sort)),
                _ => None,
            })
            .collect()
    }

    fn condition(&self, random: &mut Random) -> String {
        let mut forms: Vec<String> = Vec::new();
        for (name, sort) in self.sets() {
            let size = self.model.sorts[sort];
            forms.push(format!("no {name}"));
            forms.push(format!("some {name}"));
            forms.push(format!("#{name} < {}", random.range(1, size)));
            forms.push(format!("#{name} = {}", random.range(0, size)));
            if self.param == Some(sort) {
                let x = PARAMS[sort];
                forms.push(format!("{x} in {name}"));
                forms.push(format!("{x} not in {name}"));
            }
            for (other, other_sort) in self.sets() {
                if other != name && other_sort == sort {
                    forms.push(format!("{name} in {other}"));
                    forms.push(format!(
                        "all z: {} | z in {name} implies z not in {other}",
                        SORTS[sort]
                    ));
                }
            }
            forms.push(format!("some z: {} | z not in {name}", SORTS[sort]));
        }
        if let Some(phases) = self.model.phases {
            let k = random.range(0, phases - 1);
            forms.push(format!("ph = P{k}"));
            forms.push(format!("ph != P{k}"));
        }
        if let Some(max) = self.model.int_max {
            forms.push(format!("n < {}", random.range(1, max)));
            forms.push(format!("n = {}", random.range(0, max)));
        }
        random.pick(&forms).clone()
    }

    fn assignment(&self, var: &Var, random: &mut Random) -> String {
        match var {
            Var::Set { name, sort } => {
                let mut forms = vec![
                    format!("{name} = none"),
                    format!("{name} = {}", SORTS[*sort]),
                ];
                if self.param == Some(*sort) {
                    let x = PARAMS[*sort];
                    forms.push(format!("{name} = {name} + {x}"));
                    forms.push(format!("{name} = {name} + {x}"));
                    forms.push(format!("{name} = {name} - {x}"));
                }
                for (other, other_sort) in self.sets() {
                    if other != name && other_sort == *sort {
                        forms.push(format!("{name} = {name} + {other}"));
                    }
                }
                random.pick(&forms).clone()
            }
            Var::Phase => format!("ph = P{}", random.range(0, self.model.phases.unwrap() - 1)),
            Var::Nat => random
                .pick(&["n = n + 1", "n = n + 1", "n = 0"])
                .to_string(),
        }
    }
}

impl Generated {
    pub fn new(seed: u64) -> Self {
        let mut random = Random::new(seed);
        let sorts: Vec<usize> = (0..random.range(1, 2))
            .map(|_| random.range(1, 3))
            .collect();
        let mut model = Generated {
            name: format!("R{seed}"),
            phases: random.chance(50).then(|| random.range(2, 3)),
            int_max: random.chance(40).then(|| random.range(1, 3)),
            sorts,
            vars: Vec::new(),
            behaviors: Vec::new(),
            properties: Vec::new(),
            steps: random.range(1, 4),
        };
        for i in 0..random.range(1, 2) {
            let sort = random.range(0, model.sorts.len() - 1);
            model.vars.push(Var::Set {
                name: format!("s{i}"),
                sort,
            });
        }
        if model.phases.is_some() {
            model.vars.push(Var::Phase);
        }
        if model.int_max.is_some() {
            model.vars.push(Var::Nat);
        }
        for i in 0..random.range(1, 3) {
            let param = random
                .chance(70)
                .then(|| random.range(0, model.sorts.len() - 1));
            let context = Context {
                model: &model,
                param,
            };
            let guard = (0..random.range(0, 2))
                .map(|_| context.condition(&mut random))
                .collect();
            let mut assigned: Vec<Var> = model.vars.clone();
            let mut update = Vec::new();
            for _ in 0..random.range(1, 2) {
                if assigned.is_empty() {
                    break;
                }
                let at = random.range(0, assigned.len() - 1);
                let var = assigned.remove(at);
                update.push(context.assignment(&var, &mut random));
            }
            model.behaviors.push(Behavior {
                name: format!("act{i}"),
                param,
                guard,
                update,
            });
        }
        let context = Context {
            model: &model,
            param: None,
        };
        let mut properties = Vec::new();
        for i in 0..random.range(1, 2) {
            let text = if random.chance(40) {
                format!(
                    "({}) implies ({})",
                    context.condition(&mut random),
                    context.condition(&mut random)
                )
            } else {
                context.condition(&mut random)
            };
            properties.push(Property {
                action: None,
                name: format!("Inv{i}"),
                text: format!("invariant Inv{i} {{ {text} }}"),
            });
        }
        for i in 0..random.range(1, 2) {
            let text = format!(
                "{}, {}",
                context.condition(&mut random),
                context.condition(&mut random)
            );
            properties.push(Property {
                action: None,
                name: format!("Reach{i}"),
                text: format!("reachable Reach{i} {{ {text} }}"),
            });
        }
        if random.chance(30) {
            let var = random.pick(&model.vars).name().to_owned();
            let action = random.range(0, model.behaviors.len() - 1);
            properties.push(Property {
                action: Some(format!("act{action}")),
                name: "Step0".into(),
                text: format!(
                    "transition Step0 on act{action} {{ ({}) implies unchanged({var}) }}",
                    context.condition(&mut random)
                ),
            });
        }
        if random.chance(30) {
            properties.push(Property {
                action: None,
                name: "Eventually0".into(),
                text: format!(
                    "eventually Eventually0 {{ {} }}",
                    context.condition(&mut random)
                ),
            });
        }
        if random.chance(20) {
            properties.push(Property {
                action: None,
                name: "Leads0".into(),
                text: format!(
                    "leads_to Leads0 {{ {} }} {{ {} }}",
                    context.condition(&mut random),
                    context.condition(&mut random)
                ),
            });
        }
        // Drawn last so the properties above stay what each seed gave
        // before deadlock properties existed (#274).
        if random.chance(25) {
            let unless = if random.chance(60) {
                format!(" unless {{ {} }}", context.condition(&mut random))
            } else {
                String::new()
            };
            properties.push(Property {
                action: None,
                name: "Stuck0".into(),
                text: format!("deadlock Stuck0{unless}"),
            });
        }
        // Drawn after those for the same reason (#441).
        if random.chance(60) {
            let condition = if random.chance(50) {
                context.condition(&mut random)
            } else {
                format!(
                    "{}, {}",
                    context.condition(&mut random),
                    context.condition(&mut random)
                )
            };
            properties.push(Property {
                action: None,
                name: "Escape0".into(),
                text: format!("always reachable Escape0 {{ {condition} }}"),
            });
        }
        // Drawn after that for the same reason (#442).
        if random.chance(60) {
            let condition = context.condition(&mut random);
            let unless = context.condition(&mut random);
            properties.push(Property {
                action: None,
                name: "Escape1".into(),
                text: format!("always reachable Escape1 {{ {condition} }} unless {{ {unless} }}"),
            });
        }
        // Drawn after that for the same reason: one question for each atom
        // of a sort (#443).
        if !model.sorts.is_empty() && random.chance(60) {
            let sort = random.range(0, model.sorts.len() - 1);
            let context = Context {
                model: &model,
                param: Some(sort),
            };
            let condition = context.condition(&mut random);
            let unless = if random.chance(50) {
                format!(" unless {{ {} }}", context.condition(&mut random))
            } else {
                String::new()
            };
            properties.push(Property {
                action: None,
                name: "Escape2".into(),
                text: format!(
                    "always reachable Escape2({}: {}) {{ {condition} }}{unless}",
                    PARAMS[sort], SORTS[sort]
                ),
            });
        }
        model.properties = properties;
        model
    }

    pub fn text(&self) -> String {
        let mut out = format!("model {} {{\n", self.name);
        for (i, _) in self.sorts.iter().enumerate() {
            out.push_str(&format!("entity {}\n", SORTS[i]));
        }
        if let Some(phases) = self.phases {
            let members: Vec<String> = (0..phases).map(|k| format!("P{k}")).collect();
            out.push_str(&format!("enum Phase = {}\n", members.join(" | ")));
        }
        let mut init = Vec::new();
        for var in &self.vars {
            match var {
                Var::Set { name, sort } => {
                    out.push_str(&format!("var {name}: set {}\n", SORTS[*sort]));
                    init.push(format!("no {name}"));
                }
                Var::Phase => {
                    out.push_str("var ph: one Phase\n");
                    init.push("ph = P0".into());
                }
                Var::Nat => {
                    out.push_str("var n: one Nat\n");
                    init.push("n = 0".into());
                }
            }
        }
        out.push_str(&format!("init {{ {} }}\n", init.join(", ")));
        for behavior in &self.behaviors {
            let param = behavior
                .param
                .map(|sort| format!("{}: {}", PARAMS[sort], SORTS[sort]))
                .unwrap_or_default();
            out.push_str(&format!("behavior {}({param}) {{", behavior.name));
            if !behavior.guard.is_empty() {
                out.push_str(&format!(" guard {{ {} }}", behavior.guard.join(", ")));
            }
            out.push_str(&format!(" update {{ {} }} }}\n", behavior.update.join(" ")));
        }
        for property in &self.properties {
            out.push_str(&property.text);
            out.push('\n');
        }
        let mut scope: Vec<String> = self
            .sorts
            .iter()
            .enumerate()
            .map(|(i, size)| format!("{} = {size}", SORTS[i]))
            .collect();
        if let Some(max) = self.int_max {
            scope.push(format!("Int = 0..{max}"));
        }
        scope.push(format!("steps = {}", self.steps));
        out.push_str(&format!("scope {}\n", scope.join(", ")));
        out.push_str("}\n");
        out
    }

    /// Smaller variants that keep `question`: one property, behavior, guard
    /// condition or assignment fewer, or a smaller scope or bound.
    pub fn shrinks(&self, question: &str) -> Vec<Generated> {
        let mut out = Vec::new();
        for (i, property) in self.properties.iter().enumerate() {
            if property.name != question {
                let mut next = self.clone();
                next.properties.remove(i);
                out.push(next);
            }
        }
        for (i, behavior) in self.behaviors.iter().enumerate() {
            let named = |p: &Property| p.action.as_deref() == Some(behavior.name.as_str());
            let needed = self
                .properties
                .iter()
                .any(|p| p.name == question && named(p));
            if self.behaviors.len() > 1 && !needed {
                let mut next = self.clone();
                next.behaviors.remove(i);
                next.properties.retain(|p| !named(p));
                out.push(next);
            }
            for g in 0..behavior.guard.len() {
                let mut next = self.clone();
                next.behaviors[i].guard.remove(g);
                out.push(next);
            }
            for u in 0..behavior.update.len() {
                if behavior.update.len() > 1 {
                    let mut next = self.clone();
                    next.behaviors[i].update.remove(u);
                    out.push(next);
                }
            }
        }
        for (i, size) in self.sorts.iter().enumerate() {
            if *size > 1 {
                let mut next = self.clone();
                next.sorts[i] -= 1;
                out.push(next);
            }
        }
        if self.steps > 1 {
            let mut next = self.clone();
            next.steps -= 1;
            out.push(next);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_always_gives_the_same_model() {
        assert_eq!(Generated::new(7).text(), Generated::new(7).text());
        assert_ne!(Generated::new(7).text(), Generated::new(8).text());
    }

    #[test]
    fn every_generated_model_parses() {
        for seed in 0..500 {
            let text = Generated::new(seed).text();
            if let Err(error) = idealis_model::parse(&text) {
                panic!("seed {seed}: {error}\n{text}");
            }
        }
    }

    #[test]
    fn every_shrink_of_a_model_parses() {
        for seed in 0..50 {
            let model = Generated::new(seed);
            for smaller in model.shrinks("Inv0") {
                let text = smaller.text();
                if let Err(error) = idealis_model::parse(&text) {
                    panic!("seed {seed} shrink: {error}\n{text}");
                }
            }
        }
    }
}
