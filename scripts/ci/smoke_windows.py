"""Real Windows check: installed service + TUN + local SOCKS proxy, then Telegram and YouTube."""
import concurrent.futures as cf, json, os, socket, struct, subprocess, sys, time, urllib.request

APP = r"C:\Program Files\IBR Proxy"
PIPE = r"\\.\pipe\ibr-proxy-service"
failed = []

def note(ok, text):
    print(f"::{'notice' if ok else 'error'}::{text}", flush=True)
    if not ok:
        failed.append(text)

def ipc(req):
    for _ in range(40):
        try:
            with open(PIPE, "r+b", buffering=0) as p:
                p.write((json.dumps(req) + "\n").encode())
                data = b""
                while not data.endswith(b"\n"):
                    chunk = p.read(65536)
                    if not chunk:
                        break
                    data += chunk
                return json.loads(data)
        except OSError as e:
            err = e
            time.sleep(0.25)
    raise err

def telegram(ip, port=443):
    t = time.time()
    try:
        s = socket.create_connection((ip, port), 6)
        s.settimeout(6)
        body = struct.pack("<I", 0xBE7E8EF1) + os.urandom(16)
        msg = struct.pack("<qqi", 0, int(time.time() * 2**32) & ~3, len(body)) + body
        s.sendall(b"\xef" + bytes([len(msg) // 4]) + msg)
        r = s.recv(200)
        return r[21:25] == struct.pack("<I", 0x05162463), f"{time.time()-t:.2f}s"
    except OSError as e:
        return False, repr(e)

def fetch(url):
    try:
        return urllib.request.urlopen(url, timeout=10).status
    except Exception as e:
        return repr(e)

with open("proxy.json", "w") as f:
    json.dump({"log": {"level": "info", "output": "proxy.log"},
               "inbounds": [{"type": "mixed", "listen": "127.0.0.1", "listen_port": 19080}],
               "outbounds": [{"type": "direct", "tag": "direct"}],
               # A real proxy is remote and never sees the FakeIP answers of this machine's tunnel.
               "dns": {"servers": [{"type": "udp", "tag": "own", "server": "8.8.8.8"}]},
               "route": {"auto_detect_interface": True, "default_domain_resolver": "own"}}, f)
proxy = subprocess.Popen([APP + r"\sing-box.exe", "run", "-c", "proxy.json"])
try:
    pong = ipc({"cmd": "ping"})
    note(json.load(open("src-tauri/tauri.conf.json", encoding="utf-8"))["version"] in json.dumps(pong), f"service: {pong}")
    payload = {"profile": {"id": "t", "name": "T", "protocol": "socks5", "host": "127.0.0.1", "port": 19080},
               "secret": {}, "system_wide": True, "selected_apps": [], "extra_process_names": [],
               "extra_path_regexes": [], "kill_switch": True}
    st = ipc({"cmd": "start_tunnel", "payload": payload})
    note('"active"' in json.dumps(st).lower(), f"start: {json.dumps(st, ensure_ascii=False)[:600]}")
    time.sleep(3)
    def check_all(tag):
        with cf.ThreadPoolExecutor(8) as pool:
            tg = [(ip, port, pool.submit(telegram, ip, port))
                  for ip in ("149.154.167.51", "149.154.175.50", "91.108.56.130") for port in (443, 80, 5222)]
            web = [(u, pool.submit(fetch, u)) for u in ("https://www.youtube.com/generate_204", "https://web.telegram.org/")]
            for ip, port, f in tg:
                note(f.result()[0], f"{tag} telegram {ip}:{port}: {f.result()}")
            for u, f in web:
                note(f.result() in (200, 204), f"{tag} {u}: {f.result()}")
    check_all("first")
    logs = json.dumps(ipc({"cmd": "get_logs", "payload": {"lines": 400}}))
    note("gVisor" in logs and "ibr-tun" in logs, "tunnel runs on mihomo with the gVisor stack")
    note("149.154.167.51:443 match" in logs, "service log shows the route of Telegram")
    ipc({"cmd": "stop_tunnel"})
    st = ipc({"cmd": "start_tunnel", "payload": payload})
    note('"active"' in json.dumps(st).lower(), f"restart: {json.dumps(st, ensure_ascii=False)[:400]}")
    check_all("restarted")
    time.sleep(1)
    log = open("proxy.log", errors="replace").read()
    note("149.154.167.51:443" in log, "Telegram traffic seen by the proxy")
    for line in [l for l in log.splitlines() if "youtube" in l or "ERROR" in l][:4]:
        print(f"::notice::proxy log: {line[:300]}")
    if failed:
        logs = ipc({"cmd": "get_logs", "payload": {"lines": 40}})
        print(json.dumps(logs, ensure_ascii=True)[:6000])
finally:
    try:
        ipc({"cmd": "stop_tunnel"})
    finally:
        proxy.kill()
sys.exit(1 if failed else 0)
