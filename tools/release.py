"""Builds the program for others: target/publish/files/cuttlebar.exe, and nothing else.

A normal build contains the folder of the crates, and with it the name of the
user. This one replaces those paths. The licences of the crates have to travel
with the program, so they are collected first and become a part of it.
"""

import hashlib
import json
import os
import pathlib
import shutil
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
FILES = ROOT / "target" / "publish" / "files"
CARGO_HOME = pathlib.Path(os.environ.get("CARGO_HOME", pathlib.Path.home() / ".cargo"))

found = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=ROOT, check=True, capture_output=True)
parts = ["Cuttlebar uses these crates."]
for crate in sorted(json.loads(found.stdout)["packages"], key=lambda c: c["name"]):
    if crate["source"] is None:
        continue
    folder = pathlib.Path(crate["manifest_path"]).parent
    # Where a crate has two licences, one is enough. MIT is the shorter one.
    texts = sorted(folder.glob("[Ll][Ii][Cc][Ee][Nn][Ss][Ee]*"), key=lambda f: "mit" not in f.name.lower())
    if not texts:
        raise SystemExit(f"{crate['name']} has no licence file")
    text = texts[0].read_text(encoding="utf-8").strip()
    parts.append(f"{'=' * 72}\n{crate['name']} {crate['version']} ({crate['license']})\n\n{text}")
(ROOT / "crates" / "shell" / "licences.txt").write_text("\n\n".join(parts) + "\n", encoding="utf-8", newline="\n")

# RUSTFLAGS replaces the flags of .cargo/config.toml, so that one is here too.
# The encoded form is the one that allows spaces in a path.
flags = ["-C", "target-feature=+crt-static"]
# If two folders fit, the later one counts.
for folder, name in [(pathlib.Path.home(), "home"), (CARGO_HOME, "cargo"), (ROOT, "cuttlebar")]:
    flags.append(f"--remap-path-prefix={folder}={name}")
env = os.environ | {"CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags)}
subprocess.run(["cargo", "build", "--release", "--locked", "--target-dir", "target/publish"], cwd=ROOT, env=env, check=True)

program = (ROOT / "target" / "publish" / "release" / "cuttlebar.exe").read_bytes()
user = pathlib.Path.home().name
for word in (f"Users\\{user}", f"Users/{user}"):
    if word.encode() in program or word.encode("utf-16-le") in program:
        raise SystemExit(f"the program still contains {word}")

shutil.rmtree(FILES, ignore_errors=True)
FILES.mkdir(parents=True)
(FILES / "cuttlebar.exe").write_bytes(program)

print(f"{len(program) / 1e6:.1f} MB, {len(parts) - 1} crates")
print("SHA-256", hashlib.sha256(program).hexdigest())
