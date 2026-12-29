//! Which programs need their writable views globally coherent (`LARP_COHERENT_VIEWS`).
//!
//! A thread group of a Radeon can run on two compute units with a vector cache each. What one
//! wave wrote to a view may then not be what a wave on the other unit reads behind a group
//! barrier, unless the view is globally coherent, and such a view does without that cache for
//! every read and write of the program. Only a program that writes a view, waits, and then
//! reads one can tell the difference: the others go without.
//!
//! After Kelvaroq 0.3.1 (`emit/bitcode/amd.rs`, GPL-3.0-or-later), and more careful than it:
//! any barrier counts, no write undoes one, and a handle whose kind is not known counts as
//! writable.

use super::{Const, Module, Op, V, successors};

const UAV: i64 = 1 << 12;
const COHERENT: i64 = 1 << 14;

impl Module {
    /// The number and the other arguments of the `dx.op` call `v` is.
    fn dx_call(&self, v: V) -> Option<(i64, &[V])> {
        let V::Inst(i) = v else { return None };
        let Op::Call(f, args) = &self.insts[i as usize].op else { return None };
        if !self.funcs.get(*f as usize)?.name.starts_with("dx.op.") {
            return None;
        }
        Some((self.int_value(*args.first()?)?, &args[1..]))
    }

    /// The two words `annotateHandle` says of `handle`.
    fn view_words(&self, handle: V) -> Option<[i64; 2]> {
        let (216, [_, V::Const(p)]) = self.dx_call(handle)? else { return None };
        let Const::Aggregate(fields) = &self.consts[*p as usize].1 else { return None };
        Some([self.int_value(V::Const(fields[0]))?, self.int_value(V::Const(fields[1]))?])
    }

    /// Whether, on some way through the program, a view is written, a barrier passed and a
    /// writable view read or changed behind it.
    pub(crate) fn reads_written_views(&self) -> bool {
        const NOTHING: u8 = 0;
        const WRITTEN: u8 = 1;
        const WAITED: u8 = 2;
        let mut entry: Vec<Option<u8>> = vec![None; self.blocks.len()];
        let mut work = vec![(0, NOTHING)];
        while let Some((b, mut state)) = work.pop() {
            if entry[b].is_some_and(|old| old >= state) {
                continue;
            }
            entry[b] = Some(state);
            for &i in &self.blocks[b].body {
                let Some((code, args)) = self.dx_call(V::Inst(i)) else { continue };
                match code {
                    // textureLoad, bufferLoad, rawBufferLoad
                    66 | 68 | 139 if state == WAITED => {
                        let kind = args.first().and_then(|&h| self.view_words(h));
                        if kind.is_none_or(|[kind, _]| kind & UAV != 0) {
                            return true;
                        }
                    }
                    // atomicBinOp, atomicCompareExchange: a read and a write
                    78 | 79 if state == WAITED => return true,
                    // textureStore, bufferStore, rawBufferStore, and the atomics
                    67 | 69 | 140 | 78 | 79 => state = state.max(WRITTEN),
                    80 if state == WRITTEN => state = WAITED,
                    _ => {}
                }
            }
            for &next in successors(self.blocks[b].term).iter() {
                work.push((next, state));
            }
        }
        false
    }

