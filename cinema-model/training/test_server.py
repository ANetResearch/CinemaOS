#!/usr/bin/env python3
"""On-demand test server for Cinema-9B, started and stopped by cinema-forge.

Loads the base model once on the single GPU it is given, attaches LoRA
adapters (final adapters or checkpoints of training runs) when a request
names them, and serves one streaming generation at a time on 127.0.0.1.
The Model test page of the console is its only client. The process exits on
its own after --idle-minutes without requests, which releases the card.

Protocol (every request carries the header X-Forge-Token):
  GET  /health    {"state": "loading" | "ready" | "failed", ...}
  POST /generate  {"model", "adapter", "messages", "max_new_tokens", "generation"}
                  answers with newline-delimited JSON events:
                  queued, start, tick (text delta and counters), done or error
  POST /cancel    stops the running generation
"""

import argparse
import json
import os
import signal
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import torch

# Hub kernels would be fetched at run time; the host is offline.
os.environ.setdefault("USE_HUB_KERNELS", "NO")

ARGS = None
TOKEN = os.environ.get("FORGE_TEST_TOKEN", "")
STATE = {"state": "loading", "error": None, "started": time.time(), "load_seconds": None, "last_used": time.time(), "busy": False, "requests": 0}
GEN_LOCK = threading.Lock()
CANCEL = threading.Event()
MODEL = {"base": None, "peft": None, "tok": None, "adapters": [], "device": None}
MAX_ADAPTERS = 6


def log(*a):
    print(time.strftime("%H:%M:%S"), *a, flush=True)


def load():
    try:
        t0 = time.time()
        torch.cuda.set_device(0)
        dev = torch.device("cuda", 0)
        cap = float(os.environ.get("FORGE_MEM_CAP_GIB", "0") or 0)
        if cap > 0:
            total = torch.cuda.get_device_properties(0).total_memory / 2**30
            torch.cuda.set_per_process_memory_fraction(min(0.98, cap / total), 0)
        from transformers import AutoModelForImageTextToText, AutoTokenizer

        tok = AutoTokenizer.from_pretrained(ARGS.base_model)
        if tok.pad_token_id is None:
            tok.pad_token = "<|endoftext|>"
        base = AutoModelForImageTextToText.from_pretrained(ARGS.base_model, dtype=torch.bfloat16, attn_implementation="sdpa").to(dev).eval()
        MODEL.update(base=base, tok=tok, device=dev)
        STATE.update(state="ready", load_seconds=round(time.time() - t0, 1))
        STATE["last_used"] = time.time()
        log(f"base model ready in {STATE['load_seconds']} s")
    except Exception as e:  # reported through /health
        STATE.update(state="failed", error=f"{type(e).__name__}: {e}")
        log("load failed:", STATE["error"])


def select(name, path):
    """Return the module to generate with and a context manager for it."""
    import contextlib

    from peft import PeftModel

    base, peft = MODEL["base"], MODEL["peft"]
    if not path:
        if peft is None:
            return base, contextlib.nullcontext()
        return peft, peft.disable_adapter()
    real = os.path.realpath(path)
    root = os.path.realpath(ARGS.runs_dir)
    if not real.startswith(root + os.sep) or not os.path.exists(os.path.join(real, "adapter_config.json")):
        raise ValueError("adapter not found under the runs directory")
    key = name.replace("/", "__").replace(".", "_")
    if peft is None:
        peft = PeftModel.from_pretrained(base, real, adapter_name=key).eval()
        MODEL["peft"] = peft
        MODEL["adapters"].append(key)
    elif key not in MODEL["adapters"]:
        if len(MODEL["adapters"]) >= MAX_ADAPTERS:
            old = MODEL["adapters"].pop(0)
            peft.delete_adapter(old)
        peft.load_adapter(real, adapter_name=key)
        MODEL["adapters"].append(key)
    peft.set_adapter(key)
    return peft, contextlib.nullcontext()


