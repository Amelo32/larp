"""larp performance advisor: a small window beside the game that reads larp's log
as it is written and says which setting to change, for the scene you are in.

It never touches the game: it only reads the log file (the new part of it,
every 2 seconds), runs at idle priority, uses no GPU and asks the game for no
extra logging. It does not change settings either (larp reads them while the
game runs): it tells you what to set in F10.

What it reads, about every 5 seconds of play:
  fps, frame times (shortest/median/99th/longest), GPU busy %, draws a frame
  (city/driving vs on foot), objects not drawn for a missing pipeline, video
  memory in use and the budget, and every setting change you make in F10.

Usage:
  pythonw perf_advisor.py              the window (newest log, followed live)
  python  perf_advisor.py --replay LOG print the advice a log would have got
"""

import ctypes
import glob
import math
import os
import re
import sys
import time
from collections import deque
from datetime import datetime

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
# The fork's package keeps this file in Larp\tools\perf-advisor and the logs in Larp\logs;
# LARP_LOG_DIR names another folder.
LOG_DIRS = [d for d in (os.environ.get("LARP_LOG_DIR"), os.path.join(ROOT, "logs"),
                        os.path.join(ROOT, "Larp", "logs")) if d]

MENU_DRAWS = 1000      # under this: menu, loading, pause (not counted)
HEAVY_DRAWS = 7000     # this and above: city streets, driving
WINDOW_S = 90          # seconds of play judged for "now"
MIN_JUDGE_S = 40       # seconds of a scene type needed before advising
SETTLE_S = 10          # seconds left out after a setting change

ANSI = re.compile(r"\x1b\[[0-9;]*m")
STAMP = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?)Z?")
FPS = re.compile(r"larp_gpu::host: ([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) ms\s+preparing")
DRAWS = re.compile(r"(\d+) draws/frame")
DROPPED = re.compile(r"dropped per frame: (\d+) without a host pipeline \((\d+) being made\)")
BUSY = re.compile(r"card about (\d+)% busy")
PRESENTS = re.compile(r"times between presents over (\d+)\s+frames: shortest ([\d.]+) ms, median ([\d.]+), "
                      r"95th percentile ([\d.]+), 99th ([\d.]+), longest ([\d.]+)")
VRAM = re.compile(r"the card's own in use (\d+) MB of a budget of (\d+) MB")
OPTIONS = re.compile(r"\d+ of \d+ options set: (.*)$")
TITLE_OWN = re.compile(r"the title's own values: (.*)$")
CHANGE = re.compile(r"menu: ([a-z0-9_]+) (.+?) -> (.+?), (at once|at the|by the|at the next start)")


def parse_options(s):
    out = {}
    for part in s.split(", "):
        if "=" in part:
            k, v = part.split("=", 1)
            v = v.strip().split()
            out[k.strip()] = v[0] if v else ""
    return out


def when(stamp):
    return datetime.fromisoformat(stamp[:26])


def newest_log():
    logs = []
    for d in LOG_DIRS:
        logs += glob.glob(os.path.join(d, "*.log"))
    return max(logs, key=os.path.getmtime) if logs else None


# ---------------------------------------------------------------- settings

