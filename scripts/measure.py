#!/usr/bin/env python3
"""Measures Search's real RAM and CPU: every process under it, bwrap children and grandchildren
included (WebKitWebProcess is a grandchild: search -> bwrap -> bwrap -> WebKitWebProcess).

    scripts/measure.py --bin target/release/search blank
    scripts/measure.py --bin target/release/search pages5 --secs 30 --warmup 20

Scenarios (local pages served from a throw-away python http.server):
    blank    one blank tab, idle
    pages5   five small static pages, idle (each a process)
    canvas   a requestAnimationFrame canvas animation (heavy page)
    video    an HTML5 <video> looping a generated clip (needs ffmpeg; skipped without it)

Runs invisibly: `cage` with the wlroots headless backend and pixman renderer (no display variables, so
it can never nest in the real compositor), at nice 15, a private XDG profile and its own
D-Bus session, so nothing touches your display or your profile. Headless means software GL,
so absolute CPU is higher than on a real GPU; compare before/after, not against the desktop.

RAM is PSS (shared pages split between the processes using them), CPU is the share of one core
over the sampling window, from utime+stime in /proc/<pid>/stat. Output is one JSON line.
"""
import argparse, json, os, shutil, signal, subprocess, sys, tempfile, threading, time
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from functools import partial

TK = os.sysconf("SC_CLK_TCK")

PAGES = {
    "blank": ["about:blank"],
    "pages5": [f"http://127.0.0.1:{{port}}/p{i}.html" for i in range(5)],
    "canvas": ["http://127.0.0.1:{port}/canvas.html"],
    "video": ["http://127.0.0.1:{port}/video.html"],
}

CANVAS = """<!doctype html><title>canvas</title><body style="margin:0"><canvas id=c width=900 height=600></canvas>
<script>const c=document.getElementById('c').getContext('2d');let t=0;
function f(){t+=.02;c.fillStyle='#123';c.fillRect(0,0,900,600);
for(let i=0;i<1500;i++){c.fillStyle='hsl('+(i*7+t*50)%360+',80%,60%)';
c.beginPath();c.arc(450+Math.cos(t+i)*400*Math.sin(i*.01),300+Math.sin(t*1.3+i)*250*Math.cos(i*.013),6,0,6.3);c.fill();}
requestAnimationFrame(f)}f()</script>"""


def make_site(root, with_video):
    for i in range(5):
        with open(os.path.join(root, f"p{i}.html"), "w") as f:
            f.write(f"<!doctype html><title>Page {i}</title><h1>Page {i}</h1>" + "<p>lorem ipsum dolor sit amet</p>" * 200)
    with open(os.path.join(root, "canvas.html"), "w") as f:
        f.write(CANVAS)
    if with_video:
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30",
                        "-t", "10", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast",
                        os.path.join(root, "clip.mp4")], check=True)
        with open(os.path.join(root, "video.html"), "w") as f:
            f.write('<!doctype html><title>video</title><video src="clip.mp4" autoplay muted loop width=960></video>')


def serve(root):
    class Quiet(SimpleHTTPRequestHandler):
        def log_message(self, *a):
            pass
    srv = ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=root))
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


def children(pid):
    try:
        with open(f"/proc/{pid}/task/{pid}/children") as f:
            return [int(x) for x in f.read().split()]
    except OSError:
        return []


def tree(root_pid):
    out, todo = [], [root_pid]
    while todo:
        p = todo.pop()
        out.append(p)
        todo.extend(children(p))
    return out


def comm(pid):
    try:
        return open(f"/proc/{pid}/comm").read().strip()
    except OSError:
        return ""


def cpu_ticks(pid):
    try:
        f = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
        return int(f[11]) + int(f[12])
    except (OSError, IndexError):
        return 0


def pss_mb(pid):
    try:
        for line in open(f"/proc/{pid}/smaps_rollup"):
            if line.startswith("Pss:"):
                return int(line.split()[1]) / 1024
    except OSError:
        pass
    return 0.0


def role(c):
    if c.startswith("WebKitWebProc"):
        return "web"
    if c.startswith("WebKitNetwork"):
        return "network"
    if c.startswith("WebKitGPU"):
        return "gpu"
    if c == "bwrap":
        return "bwrap"
    if c == "search":
        return "ui"
    return "other"


