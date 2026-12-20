"""Exercise gateway lifetime with a loopback-only sing-box and no VPN changes."""
import json
import os
from pathlib import Path
import socket
import subprocess
import time
import uuid

binary = Path("target/aarch64-apple-darwin/release/bundle/macos/IBR Proxy.app/Contents/MacOS/ibr-proxy")
config = Path(os.environ["TMPDIR"]) / f"ibr-gateway-{uuid.uuid4()}.json"
with socket.socket() as sock:
    sock.bind(("127.0.0.1", 0))
    address = sock.getsockname()
config.write_text(json.dumps({"inbounds": [
    {"type": "mixed", "listen": address[0], "listen_port": address[1]}
]}))

def listening():
    with socket.socket() as sock:
        sock.settimeout(.2)
        return sock.connect_ex(address) == 0

try:
    with subprocess.Popen([binary, "--guard-gateway", config.name], stdin=subprocess.PIPE) as guard:
        for _ in range(100):
            if listening():
                break
            assert guard.poll() is None
            time.sleep(.05)
        assert listening()
        guard.stdin.close()  # Same EOF as when the GUI is forcibly terminated.
        assert guard.wait(timeout=3) == 0
        assert not listening()
        assert not config.exists()
        print("PASS: gateway closed and temporary configuration removed")
finally:
    config.unlink(missing_ok=True)