QUALITY = ["low", "medium", "high", "ultra"]
LADDERS = {
    "upscaler_mode": ["50%", "55%", "59%", "63%", "67%", "71%", "77%"],
    "frame_rate": ["30", "40", "60"],
    "frame_generation": ["off", "2x", "3x", "4x", "5x", "6x"],
    "rt_directional_shadows": QUALITY,
    "reflection_quality": QUALITY,
    "lighting_quality": QUALITY,
    "global_illumination_quality": QUALITY,
    "directional_shadow_quality": QUALITY,
    "texture_streaming_quality": QUALITY,
    "weapon_texture_limit": QUALITY,
    "hair_gpu_memory_budget": QUALITY,
    "imposter_quality": QUALITY,
    "directional_screen_space_shadow_quality": ["0", "1", "2", "3"],
    "ssro_sample_count": ["1", "2", "4", "8"],
    "texture_distance_all": ["0.25", "0.5", "0.75", "1", "1.5", "2", "4"],
    "texture_distance_high_mat": ["0.0625", "0.125", "0.1875", "0.25", "0.375", "0.5", "1"],
    "texture_upgrades_a_frame": ["1", "2", "5", "10", "20", "40"],
    "vehicle_hd_count": ["0", "1", "2", "3", "4", "6", "8"],
}
F10 = {
    "upscaler_mode": "Upscaler mode",
    "frame_rate": "Frame-rate cap",
    "frame_generation": "Frame generation",
    "rt_directional_shadows": "Ray-traced sun shadows",
    "reflection_quality": "Reflection quality",
    "lighting_quality": "Lighting quality",
    "global_illumination_quality": "Global illumination quality",
    "directional_shadow_quality": "Sun shadow quality",
    "texture_streaming_quality": "Texture streaming quality",
    "weapon_texture_limit": "Weapon texture limit",
    "hair_gpu_memory_budget": "Hair memory budget",
    "imposter_quality": "Imposter quality",
    "directional_screen_space_shadow_quality": "Sun screen-space shadows",
    "ssro_sample_count": "Screen-space samples",
    "texture_distance_all": "Texture distance, all",
    "texture_distance_high_mat": "Texture distance, high mat.",
    "texture_upgrades_a_frame": "Texture upgrades a frame",
    "vehicle_hd_count": "High-detail vehicles",
}
UPSCALER_NAMES = {"native": "100%", "ultra quality": "77%", "quality": "67%", "balanced": "58%",
                  "performance": "50%", "ultra performance": "33%"}

# Cheapest picture loss first: what to lower when the card cannot hold the cap.
LOWER_ORDER = [
    ("directional_screen_space_shadow_quality", "0", "the ray-traced sun shadows already draw these"),
    ("ssro_sample_count", "2", "small loss in screen-space reflections and occlusion"),
    ("rt_directional_shadows", "medium", "fewer rays a pixel; ray reconstruction hides most of the extra noise"),
    ("lighting_quality", "medium", "slightly flatter lighting"),
    ("reflection_quality", "medium", "softer reflections on glass and wet roads"),
    ("frame_generation", "2x", "frame generation itself takes GPU time; 2x also shows fewer generated frames"),
    ("upscaler_mode", "50%", "lower render size: the last resort, it costs the most clarity"),
]
# Most picture gained first: what to raise when there is room.
RAISE_ORDER = [
    ("upscaler_mode", "71%", "render size is the biggest clarity gain with ray reconstruction"),
    ("rt_directional_shadows", "high", "cleaner sun shadows (and the leaf-shaped shadow fix)"),
    ("reflection_quality", "high", "sharper reflections on glass and wet roads"),
    ("lighting_quality", "high", "richer lighting"),
]
MEMORY_RAISE = [
    ("texture_streaming_quality", "ultra", "sharper textures load in more of the time"),
    ("weapon_texture_limit", "ultra", "sharper guns up close"),
    ("hair_gpu_memory_budget", "ultra", "more detailed hair at a distance"),
    ("imposter_quality", "high", "sharper flat stand-ins for far buildings and trees"),
    ("texture_distance_high_mat", "0.5", "detailed materials stay sharp farther away"),
]
MEMORY_LOWER = [
    ("texture_distance_all", "2", "textures go coarse a little sooner in the distance"),
    ("texture_streaming_quality", "high", "slightly later sharp textures"),
]


def norm(key, value):
    if value is None:
        return None
    v = str(value).strip().lower()
    if key == "upscaler_mode":
        v = UPSCALER_NAMES.get(v, v)
        try:
            f = float(v.rstrip("%"))
            if f <= 1.0:
                f *= 100
            return f"{round(f)}%"
        except ValueError:
            return v
    return v


def pos(key, value):
    """Place of a value on its ladder (between steps for the upscaler)."""
    lad = LADDERS[key]
    v = norm(key, value)
    if v in lad:
        return lad.index(v)
    if key == "upscaler_mode" and v and v.endswith("%"):
        f = float(v[:-1])
        nums = [float(x[:-1]) for x in lad]
        for i, n in enumerate(nums):
            if f < n:
                return i - 0.5
        return len(lad) - 0.5
    return None