def sample(root_pid, secs):
    pids = tree(root_pid)
    a = {p: cpu_ticks(p) for p in pids}
    time.sleep(secs)
    pids = tree(root_pid)
    b = {p: cpu_ticks(p) for p in pids}
    roles = {}
    for p in pids:
        r = role(comm(p))
        d = roles.setdefault(r, {"procs": 0, "cpu": 0.0, "ram_mb": 0.0})
        d["procs"] += 1
        d["cpu"] += (b[p] - a.get(p, b[p])) / TK / secs * 100
        if r != "bwrap":  # the sandbox wrapper holds nothing of its own worth counting
            d["ram_mb"] += pss_mb(p)
    for d in roles.values():
        d["cpu"], d["ram_mb"] = round(d["cpu"], 1), round(d["ram_mb"])
    total = {"cpu": round(sum(d["cpu"] for d in roles.values()), 1),
             "ram_mb": sum(d["ram_mb"] for d in roles.values()),
             "procs": sum(d["procs"] for d in roles.values())}
    return roles, total


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("scenario", choices=list(PAGES))
    ap.add_argument("--bin", default="target/release/search")
    ap.add_argument("--secs", type=int, default=30, help="sampling window")
    ap.add_argument("--warmup", type=int, default=20)
    ap.add_argument("--env", action="append", default=[], help="KEY=VALUE for the app")
    ap.add_argument("--label", default="")
    args = ap.parse_args()

    scratch = tempfile.mkdtemp(prefix="search-measure-")
    site = os.path.join(scratch, "site")
    os.makedirs(site)
    have_ffmpeg = shutil.which("ffmpeg") is not None
    if args.scenario == "video" and not have_ffmpeg:
        print(json.dumps({"scenario": "video", "skipped": "ffmpeg not installed"}))
        shutil.rmtree(scratch, ignore_errors=True)
        return
    make_site(site, args.scenario == "video")
    srv = serve(site)
    port = srv.server_address[1]
    urls = ",".join(u.format(port=port) for u in PAGES[args.scenario])

    env = {k: v for k, v in os.environ.items() if k not in ("WAYLAND_DISPLAY", "DISPLAY", "HYPRLAND_INSTANCE_SIGNATURE")}
    env.update({
        "XDG_CONFIG_HOME": f"{scratch}/c", "XDG_DATA_HOME": f"{scratch}/d", "XDG_CACHE_HOME": f"{scratch}/ca",
        "XDG_RUNTIME_DIR": f"{scratch}/rt",
        "WLR_BACKENDS": "headless", "WLR_LIBINPUT_NO_DEVICES": "1", "WLR_RENDERER": "pixman",
        "WLR_RENDERER_ALLOW_SOFTWARE": "1",
        "SEARCH_URLS": urls, "SEARCH_LOOK": "dark",
    })
    os.makedirs(f"{scratch}/rt", mode=0o700)
    for kv in args.env:
        k, v = kv.split("=", 1)
        env[k] = v
    binary = os.path.abspath(args.bin)
    # nice: this runs while somebody is working on the same machine.
    cmd = ["nice", "-n", "15", "dbus-run-session", "--", "cage", "-d", "--", binary]
    proc = subprocess.Popen(cmd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    try:
        # The app is the child named `search`; wait for it to appear.
        app = None
        for _ in range(60):
            for p in tree(proc.pid):
                if comm(p) == "search":
                    app = p
            if app:
                break
            time.sleep(0.5)
        if not app:
            print(json.dumps({"scenario": args.scenario, "error": "search did not start"}))
            return
        time.sleep(args.warmup)
        roles, total = sample(app, args.secs)
        print(json.dumps({"scenario": args.scenario, "label": args.label, "secs": args.secs, "roles": roles, "total": total}))
    finally:
        try:
            os.killpg(proc.pid, signal.SIGTERM)
        except OSError:
            pass
        time.sleep(1)
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except OSError:
            pass
        srv.shutdown()
        shutil.rmtree(scratch, ignore_errors=True)


if __name__ == "__main__":
    main()
