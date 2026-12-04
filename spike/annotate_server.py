"""Local listening page for the control clips.

Serves a small web UI on 127.0.0.1: plays each clip, shows the reference label
and an embedding-based hint from the old-project registry, and writes answers
back to `data/control/annotation.csv` after every click.

    .venv/bin/python spike/annotate_server.py \
        --registry ~/projects/meeting-worker/data/speakers

Open http://127.0.0.1:8765 (the script prints the URL).

Hints are computed by comparing the clip embedding with the named speaker
profiles in the registry. They are a convenience, not ground truth: the
registry was built by the same pipeline that produced the reference labels, so
hints must be confirmed by ear.

`--report` only prints the auto-check table (clip -> top-1 vs reference) and
does not start the server.
"""

from __future__ import annotations

import argparse
import csv
import json
import os
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import unquote, urlparse

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

CSV_FIELDS = ["meeting", "clip", "start_s", "end_s", "ref_person",
              "verified_person", "ok", "notes"]


def load_rows(path: str) -> list[dict]:
    with open(path, newline="") as f:
        return list(csv.DictReader(f))


def save_rows(path: str, rows: list[dict]) -> None:
    tmp = path + ".tmp"
    with open(tmp, "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=CSV_FIELDS)
        w.writeheader()
        w.writerows(rows)
    os.replace(tmp, path)


def compute_hints(rows, clips_dir, registry_path, model_path, cache_path, threads=4):
    """Top-3 registry matches per clip, cached next to the control clips."""
    if os.path.exists(cache_path):
        cached = json.load(open(cache_path))
        if all(r["clip"] in cached for r in rows):
            return cached

    sys.path.insert(0, HERE)
    from lib.audio import center_crop, read_wav
    from lib.embed import OnnxEmbedder
    from evaluate import load_registry

    gallery = load_registry(registry_path)
    embedder = OnnxEmbedder(model_path, threads=threads)
    hints = {}
    for n, row in enumerate(rows, 1):
        path = os.path.join(clips_dir, row["clip"])
        wav, sr = read_wav(path)
        e = embedder(center_crop(wav, sr, 10.0))
        scores = sorted(((float(e @ v), k) for k, v in gallery.items()), reverse=True)
        hints[row["clip"]] = [
            {"name": name, "score": round(score, 3)} for score, name in scores[:3]
        ]
        print(f"  hint {n}/{len(rows)} {row['clip']}: {hints[row['clip']][0]['name']} "
              f"({hints[row['clip']][0]['score']:.2f})")
    with open(cache_path, "w") as f:
        json.dump(hints, f, ensure_ascii=False, indent=1)
    return hints


def summarize(rows) -> dict:
    ok = sum(1 for r in rows if r["ok"] == "1")
    bad = sum(1 for r in rows if r["ok"] == "0")
    pending = sum(1 for r in rows if not r["verified_person"])
    return {
        "total": len(rows),
        "ok": ok,
        "bad": bad,
        "pending": pending,
        "wrong": [
            {"clip": r["clip"], "meeting": r["meeting"], "ref": r["ref_person"],
             "heard": r["verified_person"]}
            for r in rows if r["ok"] == "0"
        ],
    }


class State:
    def __init__(self, csv_path, clips_dir, hints):
        self.csv_path = csv_path
        self.clips_dir = clips_dir
        self.rows = load_rows(csv_path)
        self.hints = hints
        self.lock = threading.Lock()

    def payload(self) -> dict:
        rows = []
        for r in self.rows:
            row = dict(r)
            row["hints"] = self.hints.get(r["clip"], [])
            rows.append(row)
        return {
            "rows": rows,
            "names": sorted({r["ref_person"] for r in self.rows} | set(self.hints_names())),
            "summary": summarize(self.rows),
        }

    def hints_names(self):
        for items in self.hints.values():
            for h in items:
                yield h["name"]

    def answer(self, clip: str, person: str, ok: str, notes: str) -> dict:
        with self.lock:
            for r in self.rows:
                if r["clip"] == clip:
                    r["verified_person"] = person
                    r["ok"] = ok
                    r["notes"] = notes
                    break
            save_rows(self.csv_path, self.rows)
            return summarize(self.rows)

    def reset(self) -> dict:
        with self.lock:
            for r in self.rows:
                r["verified_person"] = r["ok"] = r["notes"] = ""
            save_rows(self.csv_path, self.rows)
            return summarize(self.rows)


class Handler(BaseHTTPRequestHandler):
    state: State = None  # set in main()
    app_html: str = ""

    def log_message(self, fmt, *args):  # keep the console clean
        pass

    def _send(self, status: int, body: bytes, ctype: str) -> None:
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def _json(self, obj, status: int = 200) -> None:
        self._send(status, json.dumps(obj, ensure_ascii=False).encode(), "application/json")

    def do_GET(self):
        path = urlparse(self.path).path
        if path in ("/", "/index.html"):
            self._send(200, self.app_html.encode(), "text/html; charset=utf-8")
            return
        if path == "/api/rows":
            self._json(self.state.payload())
            return
        if path.startswith("/clips/"):
            name = os.path.basename(unquote(path[len("/clips/"):]))
            full = os.path.join(self.state.clips_dir, name)
            if not os.path.isfile(full):
                self._send(404, b"not found", "text/plain")
                return
            with open(full, "rb") as f:
                data = f.read()
            self._send(200, data, "audio/wav")
            return
        self._send(404, b"not found", "text/plain")

    def do_POST(self):
        path = urlparse(self.path).path
        length = int(self.headers.get("Content-Length") or 0)
        try:
            body = json.loads(self.rfile.read(length) or b"{}")
        except json.JSONDecodeError:
            self._json({"error": "bad json"}, 400)
            return
        if path == "/api/answer":
            clip = str(body.get("clip", ""))
            person = str(body.get("person", ""))
            ok = str(body.get("ok", ""))
            notes = str(body.get("notes", ""))
            if not any(r["clip"] == clip for r in self.state.rows):
                self._json({"error": "unknown clip"}, 400)
                return
            self._json(self.state.answer(clip, person, ok, notes))
            return
        if path == "/api/reset":
            self._json(self.state.reset())
            return
        self._json({"error": "not found"}, 404)


def print_report(rows, hints) -> None:
    print(f"{'clip':16} {'ref':20} {'top-1':20} {'score':>5}  flag")
    mism = 0
    for r in rows:
        top = (hints.get(r["clip"]) or [{}])[0]
        name = top.get("name", "?")
        score = top.get("score", 0.0)
        flag = "OK" if name == r["ref_person"] else "DIFF"
        mism += flag == "DIFF"
        print(f"{r['clip']:16} {r['ref_person']:20} {name:20} {score:5.2f}  {flag}")
    print(f"\n{len(rows) - mism}/{len(rows)} клипов совпали с топ-1 реестра; "
          f"расхождений: {mism}")
    print("Это автопроверка, не ручной эталон: реестр построен тем же пайплайном.")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--csv", default="data/control/annotation.csv")
    ap.add_argument("--clips", default="data/control")
    ap.add_argument("--registry", default=None,
                    help="old-project speakers dir with registry.json")
    ap.add_argument("--model", default="spike/models/wespeaker_en_voxceleb_resnet34_LM.onnx")
    ap.add_argument("--hints-cache", default="data/control/hints.json")
    ap.add_argument("--refresh-hints", action="store_true")
    ap.add_argument("--report", action="store_true", help="print auto-check and exit")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=8765)
    ap.add_argument("--open", action="store_true", help="open the page in the default browser")
    ap.add_argument("--threads", type=int, default=4)
    args = ap.parse_args()

    rows = load_rows(args.csv)
    hints = {}
    if args.registry:
        if args.refresh_hints and os.path.exists(args.hints_cache):
            os.remove(args.hints_cache)
        print("computing hints from registry...")
        hints = compute_hints(rows, args.clips, args.registry, args.model,
                              args.hints_cache, args.threads)
    else:
        print("! --registry not set: page will work without hints")

    if args.report:
        print_report(rows, hints)
        return

    with open(os.path.join(HERE, "annotate_app.html"), encoding="utf-8") as f:
        Handler.app_html = f.read()
    Handler.state = State(args.csv, args.clips, hints)

    server = ThreadingHTTPServer((args.host, args.port), Handler)
    done = sum(1 for r in rows if r["verified_person"])
    url = f"http://{args.host}:{args.port}/"
    print(f"clips: {len(rows)}, already answered: {done}")
    print(f"Откройте в браузере (обязательно с http://): {url}")
    print("Ctrl+C — остановить")
    if args.open:
        import webbrowser
        webbrowser.open(url)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\nstopped")


if __name__ == "__main__":
    main()
