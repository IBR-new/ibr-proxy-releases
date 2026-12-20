"""Sign final release assets only after the macOS bundles have been codesigned."""
import base64
import json
import os
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[1]
assets = Path(sys.argv[1]).resolve()
config = json.loads((root / "src-tauri/tauri.conf.json").read_text())
version = config["version"]
if os.getenv("GITHUB_REF_NAME", f"v{version}") != f"v{version}":
    sys.exit("Release tag and Tauri version do not match")
if not (os.getenv("TAURI_SIGNING_PRIVATE_KEY") or os.getenv("TAURI_SIGNING_PRIVATE_KEY_PATH")):
    sys.exit("Updater signing key is missing")
public = base64.b64decode(config["plugins"]["updater"]["pubkey"]).splitlines()
key_id = base64.b64decode(public[1])[2:10]
base = f"https://github.com/IBR-new/ibr-proxy-releases/releases/download/v{version}"
platforms = {}
for target, suffix in [
    ("darwin-aarch64", "aarch64.app.tar.gz"),
    ("darwin-x86_64", "x64.app.tar.gz"),
    ("windows-x86_64", "x64-setup.exe"),
]:
    filename = f"IBR.Proxy_{version}_{suffix}"
    package = assets / filename
    original = assets / filename.replace("IBR.Proxy", "IBR Proxy")
    if original.exists() and not package.exists():
        original.rename(package)
    if not package.is_file() or package.is_symlink() or package.stat().st_size == 0:
        sys.exit(f"Missing package {filename}")
    subprocess.run(
        [root / "node_modules/.bin/tauri", "signer", "sign",
         "--app-version", version, package],
        cwd=root, check=True, stdout=subprocess.DEVNULL, stdin=subprocess.DEVNULL,
    )
    sig_file = Path(str(package) + ".sig")
    signature = sig_file.read_text().strip()
    lines = base64.b64decode(signature).splitlines()
    if (base64.b64decode(lines[1])[2:10] != key_id or
            f"version:{version}".encode() not in lines[2].split(b"\t")):
        sys.exit(f"Unexpected update key or version for {filename}")
    platforms[target] = {"url": f"{base}/{filename}", "signature": signature}
    sig_file.unlink()
(assets / "latest.json").write_text(json.dumps({"version": version, "platforms": platforms}, indent=2))
