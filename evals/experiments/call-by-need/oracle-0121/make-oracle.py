import os, sys, shutil

tree = sys.argv[1]
mode = sys.argv[2] if len(sys.argv) > 2 else "observe"
assert mode in ("observe", "predict", "predict-main"), mode
predict = mode in ("predict", "predict-main")
here = os.path.dirname(os.path.abspath(__file__))
OBSERVED_RUN = (
    """        crate::probe::observed(|| {
            crate::predict::begin_run();
            let result = self.check_measured::<NoCoverage>(bounds, options, None, None, None);
            crate::predict::conclude(&result);
            result
        })
"""
    if predict
    else """        crate::probe::observed(|| {
            self.check_measured::<NoCoverage>(bounds, options, None, None, None)
        })
"""
)


def sub(path, old, new, count=1):
    path = os.path.join(tree, path)
    text = open(path).read()
    assert text.count(old) == count, (path, old[:70], text.count(old))
    open(path, "w").write(text.replace(old, new))


shutil.copy(os.path.join(here, "probe.rs.txt"), os.path.join(tree, "crates/rtlc/src/probe.rs"))
sub("crates/rtlc/src/lib.rs", "pub mod ir;\n", "pub mod ir;\npub mod probe;\n")

e = "crates/rtlc/src/safety_expressions.rs"
sub(
    e,
    """    fn refuse_excess_nesting(&self) -> Result<(), CoreError> {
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
    }""",
    """    fn refuse_excess_nesting(&self, work: u32) -> Result<(), CoreError> {
        crate::probe::record(self.evaluation_depth, self.nesting_depth());
        if self.nesting_depth() >= RECURSIVE_DEPTH_LIMIT {
            if self.recursive {
                crate::probe::hit_128(work);
                if crate::probe::refuses_128(self.nesting_depth()) {
                    return Err(CoreError {
                        code: "evaluation-budget",
                        message: "Recursive safety evaluation nesting exceeds 128".into(),
                    });
                }
            } else if self.evaluation_depth >= DEPTH_LIMIT {
                crate::probe::hit_256();
                if crate::probe::refuses_256(self.evaluation_depth) {
                    return Err(CoreError::protocol("Safety evaluation nesting exceeds 256"));
                }
            }
        }
        Ok(())
    }""",
)
sub(e, "        self.refuse_excess_nesting()\n    }", "        self.refuse_excess_nesting(arena.work)\n    }")
sub(e, "        self.refuse_excess_nesting()?;\n        self.evaluation_depth += 1;", "        self.refuse_excess_nesting(arena.work)?;\n        self.evaluation_depth += 1;")
sub(
    e,
    """                result = body
                    .eval(
                        EvalContext {
                            locals: &locals,
                            ..ctx
                        },
                        arena,
                    )
                    .map_err(|error| match replacement {""",
    """                let entered = crate::probe::fold_enter(replacement);
                let evaluated = body.eval(
                    EvalContext {
                        locals: &locals,
                        ..ctx
                    },
                    arena,
                );
                crate::probe::fold_exit(entered);
                result = evaluated
                    .map_err(|error| match replacement {""",
)

sub("crates/rtlc/src/safety_values.rs", """fn work_exhausted() -> CoreError {
    CoreError {""", """fn work_exhausted() -> CoreError {
    crate::probe::exhausted();
    CoreError {""")

p = "crates/rtlc/src/safety_parallel.rs"
sub(p, """    fn push(&mut self, parent: usize, action: usize, values: &[Option<Scalar>]) {
        self.events.push(Event::Candidate {""", """    fn push(&mut self, parent: usize, action: usize, values: &[Option<Scalar>]) {
        crate::probe::worker_note(self.events.len());
        self.events.push(Event::Candidate {""")
sub(p, """struct Buffer {
    candidates: Candidates,
    next: Vec<Option<Scalar>>,
}""", """struct Buffer {
    candidates: Candidates,
    next: Vec<Option<Scalar>>,
    cut: Option<(usize, &'static str, String)>,
}""")
sub(p, """            candidates: Candidates::default(),
            next: vec![None; width],
        }""", """            candidates: Candidates::default(),
            next: vec![None; width],
            cut: None,
        }""")
sub(p, """        self.candidates.clear();
        self.next.fill(None);""", """        self.candidates.clear();
        self.next.fill(None);
        self.cut = None;""")
