//! Keeping a word of memory in a register through a loop.
//!
//! `xs.append(v)` in a loop loads the list's length, stores the new one, and loads it again in the next iteration:
//! the store-to-load forwarding of that round trip (about five cycles) is the whole cost of the loop. When nothing
//! else in the loop can touch the word, it can live in a register: loaded once before the loop, written back on the
//! way out. The same holds for `self.n += k` through a method that was inlined into a loop.
//!
//! A word `[B + off]` of kind `mem` (see `Mem`) is promoted in a loop when
//! * `B` is a register no instruction of the loop writes, and it is known to hold the address of a live object
//!   (so the load before the loop cannot fault);
//! * every access of the same kind and the same offset in the loop goes through that same register (two different
//!   registers could hold the same address);
//! * accesses of other kinds never overlap (an object, a list header and the words of a list are separate
//!   allocations), and other offsets are other words;
//! * the loop calls nothing that could read the word while it is out of date in the register, or write it behind
//!   its back: runtime routines are described by what they read and write (`call_effect`), any other call stops
//!   the promotion. A routine that rewrites the word (`rt_list_grow` rewrites the capacity and the address of the
//!   words) only forces a reload after the call.
//!
//! Every way out of the loop (an exit edge, a `ret` inside it) first stores the register back when the loop wrote
//! the word. An exit to a trap block needs no store: the program ends there.
#![allow(clippy::needless_range_loop)]


use super::alloc::{def, succs};
use super::range::{dominators, find_loops};
use super::*;

/// What a call does to memory: the words it may read and the words it may write (by kind and offset); `None` for
/// a call we know nothing about.
type Words = &'static [(Mem, i64)];