def step(key, value, up):
    """The next value up or down, or None at the end."""
    p = pos(key, value)
    lad = LADDERS[key]
    if p is None:
        return None
    i = math.floor(p) + 1 if up else math.ceil(p) - 1
    return lad[i] if 0 <= i < len(lad) else None


def pct(v):
    try:
        return float(norm("upscaler_mode", v).rstrip("%")) / 100
    except (ValueError, AttributeError):
        return None


# ---------------------------------------------------------------- the log

class Sample:
    __slots__ = ("t", "secs", "fps", "cpu", "draws", "busy", "dropped", "making",
                 "p99", "longest", "vram", "budget")


class Tail:
    """Follows the newest larp log, reading only what was added since the last poll."""

    def __init__(self, path=None, on_sample=None):
        self.fixed = path
        self.on_sample = on_sample
        self.path = None
        self.reset()

    def reset(self):
        self.offset = 0
        self.utf16 = None
        self.carry = b""
        self.text = ""
        self.record = None
        self.settings = {}
        self.title = {}
        self.changes = []          # (log time, key, old, new)
        self.changed_t = None
        self.samples = deque(maxlen=3000)
        self.last_t = None
        self.pres = None
        self.vram = None
        self.last_log_t = None

    def setting(self, key):
        v = self.settings.get(key)
        if v is None or v == "default":
            v = self.title.get(key)
        return v

    def poll(self):
        path = self.fixed or newest_log()
        if path != self.path:
            self.path = path
            self.reset()
        if not self.path:
            return
        try:
            size = os.path.getsize(self.path)
            if size < self.offset:
                self.reset()
            if size == self.offset:
                return
            with open(self.path, "rb") as fh:
                fh.seek(self.offset)
                data = self.carry + fh.read(4 << 20)   # at most 4 MB a poll
        except OSError:
            return
        self.offset += len(data) - len(self.carry)
        if self.utf16 is None:
            self.utf16 = data[:2] == b"\xff\xfe" or data[1:2] == b"\x00"
            if data[:2] == b"\xff\xfe":
                data = data[2:]
        if self.utf16:
            cut = len(data) - (len(data) % 2)
            self.carry, data = data[cut:], data[:cut]
            chunk = data.decode("utf-16-le", errors="replace")
        else:
            cut = data.rfind(b"\n") + 1
            self.carry, data = data[cut:], data[:cut]
            chunk = data.decode("utf-8", errors="replace")
        self.text += ANSI.sub("", chunk).replace("\r", "")
        lines = self.text.split("\n")
        self.text = lines.pop()
        for line in lines:
            if STAMP.match(line):
                if self.record is not None:
                    self.handle(self.record)
                self.record = line
            elif self.record is not None:
                self.record += " " + line.strip()

    def handle(self, rec):
        m = STAMP.match(rec)
        t = when(m.group(1))
        self.last_log_t = t
        o = OPTIONS.search(rec)
        if o and "settings" in rec:
            self.settings = parse_options(o.group(1))
            self.changed_t = t
            self.last_t = None
            return
        o = TITLE_OWN.search(rec)
        if o:
            self.title = parse_options(o.group(1))
            return
        c = CHANGE.search(rec)
        if c:
            if "at the next start" not in rec:
                old = self.setting(c.group(1))
                self.settings[c.group(1)] = c.group(3)
                self.changes.append((t, c.group(1), old, c.group(3)))
                self.changed_t = t
            return
        p = PRESENTS.search(rec)
        if p:
            self.pres = (float(p.group(5)), float(p.group(6)))
            return
        v = VRAM.search(rec)
        if v and "card memory" in rec:
            self.vram = (int(v.group(1)), int(v.group(2)))
            if self.samples and self.samples[-1].t == t.replace(microsecond=0):
                self.samples[-1].vram, self.samples[-1].budget = self.vram
            return
        f = FPS.search(rec)
        if not f:
            return
        secs = 5.0 if self.last_t is None else min(max((t - self.last_t).total_seconds(), 0.5), 10.0)
        self.last_t = t
        d = DRAWS.search(rec)
        b = BUSY.search(rec)
        dr = DROPPED.search(rec)
        s = Sample()
        s.t = t.replace(microsecond=0)
        s.secs = secs
        s.fps = float(f.group(1))
        s.cpu = float(f.group(3))
        s.draws = int(d.group(1)) if d else 0
        s.busy = int(b.group(1)) if b else None
        s.dropped = int(dr.group(1)) if dr else 0
        s.making = int(dr.group(2)) if dr else 0
        s.p99, s.longest = self.pres if self.pres else (None, None)
        self.pres = None
        s.vram, s.budget = self.vram if self.vram else (None, None)
        self.samples.append(s)
        if self.on_sample:
            self.on_sample(self)


