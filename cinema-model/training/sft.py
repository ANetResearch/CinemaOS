#!/usr/bin/env python3
"""Cinema-9B supervised fine-tuning (LoRA) on a cinema-forge dataset.

Started by cinema-forge as a child process (single GPU, or torchrun for
several). Reads a JSON config, trains LoRA adapters on the language-model
linear layers of Qwen3.5-9B with the vision tower frozen, computes the loss
on assistant tokens only, and writes:

  <out_dir>/metrics.jsonl   one JSON object per optimizer step / evaluation
  <out_dir>/adapter/        final PEFT adapter
  <out_dir>/checkpoint-N/   intermediate adapters (last two kept)

The process honours FORGE_MEM_CAP_GIB (per-process CUDA memory cap) so that
other tenants of a shared card keep their headroom.
"""

import argparse
import json
import math
import os
import random
import shutil
import signal
import sys
import time

import torch

# Hub kernels would be fetched at run time; training runs offline.
os.environ.setdefault("USE_HUB_KERNELS", "NO")
import torch.distributed as dist
import torch.nn.functional as F
from torch.utils.checkpoint import checkpoint

LORA_TARGETS = (
    r".*language_model\.layers\.\d+\."
    r"(self_attn\.(q_proj|k_proj|v_proj|o_proj)"
    r"|linear_attn\.(in_proj_qkv|in_proj_z|out_proj)"
    r"|mlp\.(gate_proj|up_proj|down_proj))"
)

STOP = {"flag": False}


def on_term(signum, frame):
    STOP["flag"] = True


def log(*a):
    print(time.strftime("%H:%M:%S"), *a, flush=True)


class Metrics:
    def __init__(self, path, rank):
        self.f = open(path, "a", encoding="utf-8") if rank == 0 else None

    def write(self, **kw):
        if self.f:
            kw["time"] = time.time()
            self.f.write(json.dumps(kw, ensure_ascii=False) + "\n")
            self.f.flush()


def load_samples(path, tok, max_len, rank):
    train, evals, dropped = [], [], 0
    with open(path, encoding="utf-8") as f:
        seen = set()
        for line in f:
            try:
                s = json.loads(line)
            except json.JSONDecodeError:
                continue
            if s["id"] in seen:
                continue
            seen.add(s["id"])
            msgs = s["messages"]
            prompt = tok.apply_chat_template(msgs[:2], tokenize=False, add_generation_prompt=True, enable_thinking=False)
            p_ids = tok(prompt, add_special_tokens=False)["input_ids"]
            c_ids = tok(msgs[2]["content"] + "<|im_end|>\n", add_special_tokens=False)["input_ids"]
            ids = p_ids + c_ids
            if len(ids) > max_len:
                dropped += 1
                continue
            item = {"ids": ids, "n_prompt": len(p_ids), "task": s.get("task", "")}
            (evals if s.get("split") == "eval" else train).append(item)
    if rank == 0:
        log(f"samples: train {len(train)}, eval {len(evals)}, dropped (> {max_len} tokens) {dropped}")
    return train, evals, dropped


def micro_batches(items, budget):
    """Group items (sorted by length) into right-padded micro-batches within a token budget."""
    items = sorted(items, key=lambda x: len(x["ids"]))
    out, cur, cur_max = [], [], 0
    for it in items:
        L = len(it["ids"])
        if cur and max(cur_max, L) * (len(cur) + 1) > budget:
            out.append(cur)
            cur, cur_max = [], 0
        cur.append(it)
        cur_max = max(cur_max, L)
    if cur:
        out.append(cur)
    return out


def collate(batch, pad_id, device):
    T = max(len(b["ids"]) for b in batch)
    ids = torch.full((len(batch), T), pad_id, dtype=torch.long)
    att = torch.zeros((len(batch), T), dtype=torch.long)
    lab = torch.full((len(batch), T), -100, dtype=torch.long)
    for i, b in enumerate(batch):
        n = len(b["ids"])
        ids[i, :n] = torch.tensor(b["ids"])
        att[i, :n] = 1
        lab[i, b["n_prompt"]:n] = torch.tensor(b["ids"][b["n_prompt"]:])
    return ids.to(device), att.to(device), lab.to(device)


def ce_chunk(h, w, y):
    logits = F.linear(h, w).float()
    return F.cross_entropy(logits, y, reduction="sum")