sub(p, """            arena.work += expansions.iter().map(|delta| delta.work).sum::<u32>();""", """            crate::probe::mark_parallel();
            if crate::probe::cutting() {
                for buffer in workers.buffers.iter_mut().take(expansions.len()) {
                    if let Some((length, code, message)) = buffer.cut.take() {
                        buffer.candidates.events.truncate(length);
                        buffer.candidates.events.push(Event::Error(if code == "protocol" {
                            CoreError::protocol(&message)
                        } else {
                            CoreError { code, message }
                        }));
                    }
                }
            }
            arena.work += expansions.iter().map(|delta| delta.work).sum::<u32>();""")
sub(p, """    fn expand_range(
        &self,
        range: Range<usize>,
        base: &Arena,
        budget: &WorkBudget,
        worker: usize,
        buffer: &mut Buffer,
    ) -> ValueDelta {
        buffer.reset();""", """    fn expand_range(
        &self,
        range: Range<usize>,
        base: &Arena,
        budget: &WorkBudget,
        worker: usize,
        buffer: &mut Buffer,
    ) -> ValueDelta {
        crate::probe::worker_begin();
        let delta = self.expand_range_observed(range, base, budget, worker, buffer);
        buffer.cut = crate::probe::worker_end(buffer.candidates.events.len());
        delta
    }

    fn expand_range_observed(
        &self,
        range: Range<usize>,
        base: &Arena,
        budget: &WorkBudget,
        worker: usize,
        buffer: &mut Buffer,
    ) -> ValueDelta {
        buffer.reset();""")
sub(p, """                    Err(error) => {
                        buffer.candidates.events.push(Event::Error(error));""", """                    Err(error) => {
                        crate::probe::worker_note(buffer.candidates.events.len());
                        buffer.candidates.events.push(Event::Error(error));""")
sub(p, """            if !enabled && self.program.check_deadlock {
                buffer.candidates.events.push(Event::Deadlock(parent));""", """            if !enabled && self.program.check_deadlock {
                crate::probe::worker_note(buffer.candidates.events.len());
                buffer.candidates.events.push(Event::Deadlock(parent));""")

s = "crates/rtlc/src/safety.rs"
sub(s, """        self.check_measured::<NoCoverage>(
            bounds,
            SafetyOptions {
                workers,
                ..Default::default()
            },
            None,
            None,
            cache,
        )
    }""", """        let options = SafetyOptions {
            workers,
            ..Default::default()
        };
        if cache.is_some() {
            return self.check_measured::<NoCoverage>(bounds, options, None, None, cache);
        }
""" + OBSERVED_RUN + """    }""")
sub(s, """        self.validate_options(options)?;
        self.check_measured::<NoCoverage>(bounds, options, None, None, None)
    }""", """        self.validate_options(options)?;
""" + OBSERVED_RUN + """    }""")

c = "crates/idealis-core/src/lib.rs"
sub(c, """    pub fn handle(&mut self, command: Command) -> Message {""", """    pub fn dispatch_observed(&mut self, bytes: &[u8]) -> Vec<u8> {
        rtlc::probe::begin();
        let message = self.dispatch(bytes);
        let summary = rtlc::probe::summary();
        let published = match summary.published {
            rtlc::probe::Published::Own => None,
            rtlc::probe::Published::Hit(code, message) => Some(Message::Error {
                code: code.into(),
                message,
            }),
            rtlc::probe::Published::Cut(Ok(result), _) => Some(Message::Safety { result }),
            rtlc::probe::Published::Cut(Err((code, message)), _) => Some(Message::Error {
                code: code.into(),
                message,
            }),
        };
        let published = match published {
            Some(message) => serde_json::to_vec(&message).expect("serializable core message"),
            None => b"null".to_vec(),
        };
        let probe = serde_json::json!({
            "peakDepth": summary.peak_depth,
            "peakTotal": summary.peak_total,
            "hits256": summary.hits_256,
            "hits128": summary.hits_128,
            "budgetExhausted": summary.exhausted,
        });
        let mut probe = serde_json::to_vec(&probe).expect("serializable probe");
        assert_eq!(probe.pop(), Some(b'}'));
        probe.extend_from_slice(b",\\"published\\":");
        probe.extend_from_slice(&published);
        probe.push(b'}');
        let mut output = serde_json::to_vec(&message).expect("serializable core message");
        assert_eq!(output.pop(), Some(b'}'));
        output.extend_from_slice(b",\\"probe\\":");
        output.extend_from_slice(&probe);
        output.push(b'}');
        output
    }
    pub fn handle(&mut self, command: Command) -> Message {""")