# ---------------------------------------------------------------- judging

def window(tail, seconds=WINDOW_S, keep=None):
    """Gameplay samples of the last `seconds` of play since the last setting change (settled);
    with `keep`, only the samples it accepts count."""
    out, total = [], 0.0
    since = None
    if tail.changed_t is not None:
        since = tail.changed_t.timestamp() + SETTLE_S
    for s in reversed(tail.samples):
        if since is not None and s.t.timestamp() < since:
            break
        if s.draws < MENU_DRAWS or (keep and not keep(s)):
            continue
        out.append(s)
        total += s.secs
        if total >= seconds:
            break
    out.reverse()
    return out


def recent_play(tail, seconds):
    """Gameplay samples of the last `seconds` of log time, leaving out the first 20 s after a
    load, a menu or a pause (their long frames are the load's, not the game's)."""
    if not tail.samples:
        return []
    end = tail.samples[-1].t.timestamp()
    out, calm_from = [], None
    for s in tail.samples:
        t = s.t.timestamp()
        if s.draws < MENU_DRAWS:
            calm_from = t + 20
            continue
        if t >= end - seconds and (calm_from is None or t >= calm_from):
            out.append(s)
    return out


def summary(samples):
    secs = sum(s.secs for s in samples)
    if secs <= 0:
        return None
    avg = sum(s.secs * s.fps for s in samples) / secs
    fps = sorted(s.fps for s in samples)
    low = fps[max(0, int(len(fps) * 0.05) - 1)] if len(fps) >= 5 else fps[0]
    busy = [s for s in samples if s.busy is not None]
    gpu = sum(s.secs * s.busy for s in busy) / sum(s.secs for s in busy) if busy else None
    gpu_peak = max((s.busy for s in busy), default=None)
    cpu = sum(s.secs * s.cpu for s in samples) / secs
    long_ = [s.longest for s in samples if s.longest is not None]
    return dict(secs=secs, avg=avg, low=low, gpu=gpu, gpu_peak=gpu_peak, cpu=cpu,
                longest=max(long_) if long_ else None,
                dropped=max(s.dropped for s in samples), making=max(s.making for s in samples))


class Advice:
    def __init__(self, level, title, detail="", key=None, value=None):
        self.level = level      # "bad", "warn", "good", "info"
        self.title = title
        self.detail = detail
        self.key = key
        self.value = value


def setting_line(tail, key, target, why):
    cur = tail.setting(key)
    shown = norm(key, cur) if cur is not None else "?"
    return f"{F10.get(key, key)}: {shown} → {target}", why


def first_lower(tail):
    for key, floor, why in LOWER_ORDER:
        cur = tail.setting(key)
        if cur is None:
            continue
        p, pf = pos(key, cur), pos(key, floor)
        if p is None or pf is None or p <= pf:
            continue
        target = step(key, cur, up=False)
        if target:
            yield key, target, why


def first_raise(tail):
    for key, ceil, why in RAISE_ORDER:
        cur = tail.setting(key)
        if cur is None:
            continue
        p, pc = pos(key, cur), pos(key, ceil)
        if p is None or pc is None or p >= pc:
            continue
        target = step(key, cur, up=True)
        if target:
            yield key, target, why


def upscale_cost(busy, old, new):
    """Rough GPU busy after a render-size change: about 75% of the frame scales with pixels."""
    a, b = pct(old), pct(new)
    if busy is None or not a or not b:
        return None
    return busy * (0.25 + 0.75 * (b / a) ** 2)


