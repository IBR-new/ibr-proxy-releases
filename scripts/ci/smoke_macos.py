"""Real macOS check: the service (run as root) + mihomo TUN + DNS switch, then Telegram and YouTube."""
import concurrent.futures as cf, json, os, re, signal, socket, struct, subprocess, sys, time, traceback, urllib.request
sys.excepthook = lambda *e: print("::error::" + "".join(traceback.format_exception(*e)).replace("\n", " | ")[:900])
src = open("scripts/ci/smoke_windows.py").read()
failed = []
exec(src[src.index("def note"):src.index("def ipc")], globals())
exec(src[src.index("def telegram"):src.index('with open("proxy.json"')], globals())
SERVICE = "target/debug/ibr-proxy-service"

def ipc(req):
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(45)
    s.connect("/var/run/ibr-proxy.sock")
    s.sendall((json.dumps(req) + "\n").encode())
    return json.loads(s.makefile().readline())

def dns():
    dev = re.search(r"interface: (\S+)", subprocess.check_output(["route", "-n", "get", "default"], text=True)).group(1)
    order = subprocess.check_output(["networksetup", "-listnetworkserviceorder"], text=True)
    name = re.search(r"\(\d+\) (.+)\n\(Hardware Port: .*Device: " + dev + r"\)", order).group(1)
    return subprocess.check_output(["networksetup", "-getdnsservers", name], text=True).strip()

def service():
    p = subprocess.Popen([SERVICE, "--console"])
    for _ in range(40):
        time.sleep(0.25)
        try:
            ipc({"cmd": "ping"})
            return p
        except OSError:
            pass
    raise RuntimeError("service did not start")

json.dump({"log": {"level": "info", "output": "proxy.log"},
           "inbounds": [{"type": "mixed", "listen": "127.0.0.1", "listen_port": 19080}],
           "outbounds": [{"type": "direct", "tag": "direct"}],
           "dns": {"servers": [{"type": "udp", "tag": "own", "server": "1.1.1.1"}]},
           "route": {"auto_detect_interface": True, "default_domain_resolver": "own"}}, open("proxy.json", "w"))
proxy = subprocess.Popen(["src-tauri/binaries/sing-box", "run", "-c", "proxy.json"])
before = dns()
payload = {"profile": {"id": "t", "name": "T", "protocol": "socks5", "host": "127.0.0.1", "port": 19080, "udp_supported": True},
           "secret": {}, "system_wide": True, "selected_apps": [], "extra_process_names": [],
           "extra_path_regexes": [], "kill_switch": True}

def check_all(tag):
    with cf.ThreadPoolExecutor(8) as pool:
        tg = [(ip, port, pool.submit(telegram, ip, port))
              for ip in ("149.154.167.51", "149.154.175.50", "91.108.56.130") for port in (443, 80, 5222)]
        web = [(u, pool.submit(fetch, u)) for u in ("https://www.youtube.com/generate_204", "https://web.telegram.org/")]
        bad = [f"{ip}:{port} {f.result()}" for ip, port, f in tg if not f.result()[0]]
        note(not bad, f"{tag} telegram, 3 servers x 3 ports, failed: {bad}")
        for u, f in web:
            note(f.result() in (200, 204), f"{tag} {u}: {f.result()}")
    ip = socket.gethostbyname(f"check{int(time.time())}.example.com")
    note(ip.startswith("198.18."), f"{tag} names are answered inside the tunnel: {ip}")
    note(dns() == "8.8.8.8", f"{tag} system DNS: {dns()}")

svc = service()
try:
    for tag in ("first", "restarted"):
        st = ipc({"cmd": "start_tunnel", "payload": payload})
        note('"active"' in json.dumps(st), f"{tag} start: {json.dumps(st, ensure_ascii=False)[:500]}")
        time.sleep(1)
        check_all(tag)
        if tag == "first":
            ipc({"cmd": "reload_rules", "payload": payload})
            check_all("reloaded")
        logs = json.dumps(ipc({"cmd": "get_logs", "payload": {"lines": 400}}), ensure_ascii=False)
        note("gVisor" in logs, f"{tag} runs on mihomo with the gVisor stack")
        ipc({"cmd": "stop_tunnel"})
        note(dns() == before, f"{tag} DNS restored on stop: {dns()}")
    ipc({"cmd": "start_tunnel", "payload": payload})
    svc.send_signal(signal.SIGTERM)
    svc.wait(15)
    note(dns() == before, f"DNS restored on SIGTERM: {dns()}")
    svc = service()
    ipc({"cmd": "start_tunnel", "payload": payload})
    svc.kill()
    svc.wait()
    subprocess.run(["pkill", "-9", "ibr-mihomo"])
    left = dns()
    svc = service()
    note(left == "8.8.8.8" and dns() == before, f"DNS restored after a crash: {left} -> {dns()}")
    note("149.154.167.51:443" in open("proxy.log").read(), "Telegram traffic seen by the proxy")
    if failed:
        print("::error::" + logs[-3000:])
finally:
    try:
        ipc({"cmd": "stop_tunnel"})
    finally:
        svc.terminate()
        proxy.kill()
sys.exit(1 if failed else 0)
