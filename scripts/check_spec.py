# /// script
# dependencies = ["jsonschema"]
# ///
"""Compare reelq with the published LTX API: request bodies against the OpenAPI spec, prices against
the price list. Uses only --dry-run, so it needs no API key and costs nothing.

usage: uv run scripts/check_spec.py [path to reelq]      (needs ffmpeg and ffprobe)
"""
import json
import re
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

from jsonschema import Draft202012Validator

DOCS = "https://docs.ltx.io"
REELQ = str(Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/reelq").resolve())
problems = []


def fetch(path):
    req = urllib.request.Request(f"{DOCS}/{path}", headers={"User-Agent": "reelq-check"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read().decode()


def deref(node, root):
    """Inline $ref, so that unknown properties can be found."""
    if isinstance(node, list):
        return [deref(n, root) for n in node]
    if not isinstance(node, dict):
        return node
    if "$ref" in node:
        target = root
        for part in node["$ref"].lstrip("#/").split("/"):
            target = target[part]
        return deref(target, root)
    return {k: deref(v, root) for k, v in node.items()}


def close(node):
    """Reject properties the spec does not name (typos would otherwise pass)."""
    if isinstance(node, list):
        return [close(n) for n in node]
    if not isinstance(node, dict):
        return node
    node = {k: close(v) for k, v in node.items()}
    if isinstance(node.get("properties"), dict):
        node.setdefault("additionalProperties", False)
    return node


COMMANDS = [
    ["text", "p", "--camera", "dolly_in", "--no-audio", "-a", "2:3", "-r", "4k", "-d", "auto"],
    ["text", "p", "-m", "ltx-2-3-fast", "-r", "1080p", "-d", "20", "--fps", "25"],
    ["image", "i.png", "p", "--last-frame", "i.png"],
    ["audio", "a.wav", "-i", "i.png", "--last-frame", "i.png", "-p", "p", "--camera", "static"],
    ["audio", "a.wav", "-p", "p", "-m", "ltx-2-3-pro"],
    ["retake", "v.mp4", "-s", "1", "-d", "2.5", "-p", "p", "--replace", "audio", "-r", "1080x1920"],
    ["retake", "v.mp4", "-s", "0", "-d", "2", "--replace", "both"],
    ["extend", "v.mp4", "-d", "4", "--at", "start", "--context", "2", "-p", "p"],
    ["reframe", "v.mp4", "-r", "1080x1920", "--anchor", "top_left"],
    ["reframe", "v.mp4", "-r", "720x900", "--rect", "0,0.35,1"],
    ["upscale", "v.mp4", "--to", "4k"],
    ["hdr", "v.mp4", "--colorspace", "aces2065-1"],
    ["matte", "v.mp4", "--mask", "0=i.png", "--mask", "1.5=i.png"],
    ["composite", "v.mp4", "-p", "p"],
    ["shot-edit", "v.mp4", "p", "-k", "0=i.png", "--strength", "1.2"],
    ["render", "v.mp4", "p", "--look", "i.png", "-k", "1:0.5=i.png"],
    ["translate", "run", "v.mp4", "--to", "ko,en", "--from", "fr", "--mode", "full-video"],
    ["translate", "project", "create", "v.mp4", "--from", "en"],
    ["translate", "transcript", "create", "PID", "--to", "ko"],
    ["translate", "generate", "PID", "TID", "--mode", "audio"],
]


def check_requests(spec, folder):
    used = set()
    for args in COMMANDS:
        run = subprocess.run(
            [REELQ, "--json", *args, "--dry-run"], cwd=folder, capture_output=True, text=True
        )
        if run.returncode:
            problems.append(f"{args}: exit {run.returncode}: {run.stdout}{run.stderr}")
            continue
        out = json.loads(run.stdout)
        path = out["endpoint"].replace("PID", "{project_id}").replace("TID", "{transcript_id}")
        used.add(path)
        if path not in spec["paths"]:
            problems.append(f"{args}: {path} is not in the spec")
            continue
        body = spec["paths"][path]["post"]["requestBody"]["content"]["application/json"]["schema"]
        validator = Draft202012Validator(close(deref(body, spec)))
        for e in validator.iter_errors(out["request"]):
            problems.append(f"{args}: {e.json_path}: {e.message}")
        print(f"{path:<62} {out['estimate']['text']}")
    # Everything the API offers should be reachable.
    offered = {p for p, m in spec["paths"].items() if "post" in m and p.startswith("/v2/")}
    for path in sorted(offered - used):
        problems.append(f"new endpoint without a command: {path}")


def dollars(section):
    return [float(d) for d in re.findall(r"\\?\$(\d+\.\d+)", section)]


# Dollar amounts in the table of each section, as built into pricing.rs.
TABLES = {
    "Retake (Video Editing)": [0.10],
    "Extend (Video Extension)": [0.10],
    "SDR to HDR": [0.20, 0.40, 0.40, 0.80, 0.80, 1.60],
    "Video Translation": [0.025, 1.50, 0.0667, 4.00, 0.10, 0.0075, 0.45, 0.0158, 0.95, 0.0575, 3.45],
    "Video Reframe": [0.10, 0.20],
    "Layout to Render": [0.15, 0.20, 0.30],
    "Alpha Gen": [0.10, 0.25, 1.00],
    "Video Upscale": [0.08, 0.30, 1.20],
    "Video Compositing": [0.20, 0.40, 0.80, 1.60],
    "Shot Edit": [0.12, 0.17],
}


def check_prices(page):
    sections = dict(
        (s.split("\n", 1)[0].strip(), "\n".join(l for l in s.split("\n") if l.startswith("|")))
        for s in page.split("\n## ")[1:]
    )
    models = json.loads(subprocess.check_output([REELQ, "--json", "models"]))["models"]
    generation = {
        "Text-to-Video": "usd_per_second",
        "Image-to-Video": "usd_per_second",
        "Audio-to-Video": "audio_usd_per_second",
    }
    seen = set()
    for name, field in generation.items():
        seen.add(name)
        want = [t[field] for m in models for t in m["tiers"] if t[field] is not None]
        if dollars(sections.get(name, "")) != want:
            problems.append(f"prices differ: {name}: {dollars(sections.get(name, ''))} != {want}")
    for name, want in TABLES.items():
        seen.add(name)
        if dollars(sections.get(name, "")) != want:
            problems.append(f"prices differ: {name}: {dollars(sections.get(name, ''))} != {want}")
    for name, table in sections.items():
        if name not in seen and dollars(table):
            problems.append(f"new price section: {name}")


def media(folder):
    def make(*args):
        subprocess.run(["ffmpeg", "-v", "error", *args], cwd=folder, check=True)

    make("-f", "lavfi", "-i", "testsrc=s=1280x720:r=24:d=5", "-f", "lavfi", "-i",
         "sine=d=5", "-shortest", "-pix_fmt", "yuv420p", "v.mp4")
    make("-f", "lavfi", "-i", "color=s=720x1280", "-frames:v", "1", "i.png")
    make("-f", "lavfi", "-i", "sine=d=4", "a.wav")


with tempfile.TemporaryDirectory() as folder:
    media(folder)
    check_requests(json.loads(fetch("openapi.json")), folder)
check_prices(fetch("pricing.md"))
for p in problems:
    print("PROBLEM", p)
print("ok" if not problems else f"{len(problems)} problem(s)")
sys.exit(bool(problems))