def judge(tail):
    """What to show: (scene, numbers, [Advice])."""
    now = window(tail, 15)
    scene = "menu / loading"
    if now:
        d = sum(s.draws for s in now) / len(now)
        scene = "city / driving" if d >= HEAVY_DRAWS else "on foot / quiet"
    win = window(tail)
    heavy = window(tail, 180, lambda s: s.draws >= HEAVY_DRAWS)   # the last 3 min of city play
    light = [s for s in win if MENU_DRAWS <= s.draws < HEAVY_DRAWS]
    allst, hv, lt = summary(win), summary(heavy), summary(light)
    cap = 30.0
    try:
        cap = float(tail.setting("frame_rate") or 30)
    except ValueError:
        pass
    interval = 1000.0 / cap
    out = []

    if not win:
        out.append(Advice("info", "Waiting for gameplay",
                          "Advice starts after about 40 s of play (menus, loading and the 10 s after a setting change are not counted)."))
        return scene, allst, hv, lt, cap, out

    # The scene that decides: the city when there is enough of it, else what there is.
    judge_st = hv if hv and hv["secs"] >= MIN_JUDGE_S else (allst if allst["secs"] >= MIN_JUDGE_S else None)
    where = "in the city" if judge_st is hv else "so far"
    if judge_st is None:
        out.append(Advice("info", f"Measuring… {allst['secs']:.0f} s of {MIN_JUDGE_S} s",
                          "Play normally; drive through the city for the most useful advice."))
    else:
        gpu = judge_st["gpu"]
        holds = judge_st["avg"] >= cap - 0.7 and judge_st["low"] >= cap - 2.0
        if not holds and gpu is not None and gpu >= 88:
            out.append(Advice("bad", f"The card cannot hold {cap:.0f} fps {where}",
                              f"Average {judge_st['avg']:.1f}, worst 5% {judge_st['low']:.1f}, GPU {gpu:.0f}% busy. Lower one setting:"))
            for i, (key, target, why) in enumerate(first_lower(tail)):
                line, why = setting_line(tail, key, target, why)
                if key == "upscaler_mode":
                    est = upscale_cost(gpu, tail.setting(key), target)
                    if est:
                        why += f" (GPU about {est:.0f}%)"
                out.append(Advice("warn" if i else "bad", line, why, key, target))
                if i == 1:
                    break
        elif not holds and gpu is not None and gpu < 75:
            out.append(Advice("warn", f"Below {cap:.0f} fps {where}, but the card is only {gpu:.0f}% busy",
                              "The game's own thread or streaming is the limit, not graphics: lowering graphics settings "
                              "will not help much. High-detail vehicles or object detail distance lower helps a little."))
        elif holds and gpu is not None and gpu <= 80 and judge_st is not hv:
            out.append(Advice("good", f"Steady {cap:.0f} fps so far, GPU {gpu:.0f}% busy",
                              "Drive through the city for a minute before raising anything: it is the heaviest place, "
                              "and the advice to raise waits for it."))
        elif holds and gpu is not None and gpu <= 80:
            room = 88 - gpu
            out.append(Advice("good", f"Room to spare {where}: GPU {gpu:.0f}% busy at a steady {cap:.0f} fps",
                              "Raise one setting, then play a minute in the city again:"))
            shown = 0
            for key, target, why in first_raise(tail):
                line, why2 = setting_line(tail, key, target, why)
                if key == "upscaler_mode":
                    est = upscale_cost(gpu, tail.setting(key), target)
                    if est is None or est > 90:
                        continue
                    why2 += f" (GPU about {est:.0f}%)"
                out.append(Advice("good" if not shown else "info", line, why2, key, target))
                shown += 1
                if shown == 2:
                    break
            if gpu * 40 / cap <= 85 and cap < 40:
                out.append(Advice("info", f"Frame-rate cap: {cap:.0f} → 40",
                                  f"GPU would be about {gpu * 40 / cap:.0f}% busy. A higher base frame rate gives frame "
                                  "generation less to guess, so fewer artifacts (and less input lag)."))
            if shown == 0 and room > 0:
                out.append(Advice("info", "Everything in the list is already at its top", ""))
        elif holds:
            out.append(Advice("good", f"Steady {cap:.0f} fps {where}, GPU {gpu:.0f}% busy",
                              "Balanced: no change needed. Under 80% busy there would be room to raise something."))
        else:
            out.append(Advice("warn", f"Some drops {where}", f"Average {judge_st['avg']:.1f}, worst 5% {judge_st['low']:.1f}."))

    # Stutter: frames that took far longer than the interval.
    recent = recent_play(tail, 60)
    spikes = [s for s in recent if s.longest is not None and s.longest > interval * 1.8]
    if recent and len(spikes) >= 2:
        making = max(s.making for s in recent)
        worst = max(s.longest for s in spikes)
        if making:
            out.append(Advice("warn", f"Hitches: {len(spikes)} in the last minute (worst {worst:.0f} ms)",
                              f"{making} pipelines are still being compiled: this settles by itself after a while in a new area."))
        else:
            cur = tail.setting("texture_upgrades_a_frame")
            tip = ""
            if cur and pos("texture_upgrades_a_frame", cur) is not None and pos("texture_upgrades_a_frame", cur) >= 5:
                tip = " Texture upgrades a frame 40 → 20 spreads texture loading over more frames."
            out.append(Advice("warn", f"Hitches: {len(spikes)} in the last minute (worst {worst:.0f} ms)",
                              "Not shader compiling, so most likely streaming." + tip,
                              "texture_upgrades_a_frame" if tip else None, "20" if tip else None))
    if recent and max(s.dropped for s in recent) > 0:
        out.append(Advice("info", "Some objects were skipped for a missing pipeline",
                          "They pop in once compiled (a new area, or after a driver or build update)."))

    # Video memory.
    if tail.vram:
        used, budget = tail.vram
        share = used / budget if budget else 0
        if share >= 0.93:
            out.append(Advice("bad", f"Video memory nearly full: {used / 1024:.1f} of {budget / 1024:.1f} GB",
                              "Full memory causes stutter and blurry textures. Lower one:"))
            for key, target, why in MEMORY_LOWER:
                cur = tail.setting(key)
                if cur is not None and pos(key, cur) is not None and pos(key, cur) > pos(key, target):
                    line, why = setting_line(tail, key, target, why)
                    out.append(Advice("warn", line, why, key, target))
                    break
        elif share <= 0.78 and allst and allst["secs"] >= 120:
            free = (budget - used) / 1024
            items = []
            for key, target, why in MEMORY_RAISE:
                cur = tail.setting(key)
                if cur is not None and pos(key, cur) is not None and pos(key, cur) < pos(key, target):
                    items.append((key, target, why))
            if items:
                out.append(Advice("info", f"{free:.1f} GB of video memory free: memory-only upgrades (almost no fps cost)", ""))
                for key, target, why in items[:3]:
                    line, why = setting_line(tail, key, target, why)
                    out.append(Advice("info", line, why, key, target))
    return scene, allst, hv, lt, cap, out


