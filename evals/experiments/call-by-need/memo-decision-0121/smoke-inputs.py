import json
import sys


def int_literal(value):
    return {"op": "literal", "value": {"type": "int", "value": str(value)}}


def bool_literal(value):
    return {"op": "literal", "value": {"type": "bool", "value": value}}


def text(value):
    return {"op": "data", "value": {"type": "string", "value": value}}


def parameter(slot):
    return {"op": "parameter", "slot": slot}


def read(slot):
    return {"op": "read", "slot": slot, "next": False}


def binary(op, left, right):
    return {"op": op, "left": left, "right": right}


def unary(op, argument):
    return {"op": op, "argument": argument}


def call(definition, arguments):
    return {"op": "call", "definition": definition, "arguments": arguments, "captures": []}


def definition(identifier, body):
    return {
        "id": identifier,
        "parameterCount": 1,
        "captureCount": 0,
        "bodyKind": "expression",
        "localScope": 0,
        "body": body,
    }


def program(name, variables, initial, next_steps, invariant, definitions):
    return {
        "format": "modelt.safety-program",
        "version": 2,
        "name": name,
        "variables": variables,
        "initial": [{"name": "Init", "steps": initial}],
        "next": next_steps,
        "invariants": [{"name": "Inv", "expression": invariant}],
        "assumptions": [],
        "checkDeadlock": False,
        "definitions": definitions,
    }


def single_state(name, argument, body, expected):
    return program(
        name,
        ["x"],
        [{"kind": "assign", "slot": 0, "value": int_literal(0)}],
        [{"name": "Next", "steps": [{"kind": "assign", "slot": 0, "value": read(0)}]}],
        binary("eq", call(0, [argument]), int_literal(expected)),
        [definition(0, body)],
    )


def doubled(operation):
    return binary("add", unary(operation, parameter(0)), unary(operation, parameter(0)))


def pair(first):
    return {"op": "set", "values": [int_literal(first), int_literal(first + 1)]}


def doubling(levels):
    parameter0 = parameter(0)
    definitions = [definition(0, parameter0)]
    for level in range(1, levels + 1):
        definitions.append(
            definition(
                level,
                {
                    "op": "call",
                    "definition": level - 1,
                    "captures": [],
                    "arguments": [{"op": "record", "fields": [["l", parameter0], ["r", parameter0]]}],
                },
            )
        )
    applied = call(levels, [read(0)])
    return program(
        f"Doubling{levels}",
        ["x"],
        [{"kind": "assign", "slot": 0, "value": int_literal(0)}],
        [{"name": "Next", "steps": [{"kind": "assign", "slot": 0, "value": read(0)}]}],
        binary("eq", unary("domain", applied), {"op": "set", "values": [text("l"), text("r")]}),
        definitions,
    )


def grid(limit):
    def advance(slot, name):
        other = 1 - slot
        moved = binary("add", read(slot), int_literal(1))
        pair_values = [moved, read(other)] if slot == 0 else [read(other), moved]
        return {
            "name": name,
            "steps": [
                {"kind": "guard", "expression": binary("lt", read(slot), int_literal(limit))},
                {"kind": "assign", "slot": slot, "value": moved},
                {"kind": "assign", "slot": other, "value": read(other)},
                {"kind": "assign", "slot": 2, "value": {"op": "set", "values": pair_values}},
            ],
        }

    argument = read(2)
    return program(
        f"Grid{limit}",
        ["x", "y", "pair"],
        [
            {"kind": "assign", "slot": 0, "value": int_literal(0)},
            {"kind": "assign", "slot": 1, "value": int_literal(0)},
            {"kind": "assign", "slot": 2, "value": {"op": "set", "values": [int_literal(0)]}},
        ],
        [advance(0, "StepX"), advance(1, "StepY")],
        binary(
            "eq",
            call(0, [argument]),
            binary("add", unary("cardinality", argument), unary("cardinality", argument)),
        ),
        [definition(0, doubled("cardinality"))],
    )


bounds = {"maxDepth": 100, "maxStates": 5000, "maxWork": 100_000_000}
cases = []


def add_case(name, safety_program, options=None, workers=None):
    request = {"kind": "check-safety", "program": safety_program, "bounds": bounds}
    if options:
        request["options"] = options
    if workers:
        request = {"kind": "check-safety-parallel", "program": safety_program, "bounds": bounds, "workers": workers}
    cases.append((name, {"version": 1, "request": request}))


for count in (255, 256, 1000):
    elements = [int_literal(value) for value in range(1, count + 1)]
    add_case(f"set-{count}", single_state(f"Set{count}", {"op": "set", "values": elements}, doubled("cardinality"), 2 * count))
for count in (127, 128):
    elements = [int_literal(value) for value in range(1, count + 1)]
    add_case(f"tuple-{count}", single_state(f"Tuple{count}", {"op": "tuple", "values": elements}, doubled("len"), 2 * count))
for count in (85, 86):
    add_case(
        f"set-of-pairs-{count}",
        single_state(f"Pairs{count}", {"op": "set", "values": [pair(index) for index in range(1, count + 1)]}, doubled("cardinality"), 2 * count),
    )
for count in (63, 64):
    function = {
        "op": "function",
        "bounds": [{"slot": 0, "domain": {"kind": "set", "values": [pair(index) for index in range(1, count + 1)]}}],
        "body": bool_literal(True),
    }
    add_case(
        f"function-over-pairs-{count}",
        program(
            f"Function{count}",
            ["x"],
            [{"kind": "assign", "slot": 0, "value": int_literal(0)}],
            [{"name": "Next", "steps": [{"kind": "assign", "slot": 0, "value": read(0)}]}],
            call(0, [function]),
            [definition(0, binary("eq", parameter(0), parameter(0)))],
        ),
    )
for levels in (4, 7, 8):
    add_case(f"doubling-{levels}", doubling(levels))
add_case("grid-1-worker", grid(30))
add_case("grid-options-4-workers", grid(30), {"workers": 4, "symmetryActions": False, "partialOrder": False})
add_case("grid-parallel-4-workers", grid(30), workers=4)

if len(sys.argv) > 1:
    with open(sys.argv[1], "w") as lines, open(sys.argv[1] + ".names", "w") as names:
        for name, command in cases:
            lines.write(json.dumps(command, separators=(",", ":")) + "\n")
            names.write(name + "\n")
else:
    raise SystemExit("usage: smoke-inputs.py <output.jsonl>")