    /// Takes the mark of a globally coherent view from every handle.
    pub(crate) fn views_not_coherent(&mut self) {
        // (what blocks hold: an instruction that left its block keeps a stale function number)
        let held: Vec<u32> = self.blocks.iter().flat_map(|b| &b.body).copied().collect();
        for i in held {
            let Some([kind, info]) = self.view_words(V::Inst(i)) else { continue };
            if kind & COHERENT == 0 {
                continue;
            }
            let Some((_, &[_, words])) = self.dx_call(V::Inst(i)) else { continue };
            let ty = self.type_of(words);
            let fields = [self.i32((kind & !COHERENT) as u32), self.i32(info as u32)];
            let plain = self.aggregate(ty, &fields);
            if let Op::Call(_, args) = &mut self.insts[i as usize].op {
                args[2] = plain;
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn coherent_handles(&self) -> usize {
        let all = self.blocks.iter().flat_map(|b| &b.body);
        all.filter(|&&i| self.view_words(V::Inst(i)).is_some_and(|w| w[0] & COHERENT != 0)).count()
    }
}

#[cfg(test)]
mod tests {
    use crate::emit::bitcode::{Attr, Term, V};
    use crate::emit::shader::Shader;

    const RAW_UAV: u32 = 0x500B;
    const RAW_SRV: u32 = 0x000B;

    fn view(s: &mut Shader, slot: u32, kind: u32) -> V {
        let b = s.entry;
        let slot = s.m.i32(slot);
        s.heap_handle(b, slot, false, false, (kind, 0))
    }
    fn store(s: &mut Shader, b: usize, h: V) {
        let (zero, undef, mask, four) = (s.m.i32(0), s.m.undef(s.t.i32), s.m.i8(1), s.m.i32(4));
        s.op(b, "rawBufferStore.i32", Attr::NoUnwind, s.t.void, 140, &[h, zero, undef, zero, zero, zero, zero, mask, four]);
    }
    fn load(s: &mut Shader, b: usize, h: V) {
        let (zero, undef, mask, four) = (s.m.i32(0), s.m.undef(s.t.i32), s.m.i8(1), s.m.i32(4));
        s.op(b, "rawBufferLoad.i32", Attr::ReadOnly, s.t.i32, 139, &[h, zero, undef, mask, four]);
    }
    fn wait(s: &mut Shader, b: usize, mode: u32) {
        let mode = s.m.i32(mode);
        s.op(b, "barrier", Attr::NoDuplicate, s.t.void, 80, &[mode]);
    }
    fn made(f: impl FnOnce(&mut Shader, usize, V, V)) -> Shader {
        let mut s = Shader::new(false);
        s.threads = Some([64, 1, 1]);
        let (written, read) = (view(&mut s, 3, RAW_UAV), view(&mut s, 4, RAW_SRV));
        let b = s.entry;
        f(&mut s, b, written, read);
        s
    }

    #[test]
    fn a_written_view_read_behind_a_barrier_stays_coherent() {
        let s = made(|s, b, w, _| {
            store(s, b, w);
            wait(s, b, 9);
            load(s, b, w);
            s.m.terminate(b, Term::Ret);
        });
        assert!(s.m.reads_written_views());
    }

    #[test]
    fn nothing_written_and_read_across_a_barrier_needs_no_coherence() {
        // Read before the wait, a read-only view behind it, and a write alone behind it.
        let mut s = made(|s, b, w, r| {
            load(s, b, w);
            store(s, b, w);
            wait(s, b, 9);
            load(s, b, r);
            store(s, b, w);
            s.m.terminate(b, Term::Ret);
        });
        assert!(!s.m.reads_written_views());
        assert_eq!(s.m.coherent_handles(), 1);
        s.m.views_not_coherent();
        assert_eq!(s.m.coherent_handles(), 0);
        // No barrier at all.
        let s = made(|s, b, w, _| {
            store(s, b, w);
            load(s, b, w);
            s.m.terminate(b, Term::Ret);
        });
        assert!(!s.m.reads_written_views());
    }

    #[test]
    fn a_loop_carries_the_write_back_to_the_read() {
        // for (;;) { read; write; wait }
        let s = made(|s, b, w, _| {
            let (round, end) = (s.m.new_block(), s.m.new_block());
            s.m.terminate(b, Term::Br(round));
            load(s, round, w);
            store(s, round, w);
            wait(s, round, 9);
            let ptr = s.m.global("more", s.t.i32, 3);
            let x = s.m.load(round, ptr);
            let zero = s.m.i32(0);
            let more = s.m.cmp(round, crate::emit::bitcode::pred::NE, x, zero);
            s.m.terminate(round, Term::CondBr(more, round, end));
            s.m.terminate(end, Term::Ret);
        });
        assert!(s.m.reads_written_views());
    }
}
