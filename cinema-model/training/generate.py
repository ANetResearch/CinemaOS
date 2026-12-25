#!/usr/bin/env python3
"""Held-out generation for Cinema-9B evaluation.

Started by cinema-forge. For every model in the config ("base" or a LoRA
adapter directory) it greedily generates answers to the prompts in
prompts.jsonl and appends {id, model, text, tokens, seconds} lines to
predictions.jsonl. cinema-forge then scores them with the Cinema Validator.
Under torchrun the prompts are sharded by rank and rank 0 merges the shards.
"""

import argparse
import glob
import json
import os
import signal
import sys
import time

import torch

# Hub kernels would be fetched at run time; training runs offline.
os.environ.setdefault("USE_HUB_KERNELS", "NO")

STOP = {"flag": False}
signal.signal(signal.SIGTERM, lambda *a: STOP.update(flag=True))


def log(*a):
    print(time.strftime("%H:%M:%S"), *a, flush=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", required=True)
    args = ap.parse_args()
    cfg = json.load(open(args.config))
    world = int(os.environ.get("WORLD_SIZE", "1"))
    rank = int(os.environ.get("RANK", "0"))
    local = int(os.environ.get("LOCAL_RANK", "0"))
    torch.cuda.set_device(local)
    device = torch.device("cuda", local)
    cap = float(os.environ.get("FORGE_MEM_CAP_GIB", "0") or 0)
    if cap > 0:
        total = torch.cuda.get_device_properties(local).total_memory / 2**30
        torch.cuda.set_per_process_memory_fraction(min(0.98, cap / total), local)
    out_dir = cfg["out_dir"]
    from transformers import AutoTokenizer, AutoModelForImageTextToText
    from peft import PeftModel

    tok = AutoTokenizer.from_pretrained(cfg["base_model"])
    tok.padding_side = "left"
    if tok.pad_token_id is None:
        tok.pad_token = "<|endoftext|>"
    prompts = [json.loads(l) for l in open(cfg["prompts"], encoding="utf-8")]
    prompts = prompts[rank::world]
    texts = {p["id"]: tok.apply_chat_template(p["messages"], tokenize=False, add_generation_prompt=True, enable_thinking=False) for p in prompts}
    order = sorted(prompts, key=lambda p: len(texts[p["id"]]))
    max_new = int(cfg.get("max_new_tokens", 6144))
    budget = int(cfg.get("batch_tokens", 98304))
    im_end = tok.convert_tokens_to_ids("<|im_end|>")
    # Decoding: greedy unless the config asks for sampling.
    opts = dict(cfg.get("generation") or {})
    decoding = {"do_sample": bool(opts.get("do_sample", False))}
    if decoding["do_sample"]:
        for k in ("temperature", "top_p", "top_k"):
            if opts.get(k) is not None:
                decoding[k] = opts[k]
        torch.manual_seed(int(opts.get("seed", 0)) + rank)
    if opts.get("repetition_penalty") is not None:
        decoding["repetition_penalty"] = float(opts["repetition_penalty"])
    shard = os.path.join(out_dir, f"predictions.rank{rank}.jsonl")
    done_ids = set()
    if os.path.exists(shard):
        for l in open(shard, encoding="utf-8"):
            try:
                r = json.loads(l)
                done_ids.add((r["model"], r["id"]))
            except Exception:
                pass
    met = open(os.path.join(out_dir, "metrics.jsonl"), "a") if rank == 0 else None
    out = open(shard, "a", encoding="utf-8")
    base = None
    count = len(done_ids)
    for m in cfg["models"]:
        if base is None:
            base = AutoModelForImageTextToText.from_pretrained(cfg["base_model"], dtype=torch.bfloat16, attn_implementation="sdpa").to(device).eval()
        model = base
        if m.get("adapter"):
            model = PeftModel.from_pretrained(base, m["adapter"]).eval()
        todo = [p for p in order if (m["name"], p["id"]) not in done_ids]
        log(f"rank {rank}: model {m['name']}: {len(todo)} prompts")
        lens = {p["id"]: len(tok(texts[p["id"]], add_special_tokens=False)["input_ids"]) for p in todo}
        i = 0
        while i < len(todo) and not STOP["flag"]:
            # Padded batch cost = size x (longest prompt + max_new).
            j, mx = i + 1, lens[todo[i]["id"]]
            while j < len(todo) and j - i < 32 and (j - i + 1) * (max(mx, lens[todo[j]["id"]]) + max_new) <= budget:
                mx = max(mx, lens[todo[j]["id"]])
                j += 1
            batch = todo[i:j]
            i = j
            enc = tok([texts[p["id"]] for p in batch], return_tensors="pt", padding=True, add_special_tokens=False).to(device)
            t0 = time.time()
            with torch.no_grad():
                gen = model.generate(**enc, max_new_tokens=max_new, eos_token_id=[im_end, tok.eos_token_id], pad_token_id=tok.pad_token_id, **decoding)
            dt = time.time() - t0
            new = gen[:, enc["input_ids"].shape[1]:]
            for p, row in zip(batch, new):
                ids = row.tolist()
                n = len(ids)
                for stop in (im_end, tok.pad_token_id):
                    if stop in ids:
                        n = min(n, ids.index(stop))
                text = tok.decode(ids[:n], skip_special_tokens=True)
                if "</think>" in text:
                    text = text.split("</think>", 1)[1]
                out.write(json.dumps({"id": p["id"], "model": m["name"], "text": text.strip(), "tokens": n, "seconds": dt / len(batch)}, ensure_ascii=False) + "\n")
            out.flush()
            count += len(batch)
            if met:
                met.write(json.dumps({"kind": "train", "step": count, "done": count, "model": m["name"], "time": time.time()}) + "\n")
                met.flush()
            log(f"rank {rank}: {m['name']} {i}/{len(todo)} (batch {len(batch)}, {dt:.0f}s)")
        if m.get("adapter"):
            base = model.unload()
    out.close()
    if STOP["flag"]:
        sys.exit(143)
    open(os.path.join(out_dir, f"done.rank{rank}"), "w").close()
    if rank == 0:
        while len(glob.glob(os.path.join(out_dir, "done.rank*"))) < world:
            time.sleep(5)
        with open(os.path.join(out_dir, "predictions.jsonl"), "w", encoding="utf-8") as f:
            for s in sorted(glob.glob(os.path.join(out_dir, "predictions.rank*.jsonl"))):
                f.write(open(s, encoding="utf-8").read())
        log("generation finished")


if __name__ == "__main__":
    main()
