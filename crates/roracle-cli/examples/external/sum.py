"""The same sum in Python. `--broken` skips the last element."""
import json
import sys

broken = "--broken" in sys.argv
print(json.dumps({"ready": True}), flush=True)
for line in sys.stdin:
    request = json.loads(line)
    numbers = request["input"][:-1] if broken else request["input"]
    observation = {"kind": "value", "value": sum(numbers)}
    print(json.dumps({"id": request["id"], "observation": observation}), flush=True)
