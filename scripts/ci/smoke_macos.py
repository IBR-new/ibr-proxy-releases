import json, os, socket, struct, subprocess, sys, time, traceback, urllib.request
sys.excepthook = lambda *e: print("::error::" + "".join(traceback.format_exception(*e)).replace("\n", " | ")[:900])
src = open("scripts/ci/smoke_windows.py").read()
ns = {"struct": struct, "os": os, "time": time, "socket": socket}
exec(src[src.index("def telegram"):src.index('with open("proxy.json"')], ns)
res = {}
json.dump({"log": {"level": "info", "output": "proxy.log"},
           "inbounds": [{"type": "mixed", "listen": "127.0.0.1", "listen_port": 19080}],
           "outbounds": [{"type": "direct", "tag": "direct"}],
           "dns": {"servers": [{"type": "udp", "tag": "own", "server": "8.8.8.8"}]},
           "route": {"auto_detect_interface": True, "default_domain_resolver": "own"}}, open("proxy.json", "w"))
cfg = json.loads(subprocess.check_output(["target/debug/examples/dump", "127.0.0.1"]))
cfg["outbounds"][0]["server_port"] = 19080
cfg["log"]["output"] = "tun.log"
json.dump(cfg, open("tun.json", "w"))
ps = [subprocess.Popen(["./sing-box", "run", "-c", c]) for c in ("proxy.json", "tun.json")]
try:
    time.sleep(6)
    res["tun started"] = all(p.poll() is None for p in ps)
    for ip in ("149.154.167.51", "149.154.175.50"):
        res["telegram " + ip] = ns["telegram"](ip)[0]
    try:
        socket.create_connection(("2001:67c:4e8:f002::a", 443), 8); res["ipv6 rejected"] = False
    except OSError as e:
        print(repr(e)); res["ipv6 rejected"] = "refused" in str(e).lower()
    try:
        res["youtube"] = urllib.request.urlopen("https://www.youtube.com/generate_204", timeout=10).status == 204
    except Exception as e:
        print(repr(e)); res["youtube"] = False
    res["via proxy"] = "149.154.167.51:443" in open("proxy.log").read()
finally:
    for p in ps: p.terminate()
print(f"::notice::macOS {res}")
if not all(res.values()):
    print("::error::" + " | ".join(l for l in open("tun.log").read().splitlines() if "ERROR" in l or "FATAL" in l)[:900])
    sys.exit(1)