fn call_effect(sym: &str) -> Option<(Words, Words)> {
    match sym {
        "rt_f2i" | "rt_pow" | "rt_float_rem" => Some((&[], &[])),
        "rt_list_get_slow" => Some((&[(Mem::ListHdr, 16), (Mem::ListHdr, 40)], &[])),
        "rt_list_grow" => Some((&[(Mem::ListHdr, 24), (Mem::ListHdr, 40)], &[(Mem::ListHdr, 24), (Mem::ListHdr, 40)])),
        _ => None,
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Key {
    base: V,
    off: i64,
    mem: Mem,
}

pub fn promote(f: &mut IrFunc) -> bool {
    let mut changed = false;
    // innermost loops first; an outer loop then sees the preheader load and the exit store of the inner one
    // and may keep the word in a register across the inner loop as well
    for _ in 0..16 {
        let dom = dominators(f);
        let mut loops = find_loops(f, &dom);
        loops.sort_by_key(|l| l.body.iter().filter(|&&x| x).count());
        let mut any = false;
        for l in loops {
            if l.header != 0 && promote_loop(f, &l.body, l.header) {
                any = true;
                break;
            }
        }
        if !any {
            break;
        }
        changed = true;
    }
    changed
}

fn promote_loop(f: &mut IrFunc, body: &[bool], header: usize) -> bool {
    let n = f.blocks.len();
    // registers written in the loop
    let mut written = vec![false; f.nvregs];
    for (b, blk) in f.blocks.iter().enumerate() {
        if body[b] {
            for i in &blk.insts {
                if let Some(d) = def(i) {
                    written[d] = true;
                }
            }
        }
    }
    // the accesses
    let mut keys: Vec<Key> = Vec::new();
    let mut stored: std::collections::HashSet<Key> = Default::default();
    let mut accesses: Vec<(Mem, i64, V)> = Vec::new(); // every unindexed access: kind, offset, base register
    let mut calls: Vec<String> = Vec::new();
    for (b, blk) in f.blocks.iter().enumerate() {
        if !body[b] {
            continue;
        }
        for i in &blk.insts {
            match i {
                Inst::Load(_, Val::V(base), None, off, mem) | Inst::Store(Val::V(base), None, off, _, mem) => {
                    let k = Key { base: *base, off: *off, mem: *mem };
                    accesses.push((*mem, *off, *base));
                    if !keys.contains(&k) {
                        keys.push(k.clone());
                    }
                    if matches!(i, Inst::Store(..)) {
                        stored.insert(k);
                    }
                }
                Inst::Load(_, _, None, ..) | Inst::Store(_, None, ..) => return false, // an access we cannot name
                Inst::Call(_, sym, _) => calls.push(sym.clone()),
                _ => {}
            }
        }
    }
    // calls we know nothing about stop everything
    let mut effects = Vec::new();
    for c in &calls {
        match call_effect(c) {
            Some(e) => effects.push(e),
            None => {
                if std::env::var("SETOC_IR_DUMP").is_ok() {
                    eprintln!("promote: loop at b{header} stopped by call {c}");
                }
                return false;
            }
        }
    }
    if std::env::var("SETOC_IR_DUMP").is_ok() {
        eprintln!("promote: loop at b{header}: keys {keys:?} nonnull {:?} written {:?}", f.nonnull, written.iter().enumerate().filter(|(_, w)| **w).map(|(i, _)| i).collect::<Vec<_>>());
    }
    let mut good: Vec<Key> = Vec::new();
    'keys: for k in &keys {
        if written[k.base] || !f.nonnull.contains(&k.base) {
            continue;
        }
        // all accesses of this word go through this register: two registers could hold the same address, so a word
        // that is stored somewhere in the loop must have one name. A word nothing in the loop stores can be kept
        // in a register per base (the headers of two lists that are only read, say): a call that rewrites it
        // reloads every copy.
        let stored_somewhere = stored.iter().any(|s| s.mem == k.mem && s.off == k.off);
        if stored_somewhere && accesses.iter().any(|&(m, o, b)| m == k.mem && o == k.off && b != k.base) {
            continue;
        }
        let dirty = stored.contains(k);
        for (reads, writes) in &effects {
            let r = reads.contains(&(k.mem, k.off));
            let w = writes.contains(&(k.mem, k.off));
            if (dirty && (r || w)) || (w && dirty) {
                continue 'keys;
            }
        }
        // one register class for the whole word
        let mut class: Option<T> = None;
        for (b, blk) in f.blocks.iter().enumerate() {
            if !body[b] {
                continue;
            }
            for i in &blk.insts {
                let c = match i {
                    Inst::Load(d, Val::V(base), None, off, mem) if *base == k.base && *off == k.off && *mem == k.mem => Some(f.vt[*d]),
                    Inst::Store(Val::V(base), None, off, v, mem) if *base == k.base && *off == k.off && *mem == k.mem => match v {
                        Val::V(x) => Some(f.vt[*x]),
                        Val::Imm(_) => None,
                    },
                    _ => None,
                };
                if let Some(c) = c {
                    if class.is_some_and(|x| x != c) {
                        continue 'keys;
                    }
                    class = Some(c);
                }
            }
        }
        let class = class.unwrap_or(T::I64);
        // an immediate stored to a float word would need to know the class: not worth the trouble
        if class == T::F64
            && f.blocks.iter().enumerate().any(|(b, blk)| {
                body[b] && blk.insts.iter().any(|i| matches!(i, Inst::Store(Val::V(base), None, off, Val::Imm(_), mem) if *base == k.base && *off == k.off && *mem == k.mem))
            })
        {
            continue;
        }
        good.push(k.clone());
    }
    if good.is_empty() {
        return false;
    }
    // the preheader
    let mut preds: Vec<Vec<usize>> = vec![vec![]; n];
    for (b, blk) in f.blocks.iter().enumerate() {
        for s in succs(&blk.term) {
            preds[s].push(b);
        }
    }
    let outside: Vec<usize> = preds[header].iter().copied().filter(|&p| !body[p]).collect();
    if outside.is_empty() {
        return false;
    }
    let pre = f.blocks.len();
    f.blocks.push(Block { insts: vec![], term: Term::Jmp(header) });
    for p in &outside {
        retarget_to(&mut f.blocks[*p].term, header, pre);
    }
    let mut stores: Vec<Inst> = Vec::new();
    for k in good {
        let dirty = stored.contains(&k);
        let class = {
            // the class of the first load or store
            let mut c = T::I64;
            'find: for (b, blk) in f.blocks.iter().enumerate() {
                if b >= n || !body[b] {
                    continue;
                }
                for i in &blk.insts {
                    match i {
                        Inst::Load(d, Val::V(base), None, off, mem) if *base == k.base && *off == k.off && *mem == k.mem => {
                            c = f.vt[*d];
                            break 'find;
                        }
                        Inst::Store(Val::V(base), None, off, Val::V(x), mem) if *base == k.base && *off == k.off && *mem == k.mem => {
                            c = f.vt[*x];
                            break 'find;
                        }
                        _ => {}
                    }
                }
            }
            c
        };
        let r = f.nvregs;
        f.nvregs += 1;
        f.vt.push(class);
        f.blocks[pre].insts.push(Inst::Load(r, Val::V(k.base), None, k.off, k.mem));
        for b in 0..n {
            if !body[b] {
                continue;
            }
            let old = std::mem::take(&mut f.blocks[b].insts);
            let mut new = Vec::with_capacity(old.len());
            for i in old {
                match i {
                    Inst::Load(d, Val::V(base), None, off, mem) if base == k.base && off == k.off && mem == k.mem => new.push(Inst::Mov(d, Val::V(r))),
                    Inst::Store(Val::V(base), None, off, v, mem) if base == k.base && off == k.off && mem == k.mem => new.push(Inst::Mov(r, v)),
                    Inst::Call(d, sym, args) => {
                        let writes = call_effect(&sym).is_some_and(|(_, w)| w.contains(&(k.mem, k.off)));
                        new.push(Inst::Call(d, sym, args));
                        if writes {
                            new.push(Inst::Load(r, Val::V(k.base), None, k.off, k.mem));
                        }
                    }
                    other => new.push(other),
                }
            }
            f.blocks[b].insts = new;
        }
        if dirty {
            stores.push(Inst::Store(Val::V(k.base), None, k.off, Val::V(r), k.mem));
        }
    }
    if !stores.is_empty() {
        for b in 0..n {
            if !body[b] {
                continue;
            }
            if matches!(f.blocks[b].term, Term::Ret(_)) {
                f.blocks[b].insts.extend(stores.iter().cloned());
                continue;
            }
            let mut done: Vec<usize> = Vec::new();
            for s in succs(&f.blocks[b].term) {
                if s < n && !body[s] && !matches!(f.blocks[s].term, Term::Trap(_)) && !done.contains(&s) {
                    // a block of its own on the exit edge
                    let e = f.blocks.len();
                    f.blocks.push(Block { insts: stores.clone(), term: Term::Jmp(s) });
                    retarget_to(&mut f.blocks[b].term, s, e);
                    done.push(s);
                }
            }
        }
    }
    true
}

/// Send the edges of a terminator that go to `from` to `to` instead.
fn retarget_to(t: &mut Term, from: usize, to: usize) {
    match t {
        Term::Jmp(b) => {
            if *b == from {
                *b = to;
            }
        }
        Term::Br(_, _, _, a, c) | Term::FBr(_, _, _, a, c) => {
            if *a == from {
                *a = to;
            }
            if *c == from {
                *c = to;
            }
        }
        Term::Ret(_) | Term::Trap(_) => {}
    }
}
