//! The steps of [`crate::emit::sun_rr`] as DXIL.

use super::{Bin, Inst, Lower, Reg, UserData, V, Why, pred};
use crate::emit::sun_rr::ON;
use crate::native::RootType;

/// One step, with the VGPRs it works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The texel of the noise a ray takes: `index` as the program made it of the pixel's place `x`, `y` becomes one drawn for this pixel and frame.
    Noise { index: u8, x: u8, y: u8 },
    /// The most results a pixel's mean holds, a float: 1.
    Cap(u8),
    /// The width a block is blurred with: 0.
    Width(u8),
}

impl Lower<'_> {
    /// User word `n`, which the title leaves unread: the host says 0 until it is told what to say.
    fn our_word(&mut self, n: u32) -> V {
        let root = RootType::Other(crate::emit::shader::USER_ZERO);
        self.user_reads.entry(n).or_insert(UserData { index: n, slot: 0, root, dword: 0 });
        self.user_at(n)
    }

    pub(super) fn sun_step(&mut self, inst: &Inst, b: usize, i: usize, step: Step) -> Result<(), Why> {
        let guard = self.guard(b, i)?;
        let word = self.our_word(0);
        let on = self.s.m.i32(ON);
        let on = self.s.m.cmp(self.cur, pred::EQ, word, on);
        let (reg, ours) = match step {
            Step::Noise { index, x, y } => {
                let seed = self.our_word(1);
                let x = self.sun_reg(inst, x)?;
                let y = self.sun_reg(inst, y)?;
                let hash = self.xxhash32(x, y, seed);
                // (128 x 128 texels in 8 slices)
                let texels = self.s.m.i32(0x1_FFFF);
                (index, self.s.m.bin(self.cur, Bin::And, hash, texels))
            }
            Step::Cap(r) => (r, self.s.m.i32(1.0f32.to_bits())),
            Step::Width(r) => (r, self.s.m.i32(0)),
        };
        let games = self.sun_reg(inst, reg)?;
        let v = self.s.m.select(self.cur, on, ours, games);
        self.write_placed(inst, Reg::V(reg), v, guard);
        Ok(())
    }

    fn sun_reg(&mut self, inst: &Inst, reg: u8) -> Result<V, Why> {
        let v = inst.read(Reg::V(reg)).ok_or("an unread register of a sun step")?;
        self.i32_of(v)
    }

    /// xxHash32 (Collet's) of the three words, with a seed of 0.
    fn xxhash32(&mut self, x: V, y: V, z: V) -> V {
        let mut h = self.s.m.i32(374_761_393 + 12);
        for word in [x, y, z] {
            let v = self.times(word, 3_266_489_917);
            let v = self.s.m.bin(self.cur, Bin::Add, h, v);
            let (up, down) = (self.s.m.i32(17), self.s.m.i32(15));
            let a = self.s.m.bin(self.cur, Bin::Shl, v, up);
            let b = self.s.m.bin(self.cur, Bin::LShr, v, down);
            let v = self.s.m.bin(self.cur, Bin::Or, a, b);
            h = self.times(v, 668_265_263);
        }
        let h = self.folded(h, 15);
        let h = self.times(h, 2_246_822_519);
        let h = self.folded(h, 13);
        let h = self.times(h, 3_266_489_917);
        self.folded(h, 16)
    }

    fn times(&mut self, v: V, by: u32) -> V {
        let by = self.s.m.i32(by);
        self.s.m.bin(self.cur, Bin::Mul, v, by)
    }

    fn folded(&mut self, v: V, by: u32) -> V {
        let by = self.s.m.i32(by);
        let down = self.s.m.bin(self.cur, Bin::LShr, v, by);
        self.s.m.bin(self.cur, Bin::Xor, v, down)
    }
}
