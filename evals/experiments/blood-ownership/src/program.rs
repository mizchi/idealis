//! Statement sequences, and how they are written in Blood. A loop is written
//! between `loop` and `end`.
use crate::oracle::{END, LOOP};

/// What every checked file starts with.
pub const PRELUDE: &str = r#"pub struct Pair { a: str, b: str }
pub fn mk() -> str { "ab".concat("c") }
pub fn eat(move s: str) -> u64 { s.len() }
pub fn eat_pair(move p: Pair) -> u64 { p.a.len() + p.b.len() }
pub fn see_pair(p: Pair) -> u64 { p.a.len() + p.b.len() }
pub fn touch_b(mut p: Pair) { p.b = mk() }
pub fn pick(a: str, b: str, first: bool) -> view str { if first { a[0..1] } else { b[0..1] } }
pub struct Keep { one: view str, two: view str }
pub fn see_keep(k: Keep) -> u64 { k.one.len() + k.two.len() }
pub fn eat_keep(move k: Keep) -> u64 { k.one.len() + k.two.len() }
pub fn same(move k: Keep) -> Keep { k }
pub fn copy_keep(k: Keep) -> Keep { Keep { one: k.one, two: k.two } }
pub fn first_of(k: Keep) -> view str { k.one }
pub fn set_one(mut k: Keep, v: view str) { k.one = v }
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
        "One" => Ok("k.one"),
        "Two" => Ok("k.two"),
        _ => Err(format!("no holder {name}")),
    }
}

/// One statement. `id` names the locals it declares, once in a function.
pub fn render_statement(statement: &str, id: usize) -> Result<String, String> {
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
        ["borrowTurn", h] => format!("let t{id} = mk(); {} = t{id}[0..1]", holder(h)?),
        ["seeKeep"] => "n = n + see_keep(k)".into(),
        ["seeClone"] => format!("let j{id} = k.clone(); n = n + see_keep(j{id})"),
        ["takeKeep"] => "n = n + eat_keep(move k)".into(),
        ["takeKeepMaybe"] => "if c { n = n + eat_keep(move k) }".into(),
        ["passKeep"] => "k = same(move k)".into(),
        ["copyKeep"] => "k = copy_keep(k)".into(),
        ["makeKeep", one, two] => {
            format!(
                "k = Keep {{ one: {}, two: {} }}",
                holder(one)?,
                holder(two)?
            )
        }
        ["swapKeep"] => "k = Keep { one: k.two, two: k.one }".into(),
        ["firstOfKeep", h] => format!("{} = first_of(k)", holder(h)?),
        ["storeOne", h] => format!("set_one(mut k, {})", holder(h)?),
        _ => return Err(format!("no rendering of `{statement}`")),
    })
}

/// One function whose body is the program. Its end is the model's `finish`.
pub fn render(name: &str, program: &[String]) -> Result<String, String> {
    let mut source = format!(
        "pub fn {name}(mut g: Pair, c: bool, m: u64) -> u64 {{\n    let n: u64 = 0\n    \
         let s = mk()\n    let v: view str = \"z\"\n    let w: view str = \"z\"\n    \
         let k = Keep {{ one: \"z\", two: \"z\" }}\n"
    );
    let mut indent = "    ";
    for (id, statement) in program.iter().enumerate() {
        match statement.as_str() {
            LOOP => {
                source.push_str(&format!("    for i{id} in 0..m {{\n"));
                indent = "        ";
            }
            END => {
                source.push_str("    }\n");
                indent = "    ";
            }
            _ => source.push_str(&format!("{indent}{}\n", render_statement(statement, id)?)),
        }
    }
    source.push_str("    n\n}\n");
    Ok(source)
}

/// The statements of a program written in one line.
pub fn parse(text: &str) -> Vec<String> {
    let parts = text.split(';').map(|part| part.trim().to_string());
    parts.filter(|part| !part.is_empty()).collect()
}

/// A program that is `before`, a loop over `body`, and `after`.
pub fn with_loop(before: &[String], body: &[String], after: &[String]) -> Vec<String> {
    let (open, close) = ([LOOP.to_string()], [END.to_string()]);
    [before, &open, body, &close, after].concat()
}

/// The program with the body of each loop written out `turns` times.
pub fn unrolled(program: &[String], turns: usize) -> Vec<String> {
    let mut flat = Vec::new();
    let mut rest = program;
    while let Some(start) = rest.iter().position(|s| s == LOOP) {
        flat.extend_from_slice(&rest[..start]);
        let end = start + rest[start..].iter().position(|s| s == END).unwrap();
        for _ in 0..turns {
            flat.extend_from_slice(&rest[start + 1..end]);
        }
        rest = &rest[end + 1..];
    }
    flat.extend_from_slice(rest);
    flat
}

/// Whether a statement touches the struct that holds views.
pub fn about_keep(statement: &str) -> bool {
    let mut words = statement.split(' ');
    words.any(|word| {
        matches!(word, "One" | "Two" | "storeOne") || word.contains("Keep") || word == "seeClone"
    })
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
