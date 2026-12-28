"""Signs the released file, so that every Cuttlebar out there offers it to its user.

It writes site/update.toml. Once that file is online, all copies that look for
updates find the new version within a day, so this is the step that counts.
former/docs/update.toml is the same for copies with the former name, Tidebar.
They look at the old address and want the old name in the signed text.
It refuses a file that isn't the one in the scan on the page.

The key is in the key store of Windows, in the account of the person who
releases. It can't be copied out of there. With --new-key it is made, once. If it
is ever lost, a new version with a new key has to be installed by hand.

Usage: python -X utf8 tools/sign.py [--new-key]
"""

import base64
import hashlib
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KEY = "Tidebar updates"

# Prints the public half (x and y) and the signature (r and s), both in hex.
SCRIPT = """
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Core
$name = '{key}'
if ('{make}' -eq 'yes') {{
    if ($name -and [Security.Cryptography.CngKey]::Exists($name)) {{ throw 'the key is there already' }}
    $wish = New-Object Security.Cryptography.CngKeyCreationParameters
    $wish.ExportPolicy = [Security.Cryptography.CngExportPolicies]::None
    $wish.KeyUsage = [Security.Cryptography.CngKeyUsages]::Signing
    $stored = if ($name) {{ $name }} else {{ [NullString]::Value }}
    $key = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, $stored, $wish)
}} else {{
    $key = [Security.Cryptography.CngKey]::Open($name)
}}
$blob = $key.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)
[BitConverter]::ToString($blob, 8, 64).Replace('-', '').ToLower()
$signer = New-Object Security.Cryptography.ECDsaCng $key
foreach ($hash in '{hashes}'.Split(' ', [StringSplitOptions]::RemoveEmptyEntries)) {{
    $bytes = [byte[]] ($hash -split '(..)' | Where-Object {{ $_ }} | ForEach-Object {{ [Convert]::ToByte($_, 16) }})
    [BitConverter]::ToString($signer.SignHash($bytes)).Replace('-', '').ToLower()
}}
"""


def sign(texts, key=KEY, make=False):
    """The public key and one signature per text. Without a name, the key is forgotten at once."""
    hashes = " ".join(hashlib.sha256(t.encode()).hexdigest() for t in texts)
    script = SCRIPT.format(key=key, make="yes" if make else "no", hashes=hashes)
    line = ["powershell.exe", "-NoProfile", "-NonInteractive", "-EncodedCommand", base64.b64encode(script.encode("utf-16-le")).decode()]
    done = subprocess.run(line, capture_output=True, text=True)
    found = done.stdout.split()
    if done.returncode or len(found) != len(texts) + 1:
        raise SystemExit(f"signing failed: {done.stderr.strip() or done.stdout.strip()}")
    return found[0], found[1:]


def signed_text(version, size, digest, app="cuttlebar"):
    """The same text as Offer::signed_text in crates/core/src/update.rs."""
    return f"{app} {version} {size} {digest}"


def offer(version, size, digest, signature):
    return f'version = "{version}"\nsize = {size}\nsha256 = "{digest}"\nsignature = "{signature}"\n'


if __name__ == "__main__":
    if sys.argv[1:] == ["--new-key"]:
        # The signature of a version that nobody would install, for the test in Rust.
        text = signed_text("0.0.0", 0, "0" * 64)
        public, [signature] = sign([text], make=True)
        print(f"public key {public}\ntest signature {signature}")
        raise SystemExit
    program = (ROOT / "target/publish/files/cuttlebar.exe").read_bytes()
    digest = hashlib.sha256(program).hexdigest()
    version = re.search(r'version = "([\d.]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"))[1]
    scan = re.search(r'data-scan="([0-9a-f]{64})"', (ROOT / "site/index.html").read_text(encoding="utf-8"))
    if not scan or scan[1] != digest:
        raise SystemExit("The scan on the page is of another file. Scan this one first, because everybody will get it.")
    public, signatures = sign([signed_text(version, len(program), digest, app) for app in ("cuttlebar", "tidebar")])
    if public not in (ROOT / "crates/core/src/update.rs").read_text(encoding="utf-8"):
        raise SystemExit("The program knows another key.")
    for folder, signature in zip(("site", "former/docs"), signatures):
        (ROOT / folder / "update.toml").write_text(offer(version, len(program), digest, signature), encoding="utf-8", newline="\n")
    print(f"signed {version}, {digest}")
