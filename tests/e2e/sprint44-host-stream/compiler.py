"""Compile a real program, then fail a second compilation after browser acknowledgement."""
import os
from pathlib import Path
import subprocess
import time

directory = Path(os.environ["FP_S44_DIR"])
source = directory / "fixture.c"
binary = directory / "fixture"
source.write_text('#include <stdio.h>\nint main(void) { puts("FP_STREAM_UPDATE"); return 0; }\n')
subprocess.run(["/usr/bin/cc", "-Wall", "-Wextra", "-Werror", str(source), "-o", str(binary)], check=True, timeout=15)
subprocess.run([str(binary)], check=True, timeout=5)
deadline = time.monotonic() + 35
while not (directory / "release").exists():
    if time.monotonic() > deadline:
        raise SystemExit("Browser did not observe the live compiler output")
    time.sleep(0.1)
source.write_text("int main(void) { return missing_fixture_symbol; }\n")
result = subprocess.run(["/usr/bin/cc", "-Wall", "-Wextra", "-Werror", str(source), "-o", str(binary)], timeout=15)
raise SystemExit(result.returncode)
