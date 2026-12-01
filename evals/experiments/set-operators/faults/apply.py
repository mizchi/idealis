import subprocess
import sys

TARGET = "crates/rtlc/src/safety_values.rs"
FAULTS = {
    "F1": (
        "!values.is_empty() && !self.holds_model_value()",
        "!values.is_empty()",
    ),
    "F3": (
        "            if self.equal(value, candidate)? {\n                return Ok(true);\n            }\n            if self.total",
        "            if self.total(value, candidate) == Ordering::Equal {\n                return Ok(true);\n            }\n            if self.total",
    ),
    "F4": ("self.total(value, candidate) == Ordering::Less", "self.total(value, candidate) == Ordering::Greater"),
    "F5": ("                high = middle;", "                high = middle.saturating_sub(1);"),
    "F6": (
        "self.holds_model_value || self.base.is_some_and(Arena::holds_model_value)",
        "self.holds_model_value",
    ),
    "F7": (
        "!values.is_empty() && !self.holds_model_value()",
        "false",
    ),
}

name = sys.argv[1]
old, new = FAULTS[name]
source = open(TARGET).read()
assert source.count(old) == 1, name
open(TARGET, "w").write(source.replace(old, new))
subprocess.run(["git", "diff", "--", TARGET], check=True)