sub("crates/idealis-core/src/wasm.rs", """        let message = instance.engine.dispatch(&instance.input);
        instance.output = serde_json::to_vec(&message).expect("serializable core message");""", """        instance.output = instance.engine.dispatch_observed(&instance.input);""")
sub("crates/idealis-core/src/main.rs", """        println!(
            "{}",
            serde_json::to_string(&engine.dispatch(line?.as_bytes()))?
        );""", """        println!(
            "{}",
            String::from_utf8_lossy(&engine.dispatch_observed(line?.as_bytes()))
        );""")

if predict:
    predictor = open(os.path.join(here, "predict.rs.txt")).read()
    if mode == "predict-main":
        assert predictor.count("ARGUMENT_ONLY: bool = true;") == 1
        predictor = predictor.replace("ARGUMENT_ONLY: bool = true;", "ARGUMENT_ONLY: bool = false;")
    open(os.path.join(tree, "crates/rtlc/src/predict.rs"), "w").write(predictor)
    sub("crates/rtlc/src/lib.rs", "pub mod probe;\n", "pub mod predict;\npub mod probe;\n")

    sub(
        e,
        """pub(crate) struct CallFrame {
    arguments: Vec<Argument>,""",
        """pub(crate) struct CallFrame {
    id: u64,
    arguments: Vec<Argument>,""",
    )
    sub(
        e,
        """        Self {
            arguments: arguments
                .iter()""",
        """        Self {
            id: crate::predict::fresh_frame(),
            arguments: arguments
                .iter()""",
    )
    sub(
        e,
        """#[inline(never)]
fn evaluate_forwarded<T>(""",
        """fn observed_nodes<T: 'static>(result: &Result<T, CoreError>, arena: &Arena) -> Option<usize> {
    let value = result.as_ref().ok()? as &dyn std::any::Any;
    if let Some(scalar) = value.downcast_ref::<Scalar>() {
        let mut nodes = 0;
        arena.observed_nodes(*scalar, &mut nodes);
        return Some(nodes);
    }
    value
        .downcast_ref::<lazy::FunctionValue>()
        .and_then(|function| function.observed_nodes(arena))
}

#[inline(never)]
fn evaluate_forwarded<T: 'static>(""",
    )
    sub(
        e,
        """        let argument = ctx
            .frame
            .ok_or_else(|| CoreError::protocol("Missing lexical call frame"))?
            .binding(reference)?;""",
        """        let owner = ctx
            .frame
            .ok_or_else(|| CoreError::protocol("Missing lexical call frame"))?;
        let argument = owner.binding(reference)?;""",
    )
    sub(
        e,
        """        let Some(next) = argument.expression.reference() else {
            return evaluate(&argument.expression, inner, arena);
        };""",
        """        let Some(next) = argument.expression.reference() else {
            let token = crate::predict::demand(
                crate::predict::use_of(std::any::type_name::<T>()),
                owner.id,
                reference.captured,
                reference.slot,
                ctx.prime,
                arena.work,
            );
            let result = evaluate(&argument.expression, inner, arena);
            crate::predict::settle(
                token,
                result.is_ok(),
                observed_nodes(&result, arena),
                arena.work,
            );
            return result;
        };""",
    )
    sub(e, "    fn eval_reference<T>(", "    fn eval_reference<T: 'static>(")
    sub(
        e,
        """                let frame = CallFrame::new(arguments, captures, ctx);
                let DefinitionBody::Expression(body) = &definition.body else {
                    return Err(CoreError::protocol("Invalid safety call body kind"));
                };
                evaluate(
                    body,
                    EvalContext {
                        recursive: ctx.recursive || definition.recursive,
                        locals: &[],
                        frame: Some(&frame),
                        old: None,
                        ..ctx
                    },
                    arena,
                )""",
        """                let frame = CallFrame::new(arguments, captures, ctx);
                let DefinitionBody::Expression(body) = &definition.body else {
                    return Err(CoreError::protocol("Invalid safety call body kind"));
                };
                let token = match ctx.frame {
                    Some(caller) if arguments.is_empty() => crate::predict::call_demand(
                        crate::predict::use_of(std::any::type_name::<T>()),
                        caller.id,
                        std::ptr::from_ref(definition) as usize,
                        (captures.to_vec(), ctx.locals.to_vec(), ctx.old),
                        ctx.prime,
                        arena.work,
                    ),
                    _ => crate::predict::Token::Inert,
                };
                let result = evaluate(
                    body,
                    EvalContext {
                        recursive: ctx.recursive || definition.recursive,
                        locals: &[],
                        frame: Some(&frame),
                        old: None,
                        ..ctx
                    },
                    arena,
                );
                crate::predict::settle(
                    token,
                    result.is_ok(),
                    observed_nodes(&result, arena),
                    arena.work,
                );
                result""",
    )
    sub(
        e,
        """        if next || self.prime {
            self.next""",
        """        if next || self.prime {
            crate::predict::next_read();
            self.next""",
    )
    sub(
        e,
        """                let current = if ctx.current.is_empty() || ctx.prime {
""",
        """                let current = if ctx.current.is_empty() || ctx.prime {
                    crate::predict::next_read();
""",
    )
    sub(
        e,
        """    fn eval_enabled(&self, ctx: EvalContext<'_>, arena: &mut Arena) -> Result<Scalar, CoreError> {
""",
        """    fn eval_enabled(&self, ctx: EvalContext<'_>, arena: &mut Arena) -> Result<Scalar, CoreError> {
        let _no_reuse = crate::predict::NoReuse::enter();
""",
    )
    sub(
        "crates/rtlc/src/temporal.rs",
        """                Formula::Atom(expression, negative, lexical) => {
                    if expression""",
        """                Formula::Atom(expression, negative, lexical) => {
                    let _no_reuse = crate::predict::NoReuse::enter();
                    if expression""",
    )
    sub(
        "crates/rtlc/src/safety_values.rs",
        """    fn intern(&mut self, cell: Cell) -> Result<Scalar, CoreError> {""",
        """    pub(crate) fn observed_nodes(&self, value: Scalar, total: &mut usize) {
        if *total > crate::predict::NODE_LIMIT {
            return;
        }
        *total += 1;
        if !matches!(value, Scalar::Ref(_)) {
            return;
        }
        match self.cell(value) {
            Ok(Cell::Set(elements)) => {
                for element in elements {
                    self.observed_nodes(*element, total);
                }
            }
            Ok(Cell::Function(function)) => {
                for (key, element) in function.iter() {
                    self.observed_nodes(key, total);
                    self.observed_nodes(element, total);
                }
            }
            Ok(Cell::String(_) | Cell::ModelValue(_)) | Err(_) => {}
        }
    }
    fn intern(&mut self, cell: Cell) -> Result<Scalar, CoreError> {""",
    )
    sub(
        "crates/rtlc/src/safety_lazy.rs",
        """impl Expression {
    pub(super) fn eval_function(""",
        """impl FunctionValue {
    pub(super) fn observed_nodes(&self, arena: &Arena) -> Option<usize> {
        fn add(function: &FunctionValue, arena: &Arena, total: &mut usize) -> bool {
            if *total > crate::predict::NODE_LIMIT {
                return true;
            }
            match function {
                FunctionValue::Scalar(value) => {
                    arena.observed_nodes(*value, total);
                    true
                }
                FunctionValue::Lazy(_) => false,
                FunctionValue::Composite(entries) => {
                    *total += 1;
                    entries.iter().all(|(key, value)| {
                        arena.observed_nodes(*key, total);
                        add(value, arena, total)
                    })
                }
            }
        }
        let mut total = 0;
        add(self, arena, &mut total).then_some(total)
    }
}

impl Expression {
    pub(super) fn eval_function(""",
    )
    sub(
        c,
        """            "budgetExhausted": summary.exhausted,
        });""",
        """            "budgetExhausted": summary.exhausted,
            "memoHits": rtlc::predict::summary().memo_hits,
            "memoSaved": rtlc::predict::summary().saved,
            "predictedWork": if summary.hits_256 + summary.hits_128 == 0 && !summary.exhausted {
                serde_json::json!(rtlc::predict::summary().predicted)
            } else {
                serde_json::Value::Null
            },
        });""",
    )