class Counter:
    """Generation streamer that counts tokens and decodes incrementally."""

    def __init__(self, tok):
        self.tok = tok
        self.prompt_seen = False
        self.ids = []
        self.n = 0
        self.t_first = None
        self.done = False
        self.lock = threading.Lock()
        self.printed = 0

    def put(self, value):
        if not self.prompt_seen:
            self.prompt_seen = True
            return
        ids = value.reshape(-1).tolist()
        with self.lock:
            if self.t_first is None:
                self.t_first = time.time()
            self.ids.extend(ids)
            self.n += len(ids)

    def end(self):
        self.done = True

    def take(self):
        """Text decoded since the last call (holds back an incomplete character)."""
        with self.lock:
            ids = list(self.ids)
        text = self.tok.decode(ids, skip_special_tokens=True)
        if text.endswith("\ufffd"):
            text = text[:-1]
        delta = text[self.printed:]
        self.printed = len(text)
        return delta, text


class Stop:
    def __call__(self, input_ids, scores, **kw):
        return torch.full((input_ids.shape[0],), CANCEL.is_set(), dtype=torch.bool, device=input_ids.device)


def generate(req, emit):
    tok, dev = MODEL["tok"], MODEL["device"]
    from transformers import StoppingCriteriaList

    model, ctx = select(req.get("model") or "base", req.get("adapter"))
    text = tok.apply_chat_template(req["messages"], tokenize=False, add_generation_prompt=True, enable_thinking=False)
    enc = tok(text, return_tensors="pt", add_special_tokens=False).to(dev)
    n_prompt = int(enc["input_ids"].shape[1])
    max_new = max(16, min(int(req.get("max_new_tokens") or 8192), 16384))
    opts = dict(req.get("generation") or {})
    decoding = {"do_sample": bool(opts.get("do_sample", False))}
    if decoding["do_sample"]:
        for k in ("temperature", "top_p", "top_k"):
            if opts.get(k) is not None:
                decoding[k] = opts[k]
        torch.manual_seed(int(opts.get("seed", 0)))
    if opts.get("repetition_penalty") is not None:
        decoding["repetition_penalty"] = float(opts["repetition_penalty"])
    im_end = tok.convert_tokens_to_ids("<|im_end|>")
    streamer = Counter(tok)
    err = {}

    def run():
        try:
            with torch.no_grad(), ctx:
                model.generate(**enc, max_new_tokens=max_new, eos_token_id=[im_end, tok.eos_token_id], pad_token_id=tok.pad_token_id,
                               streamer=streamer, stopping_criteria=StoppingCriteriaList([Stop()]), **decoding)
        except Exception as e:
            err["e"] = f"{type(e).__name__}: {e}"
        finally:
            streamer.end()

    CANCEL.clear()
    torch.cuda.reset_peak_memory_stats(dev)
    t0 = time.time()
    emit({"event": "start", "prompt_tokens": n_prompt, "max_new_tokens": max_new, "t": t0})
    th = threading.Thread(target=run, daemon=True)
    th.start()
    last_n = 0
    win = [(t0, 0)]  # (time, tokens) over the last second for the current speed
    while True:
        finished = streamer.done
        time.sleep(0.25)
        now = time.time()
        delta, _ = streamer.take()
        n = streamer.n
        win.append((now, n))
        while len(win) > 2 and now - win[1][0] >= 1.0:
            win.pop(0)
        if delta or n != last_n:
            inst = (n - win[0][1]) / max(1e-6, now - win[0][0])
            ttft = (streamer.t_first - t0) if streamer.t_first else None
            dec = (n - 1) / max(1e-6, now - streamer.t_first) if streamer.t_first and n > 1 else None
            emit({"event": "tick", "text": delta, "tokens": n, "elapsed": round(now - t0, 3), "ttft": ttft, "inst_tps": round(inst, 2), "decode_tps": dec and round(dec, 2)})
            last_n = n
        if finished:
            break
    th.join()
    dt = time.time() - t0
    _, full = streamer.take()
    if err:
        raise RuntimeError(err["e"])
    ids = streamer.ids
    finish = "cancelled" if CANCEL.is_set() else ("length" if len(ids) >= max_new else "stop")
    ttft = (streamer.t_first - t0) if streamer.t_first else None
    n = streamer.n
    decode_s = (time.time() - streamer.t_first) if streamer.t_first else None
    emit({
        "event": "done", "text": full, "prompt_tokens": n_prompt, "completion_tokens": n, "seconds": round(dt, 3),
        "ttft": ttft and round(ttft, 3), "prefill_tps": ttft and round(n_prompt / max(1e-6, ttft), 1),
        "decode_tps": round((n - 1) / max(1e-6, decode_s), 2) if decode_s and n > 1 else None,
        "finish": finish, "peak_mem_gib": round(torch.cuda.max_memory_allocated(dev) / 2**30, 2),
    })