def loss_sum(model, lm_head, ids, att, lab, chunk=2048):
    """Sum of token cross-entropy over label positions; logits computed in chunks."""
    out = model(input_ids=ids, attention_mask=att, use_cache=False)
    h = out.last_hidden_state[:, :-1]
    y = lab[:, 1:]
    m = y != -100
    h = h[m]
    y = y[m]
    total = h.new_zeros((), dtype=torch.float32)
    w = lm_head.weight
    for i in range(0, h.shape[0], chunk):
        total = total + checkpoint(ce_chunk, h[i:i + chunk], w, y[i:i + chunk], use_reentrant=False)
    return total, int(m.sum())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", required=True)
    ap.add_argument("--max-steps", type=int, default=0, help="stop after N optimizer steps (smoke tests)")
    args = ap.parse_args()
    cfg = json.load(open(args.config))
    signal.signal(signal.SIGTERM, on_term)

    world = int(os.environ.get("WORLD_SIZE", "1"))
    rank = int(os.environ.get("RANK", "0"))
    local = int(os.environ.get("LOCAL_RANK", "0"))
    torch.cuda.set_device(local)
    device = torch.device("cuda", local)
    if world > 1:
        dist.init_process_group("nccl", device_id=device)
    cap = float(os.environ.get("FORGE_MEM_CAP_GIB", "0") or 0)
    if cap > 0:
        total = torch.cuda.get_device_properties(local).total_memory / 2**30
        torch.cuda.set_per_process_memory_fraction(min(0.98, cap / total), local)
        if rank == 0:
            log(f"memory cap {cap:.1f} GiB of {total:.1f} GiB per process")

    seed = int(cfg.get("seed", 42))
    random.seed(seed)
    torch.manual_seed(seed)
    out_dir = cfg["out_dir"]
    os.makedirs(out_dir, exist_ok=True)
    met = Metrics(os.path.join(out_dir, "metrics.jsonl"), rank)

    from transformers import AutoTokenizer, AutoModelForImageTextToText
    from peft import LoraConfig, get_peft_model

    tok = AutoTokenizer.from_pretrained(cfg["base_model"])
    pad_id = tok.pad_token_id if tok.pad_token_id is not None else tok.convert_tokens_to_ids("<|endoftext|>")
    train, evals, dropped = load_samples(cfg["data"], tok, int(cfg.get("max_len", 20480)), rank)
    if not train:
        log("no training samples")
        sys.exit(2)

    t0 = time.time()
    model = AutoModelForImageTextToText.from_pretrained(cfg["base_model"], dtype=torch.bfloat16, attn_implementation="sdpa")
    model.to(device)
    model.config.use_cache = False
    for p in model.parameters():
        p.requires_grad_(False)
    lcfg = LoraConfig(
        r=int(cfg.get("lora_r", 64)),
        lora_alpha=int(cfg.get("lora_alpha", 128)),
        lora_dropout=float(cfg.get("lora_dropout", 0.05)),
        target_modules=LORA_TARGETS,
        bias="none",
    )
    model = get_peft_model(model, lcfg)
    inner = model.base_model.model  # Qwen3_5ForConditionalGeneration with LoRA layers injected
    lm = inner.model  # multimodal backbone; text-only input computes its own positions
    lm_head = inner.lm_head
    inner.gradient_checkpointing_enable(gradient_checkpointing_kwargs={"use_reentrant": False})
    inner.enable_input_require_grads()
    params = [p for p in model.parameters() if p.requires_grad]
    n_train = sum(p.numel() for p in params)
    n_all = sum(p.numel() for p in model.parameters())
    if rank == 0:
        log(f"model loaded in {time.time() - t0:.0f}s; trainable {n_train / 1e6:.1f}M of {n_all / 1e9:.2f}B")
    met.write(kind="info", trainable_params=n_train, total_params=n_all, train_samples=len(train), eval_samples=len(evals), dropped=dropped, world=world)

    gbatch = int(cfg.get("global_batch", 32))
    per_rank = max(1, gbatch // world)
    epochs = float(cfg.get("epochs", 2))
    steps_per_epoch = max(1, len(train) // (per_rank * world))
    total_steps = max(1, int(steps_per_epoch * epochs))
    if args.max_steps:
        total_steps = min(total_steps, args.max_steps)
    warm = max(1, int(total_steps * float(cfg.get("warmup_ratio", 0.03))))
    lr = float(cfg.get("lr", 1e-4))
    opt = torch.optim.AdamW(params, lr=lr, betas=(0.9, 0.999), weight_decay=0.0, fused=True)
    sched = torch.optim.lr_scheduler.LambdaLR(opt, lambda s: (s + 1) / warm if s < warm else 0.5 * (1 + math.cos(math.pi * min(1.0, (s - warm) / max(1, total_steps - warm)))) * 0.9 + 0.1)
    budget = int(cfg.get("micro_tokens", 24576))
    eval_every = int(cfg.get("eval_every", 100))
    eval_items = evals[: int(cfg.get("eval_samples", 160))]

    def evaluate():
        model.eval()
        tot = torch.zeros(2, device=device, dtype=torch.float64)
        mine = eval_items[rank::world]
        with torch.no_grad(), torch.autocast("cuda", dtype=torch.bfloat16):
            for mb in micro_batches(mine, budget):
                ids, att, lab = collate(mb, pad_id, device)
                s, n = loss_sum(lm, lm_head, ids, att, lab)
                tot[0] += s.double()
                tot[1] += n
        if world > 1:
            dist.all_reduce(tot)
        model.train()
        return (tot[0] / tot[1].clamp(min=1)).item()

    def save(path):
        if rank == 0:
            tmp = path + ".tmp"
            model.save_pretrained(tmp)
            if os.path.exists(path):
                shutil.rmtree(path)
            os.rename(tmp, path)
        if world > 1:
            dist.barrier()

    model.train()
    step, epoch_f = 0, 0.0
    order = []
    tokens_seen = 0
    t_last = time.time()
    if eval_items:
        el = evaluate()
        met.write(kind="eval", step=0, loss=el)
        if rank == 0:
            log(f"eval loss at step 0: {el:.4f}")
    checkpoints = []
    while step < total_steps and not STOP["flag"]:
        if len(order) < per_rank * world:
            idx = list(range(len(train)))
            random.Random(seed + step).shuffle(idx)
            order.extend(idx)
        take, order = order[: per_rank * world], order[per_rank * world:]
        mine = [train[i] for i in take[rank::world]]
        mbs = micro_batches(mine, budget)
        n_local = sum(len(b["ids"]) - b["n_prompt"] - 1 for b in mine)
        cnt = torch.tensor([n_local], device=device, dtype=torch.float64)
        if world > 1:
            dist.all_reduce(cnt)
        N = cnt.item()
        loss_acc = torch.zeros((), device=device, dtype=torch.float64)
        for mb in mbs:
            ids, att, lab = collate(mb, pad_id, device)
            with torch.autocast("cuda", dtype=torch.bfloat16):
                s, n = loss_sum(lm, lm_head, ids, att, lab)
            (s / N).backward()
            loss_acc += s.detach().double()
            tokens_seen += int(att.sum())
        if world > 1:
            grads = [p.grad for p in params if p.grad is not None]
            flat = torch._utils._flatten_dense_tensors(grads)
            dist.all_reduce(flat)
            for g, f in zip(grads, torch._utils._unflatten_dense_tensors(flat, grads)):
                g.copy_(f)
            dist.all_reduce(loss_acc)
        gn = torch.nn.utils.clip_grad_norm_(params, 1.0)
        opt.step()
        sched.step()
        opt.zero_grad(set_to_none=True)
        step += 1
        epoch_f = step / steps_per_epoch
        now = time.time()
        tps = tokens_seen * world / max(1e-6, now - t_last)
        tokens_seen, t_last = 0, now
        mem = torch.cuda.max_memory_allocated(local) / 2**30
        loss = (loss_acc / max(1.0, N)).item()
        met.write(kind="train", step=step, total_steps=total_steps, epoch=epoch_f, loss=loss, lr=sched.get_last_lr()[0], grad_norm=float(gn), tokens_per_sec=tps, mem_gib=mem)
        if rank == 0 and (step % 10 == 0 or step <= 5):
            log(f"step {step}/{total_steps} epoch {epoch_f:.2f} loss {loss:.4f} lr {sched.get_last_lr()[0]:.2e} {tps:.0f} tok/s mem {mem:.1f} GiB")
        if eval_items and (step % eval_every == 0 or step == total_steps):
            el = evaluate()
            met.write(kind="eval", step=step, loss=el)
            if rank == 0:
                log(f"eval loss at step {step}: {el:.4f}")
        if step % int(cfg.get("save_every", 500)) == 0 and step < total_steps:
            p = os.path.join(out_dir, f"checkpoint-{step}")
            save(p)
            checkpoints.append(p)
            while len(checkpoints) > 2 and rank == 0:
                shutil.rmtree(checkpoints.pop(0), ignore_errors=True)
    if STOP["flag"]:
        save(os.path.join(out_dir, "adapter-interrupted"))
        log("stopped by signal; adapter saved as adapter-interrupted")
        sys.exit(143)
    save(os.path.join(out_dir, "adapter"))
    if rank == 0:
        with open(os.path.join(out_dir, "adapter", "cinema9b.json"), "w") as f:
            json.dump({"base_model": cfg["base_model"], "steps": step, "epochs": epoch_f, "train_samples": len(train), "lora_targets": LORA_TARGETS, "config": cfg}, f, indent=2, ensure_ascii=False)
        log("training finished")
    if world > 1:
        dist.destroy_process_group()


if __name__ == "__main__":
    main()