# ---------------------------------------------------------------- the window

def low_priority():
    if os.name == "nt":
        try:
            from ctypes import wintypes
            k = ctypes.WinDLL("kernel32", use_last_error=True)
            k.GetCurrentProcess.restype = wintypes.HANDLE
            k.SetPriorityClass.argtypes = (wintypes.HANDLE, wintypes.DWORD)
            k.SetPriorityClass.restype = wintypes.BOOL
            k.SetPriorityClass(k.GetCurrentProcess(), 0x40)   # IDLE_PRIORITY_CLASS
        except Exception:
            pass


COLORS = {"bad": "#ff6b6b", "warn": "#ffb454", "good": "#7bd88f", "info": "#9aa4b2"}
BG, FG, MUTED, PANEL = "#16181d", "#e6e6e6", "#8a919c", "#20232a"


def run_window(selftest=0, path=None):
    import tkinter as tk

    low_priority()
    tail = Tail(path)
    root = tk.Tk()
    root.title("larp advisor")
    root.configure(bg=BG)
    sw = root.winfo_screenwidth()
    root.geometry(f"380x760+{max(0, sw - 400)}+40")
    root.attributes("-topmost", True)
    root.attributes("-alpha", 0.94)

    head = tk.Frame(root, bg=BG)
    head.pack(fill="x", padx=10, pady=(8, 2))
    scene_l = tk.Label(head, text="", bg=BG, fg=FG, font=("Segoe UI Semibold", 12), anchor="w")
    scene_l.pack(side="left")
    top_v = tk.BooleanVar(value=True)
    tk.Checkbutton(head, text="on top", variable=top_v, bg=BG, fg=MUTED, selectcolor=PANEL,
                   activebackground=BG, activeforeground=FG, bd=0,
                   command=lambda: root.attributes("-topmost", top_v.get())).pack(side="right")

    nums = tk.Frame(root, bg=PANEL)
    nums.pack(fill="x", padx=10, pady=4)
    cells = {}
    for i, (k, label) in enumerate([("fps", "game fps"), ("low", "worst 5%"), ("gpu", "GPU busy"),
                                     ("vram", "video mem"), ("ft", "longest frame"), ("out", "on screen")]):
        f = tk.Frame(nums, bg=PANEL)
        f.grid(row=i // 3, column=i % 3, sticky="nsew", padx=6, pady=4)
        v = tk.Label(f, text="–", bg=PANEL, fg=FG, font=("Segoe UI Semibold", 15))
        v.pack(anchor="w")
        tk.Label(f, text=label, bg=PANEL, fg=MUTED, font=("Segoe UI", 8)).pack(anchor="w")
        cells[k] = v
    for c in range(3):
        nums.columnconfigure(c, weight=1)

    graph = tk.Canvas(root, height=90, bg=PANEL, highlightthickness=0)
    graph.pack(fill="x", padx=10, pady=4)
    legend = tk.Label(root, text="last 5 min of play:  ━ fps (vs cap)   ━ GPU busy %", bg=BG, fg=MUTED,
                      font=("Segoe UI", 8), anchor="w")
    legend.pack(fill="x", padx=10)

    tk.Label(root, text="ADVICE", bg=BG, fg=MUTED, font=("Segoe UI Semibold", 9), anchor="w").pack(fill="x", padx=10, pady=(8, 0))
    adv = tk.Text(root, bg=BG, fg=FG, bd=0, wrap="word", font=("Segoe UI", 10), height=18,
                  padx=4, pady=2, cursor="arrow")
    adv.pack(fill="both", expand=True, padx=8)
    for lvl, col in COLORS.items():
        adv.tag_configure(lvl, foreground=col, font=("Segoe UI Semibold", 10), spacing1=6)
    adv.tag_configure("detail", foreground=MUTED, font=("Segoe UI", 9), lmargin1=14, lmargin2=14)

    foot = tk.Label(root, text="", bg=BG, fg=MUTED, font=("Segoe UI", 8), anchor="w", justify="left", wraplength=360)
    foot.pack(fill="x", padx=10, pady=(2, 8))

    last = {"text": None}

    def draw_graph(cap):
        graph.delete("all")
        w = graph.winfo_width() or 360
        h = 90
        pts = [s for s in tail.samples if s.draws >= MENU_DRAWS][-60:]   # ~5 minutes
        graph.create_line(0, 8, w, 8, fill="#30343c", dash=(2, 3))
        if len(pts) < 2:
            return
        n = len(pts)
        xs = [i * (w - 4) / (n - 1) + 2 for i in range(n)]
        fps_y = [h - 6 - min(s.fps / cap, 1.1) / 1.1 * (h - 14) for s in pts]
        gpu_y = [h - 6 - (s.busy or 0) / 100 * (h - 14) for s in pts]
        graph.create_line(*sum(([x, y] for x, y in zip(xs, gpu_y)), []), fill="#c792ea", width=1.5)
        graph.create_line(*sum(([x, y] for x, y in zip(xs, fps_y)), []), fill="#7bd88f", width=2)
        for x, s in zip(xs, pts):
            if s.draws >= HEAVY_DRAWS:
                graph.create_line(x, h - 3, x, h, fill="#ffb454")

    def tick():
        try:
            tail.poll()
            scene, allst, hv, lt, cap, items = judge(tail)
            live = tail.path and time.time() - os.path.getmtime(tail.path) < 20
            scene_l.config(text=("● " if live else "○ ") + scene.capitalize() if live else "Game not running")
            st = summary(window(tail, 20))
            fg_n = {"2x": 2, "3x": 3, "4x": 4, "5x": 5, "6x": 6}.get(norm("frame_generation", tail.setting("frame_generation")), 1)
            if st:
                cells["fps"].config(text=f"{st['avg']:.1f}", fg=COLORS["good"] if st["avg"] >= cap - 0.7 else COLORS["warn"])
                cells["low"].config(text=f"{st['low']:.1f}")
                g = st["gpu"]
                cells["gpu"].config(text=f"{g:.0f}%" if g is not None else "–",
                                    fg=COLORS["bad"] if g and g >= 90 else (COLORS["warn"] if g and g >= 82 else FG))
                cells["ft"].config(text=f"{st['longest']:.0f} ms" if st["longest"] else "–",
                                   fg=COLORS["warn"] if st["longest"] and st["longest"] > 1800 / cap else FG)
                cells["out"].config(text=f"{st['avg'] * fg_n:.0f}")
            if tail.vram:
                u, b = tail.vram
                cells["vram"].config(text=f"{u / 1024:.1f}/{b / 1024:.0f}",
                                     fg=COLORS["bad"] if u / b >= 0.93 else FG)
            draw_graph(cap)
            text = [(a.level, a.title, a.detail) for a in items]
            if text != last["text"]:
                last["text"] = text
                adv.config(state="normal")
                adv.delete("1.0", "end")
                for lvl, title, detail in text:
                    adv.insert("end", ("▲ " if lvl == "good" else "▼ " if lvl in ("bad",) else "• ") + title + "\n", lvl)
                    if detail:
                        adv.insert("end", detail + "\n", "detail")
                adv.config(state="disabled")
            keys = ["upscaler_mode", "frame_generation", "rt_directional_shadows", "reflection_quality", "lighting_quality"]
            short = {"upscaler_mode": "upscaler", "frame_generation": "FG", "rt_directional_shadows": "RT sun",
                     "reflection_quality": "reflections", "lighting_quality": "lighting"}
            cur = "  ".join(f"{short[k]} {norm(k, tail.setting(k))}" for k in keys if tail.setting(k))
            last_change = tail.changes[-1] if tail.changes else None
            ch = f"\nlast change: {last_change[1]} {last_change[2]} → {last_change[3]}" if last_change else ""
            foot.config(text=f"{os.path.basename(tail.path) if tail.path else 'no log'}\n{cur}{ch}")
        except Exception as e:   # never die: show it and keep going
            foot.config(text=f"error: {e}")
        root.after(2000, tick)

    tick()
    if selftest:
        def dump():
            sys.stdout.reconfigure(encoding="utf-8", errors="replace")
            print("scene:", scene_l.cget("text"))
            print("numbers:", {k: v.cget("text") for k, v in cells.items()})
            print("advice:\n" + adv.get("1.0", "end").strip())
            print("foot:", foot.cget("text"))
            root.destroy()
        root.after(selftest * 1000, dump)
    root.mainloop()


def replay(path):
    """Print the advice a recorded log would have got, once a minute of log time."""
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    state = {"at": None, "changes": 0}

    def on_sample(tail):
        while state["changes"] < len(tail.changes):
            t, k, old, new = tail.changes[state["changes"]]
            print(f"\n[{t:%H:%M:%S}] you changed {k}: {old} -> {new}")
            state["changes"] += 1
        s = tail.samples[-1]
        if state["at"] is None or (s.t - state["at"]).total_seconds() >= 60:
            state["at"] = s.t
            scene, allst, hv, lt, cap, items = judge(tail)
            print(f"\n[{s.t:%H:%M:%S}] {scene}")
            for a in items:
                print(f"  {a.level:5} {a.title}")
                if a.detail:
                    print(f"        {a.detail}")

    tail = Tail(path, on_sample)
    while True:
        before = tail.offset
        tail.poll()
        if tail.offset == before:
            break


def main(argv):
    if "--replay" in argv:
        i = argv.index("--replay")
        path = argv[i + 1] if len(argv) > i + 1 else newest_log()
        replay(path)
        return 0
    if "--selftest" in argv:
        i = argv.index("--selftest")
        run_window(5, argv[i + 1] if len(argv) > i + 1 else None)
        return 0
    run_window()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