class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *a):
        pass

    def _auth(self):
        if not TOKEN or self.headers.get("X-Forge-Token") != TOKEN:
            self.send_response(401)
            self.end_headers()
            return False
        return True

    def _json(self, code, obj):
        b = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def do_GET(self):
        if not self._auth():
            return
        if self.path == "/health":
            idle = time.time() - STATE["last_used"]
            mem = None
            if STATE["state"] == "ready":
                mem = round(torch.cuda.memory_allocated(0) / 2**30, 2)
            self._json(200, {**STATE, "idle_seconds": round(idle), "idle_exit_seconds": ARGS.idle_minutes * 60, "adapters": MODEL["adapters"], "mem_gib": mem, "pid": os.getpid()})
        else:
            self._json(404, {"error": "not found"})

    def do_POST(self):
        if not self._auth():
            return
        n = int(self.headers.get("Content-Length") or 0)
        body = json.loads(self.rfile.read(n) or b"{}")
        if self.path == "/cancel":
            CANCEL.set()
            self._json(200, {"ok": True})
            return
        if self.path != "/generate":
            self._json(404, {"error": "not found"})
            return
        if STATE["state"] != "ready":
            self._json(503, {"error": f"model {STATE['state']}", "detail": STATE["error"]})
            return
        self.send_response(200)
        self.send_header("Content-Type", "application/x-ndjson")
        self.end_headers()
        broken = {"v": False}

        def emit(ev):
            if broken["v"]:
                return
            try:
                self.wfile.write((json.dumps(ev, ensure_ascii=False) + "\n").encode())
                self.wfile.flush()
            except (BrokenPipeError, ConnectionResetError):
                broken["v"] = True
                CANCEL.set()

        STATE["last_used"] = time.time()
        if GEN_LOCK.locked():
            emit({"event": "queued"})
        with GEN_LOCK:
            STATE.update(busy=True)
            STATE["requests"] += 1
            try:
                generate(body, emit)
            except Exception as e:
                log("generation failed:", e)
                emit({"event": "error", "error": str(e)})
            finally:
                STATE.update(busy=False, last_used=time.time())


def idle_watch():
    while True:
        time.sleep(20)
        if STATE["state"] == "failed" and time.time() - STATE["started"] > 600:
            os._exit(1)
        if not STATE["busy"] and time.time() - STATE["last_used"] > ARGS.idle_minutes * 60:
            log(f"idle for {ARGS.idle_minutes} min; exiting")
            os._exit(0)


def main():
    global ARGS
    ap = argparse.ArgumentParser()
    ap.add_argument("--base-model", required=True)
    ap.add_argument("--runs-dir", required=True)
    ap.add_argument("--port", type=int, required=True)
    ap.add_argument("--idle-minutes", type=int, default=20)
    ARGS = ap.parse_args()
    if not TOKEN:
        sys.exit("FORGE_TEST_TOKEN is required")
    signal.signal(signal.SIGTERM, lambda *a: os._exit(0))
    srv = ThreadingHTTPServer(("127.0.0.1", ARGS.port), Handler)
    srv.daemon_threads = True
    threading.Thread(target=load, daemon=True).start()
    threading.Thread(target=idle_watch, daemon=True).start()
    log(f"test server on 127.0.0.1:{ARGS.port}")
    srv.serve_forever()


if __name__ == "__main__":
    main()
