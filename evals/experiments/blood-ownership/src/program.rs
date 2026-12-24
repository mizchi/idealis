//! Statement sequences, and how they are written in Blood.

/// What every checked file starts with.
pub const PRELUDE: &str = r#"pub struct Pair { a: str, b: str }
pub fn mk() -> str { "ab".concat("c") }
pub fn eat(move s: str) -> u64 { s.len() }
pub fn eat_pair(move p: Pair) -> u64 { p.a.len() + p.b.len() }
pub fn see_pair(p: Pair) -> u64 { p.a.len() + p.b.len() }
pub fn touch_b(mut p: Pair) { p.b = mk() }
pub fn pick(a: str, b: str, first: bool) -> view str { if first { a[0..1] } else { b[0..1] } }
"#;

fn place(name: &str) -> Result<&'static str, String> {
    match name {
        "S" => Ok("s"),
        "A" => Ok("g.a"),
        "B" => Ok("g.b"),
        _ => Err(format!("no place {name}")),
    }
}

fn holder(name: &str) -> Result<&'static str, String> {
    match name {
        "V" => Ok("v"),
        "W" => Ok("w"),
        _ => Err(format!("no holder {name}")),
    }
}

pub fn render_statement(statement: &str) -> Result<String, String> {
    let words: Vec<&str> = statement.split(' ').collect();
    Ok(match words.as_slice() {
        ["borrow", h, x] => format!("{} = {}[0..1]", holder(h)?, place(x)?),
        ["borrowEither", h] => {
            let h = holder(h)?;
            format!("if c {{ {h} = s[0..1] }} else {{ {h} = g.a[0..1] }}")
        }
        ["pick", h] => format!("{} = pick(s, g.a, c)", holder(h)?),
        ["borrowMaybe", h, x] => format!("if c {{ {} = {}[0..1] }}", holder(h)?, place(x)?),
        ["borrowInner", h] => {
            format!("if c {{ let t = mk(); {} = t[0..1] }}", holder(h)?)
        }
        ["rebind", from, to] => format!("{} = {}", holder(to)?, holder(from)?),
        ["useView", h] => format!("n = n + {}.len()", holder(h)?),
        ["read", x] => format!("n = n + {}.len()", place(x)?),
        ["write", x] => format!("{} = mk()", place(x)?),
        ["writeMaybe", x] => format!("if c {{ {} = mk() }}", place(x)?),
        ["take", x] => format!("n = n + eat(move {})", place(x)?),
        ["takeMaybe", x] => format!("if c {{ n = n + eat(move {}) }}", place(x)?),
        ["seeWhole"] => "n = n + see_pair(g)".into(),
        ["touchB"] => "touch_b(mut g)".into(),
        ["takeWhole"] => "n = n + eat_pair(move g)".into(),
        ["writeWhole"] => "g = Pair { a: mk(), b: mk() }".into(),
        _ => return Err(format!("no rendering of `{statement}`")),
    })
}

/// One function whose body is the program. Its end is the model's `finish`.
pub fn render(name: &str, program: &[String]) -> Result<String, String> {
    let mut source = format!(
        "pub fn {name}(mut g: Pair, c: bool) -> u64 {{\n    let n: u64 = 0\n    let s = mk()\n    \
         let v: view str = \"z\"\n    let w: view str = \"z\"\n"
    );
    for statement in program {
        source.push_str(&format!("    {}\n", render_statement(statement)?));
    }
    source.push_str("    n\n}\n");
    Ok(source)
}

/// The same program with `v` and `w` exchanged.
pub fn swap_holders(program: &[String]) -> Vec<String> {
    let swap = |word: &str| match word {
        "V" => "W".to_string(),
        "W" => "V".to_string(),
        other => other.to_string(),
    };
    let statement = |s: &String| s.split(' ').map(swap).collect::<Vec<_>>().join(" ");
    program.iter().map(statement).collect()
}

/// Whether the first holder a program names is `v`.
pub fn canonical(program: &[String]) -> bool {
    let mut words = program.iter().flat_map(|s| s.split(' '));
    words.find(|w| matches!(*w, "V" | "W")) != Some("W")
}

/// Every canonical program of at most `length` statements, shorter first.
pub fn exhaustive(alphabet: &[String], length: usize) -> Vec<Vec<String>> {
    let mut all = vec![Vec::new()];
    let mut layer = vec![Vec::new()];
    for _ in 0..length {
        let mut next = Vec::new();
        for program in &layer {
            for statement in alphabet {
                let mut longer: Vec<String> = program.clone();
                longer.push(statement.clone());
                if canonical(&longer) {
                    next.push(longer);
                }
            }
        }
        all.extend(next.iter().cloned());
        layer = next;
    }
    all
}
