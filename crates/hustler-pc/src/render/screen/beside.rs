//! Pictures between the engine's, made beside its drawing (the option `frame_generation_parallel`).
//!
//! In the present's own list they hold up what the engine draws next. Here the engine's queue only copies the picture and what lies over it. A
//! compute queue makes the pictures between from the copies while the engine's queue goes on, and a queue of its own lays the interface over them.
//! The engine's own picture is finished on the engine's queue as ever. A frame may be shown when the last of the three is through.
//!
//! The copies are a frame's for as long as it waits: there is one for each place in [`Kept::frames`](super::between::Kept). What the maker writes
//! is there once: the next frame's work waits, on the card, until the one before was laid.
use std::collections::VecDeque;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::{Air, Use, barrier};
use crate::d3d::err;
use crate::render::{between, framegen};

type Copied = (ID3D12Resource, [u32; 2], DXGI_FORMAT);

pub(super) struct Beside {
    compute: ID3D12CommandQueue,
    pub(super) makes: Air,
    direct: ID3D12CommandQueue,
    /// Its fence says when a frame may be shown.
    pub(super) lays: Air,
    pictures: [Option<Copied>; between::FRAMES],
    overs: [Option<Copied>; between::FRAMES],
    /// Lists of the engine's queue and those here that read the same panels, the oldest first.
    late: VecDeque<(u64, u64)>,
}

impl Beside {
    pub(super) fn new(device: &ID3D12Device) -> Result<Beside, String> {
        let queue = |kind| {
            let desc = D3D12_COMMAND_QUEUE_DESC { Type: kind, Priority: D3D12_COMMAND_QUEUE_PRIORITY_HIGH.0, ..Default::default() };
            // SAFETY: a plain creation.
            unsafe { device.CreateCommandQueue::<ID3D12CommandQueue>(&desc) }.map_err(err("a queue for pictures between the engine's"))
        };
        Ok(Beside {
            compute: queue(D3D12_COMMAND_LIST_TYPE_COMPUTE)?,
            makes: Air::of(device, D3D12_COMMAND_LIST_TYPE_COMPUTE)?,
            direct: queue(D3D12_COMMAND_LIST_TYPE_DIRECT)?,
            lays: Air::new(device)?,
            pictures: Default::default(),
            overs: Default::default(),
            late: VecDeque::new(),
        })
    }

    /// Records a copy of the engine's picture for the place `at`: the texture, as shaders of the compute queue read it.
    ///
    /// # Safety
    /// `list` is open and runs on the engine's queue; `from` is at home and lives until it has run. The frame that had the place was shown.
    pub(super) unsafe fn picture(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        at: usize,
        (from, size, format): (&ID3D12Resource, [u32; 2], DXGI_FORMAT),
    ) -> Result<ID3D12Resource, String> {
        let there = &mut self.pictures[at];
        if there.as_ref().is_none_or(|t| (t.1, t.2) != (size, format)) {
            *there = Some((framegen::picture(device, size, format)?, size, format));
        }
        let (to, ..) = there.as_ref().ok_or("just made")?;
        let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        // SAFETY: the caller's; ours is at rest between lists.
        unsafe {
            framegen::turn(list, to, read, D3D12_RESOURCE_STATE_COPY_DEST);
            copy(list, to, from);
            framegen::turn(list, to, D3D12_RESOURCE_STATE_COPY_DEST, read);
        }
        Ok(to.clone())
    }

    /// The same of what lies over the picture; the copy is at home.
    ///
    /// # Safety
    /// As [`Self::picture`].
    pub(super) unsafe fn over(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        at: usize,
        (from, format): (&ID3D12Resource, DXGI_FORMAT),
    ) -> Result<ID3D12Resource, String> {
        // SAFETY: a question about a live texture.
        let desc = unsafe { from.GetDesc() };
        let size = [desc.Width as u32, desc.Height];
        let there = &mut self.overs[at];
        if there.as_ref().is_none_or(|t| (t.1, t.2) != (size, format)) {
            *there = Some((between::texture(device, size, format, D3D12_RESOURCE_FLAG_NONE)?, size, format));
        }
        let (to, ..) = there.as_ref().ok_or("just made")?;
        // SAFETY: the caller's; ours is at home between lists.
        unsafe {
            barrier(list, to, Use::Home, Use::CopiedInto);
            copy(list, to, from);
            barrier(list, to, Use::CopiedInto, Use::Home);
        }
        Ok(to.clone())
    }

    /// The two lists go to the card, behind the engine's queue's `n` (`engine` is its fence). When the frame may be shown, by the fence of
    /// [`Self::lays`].
    pub(super) fn fly(&mut self, [makes, lays]: [usize; 2], engine: &ID3D12Fence, n: u64) -> Result<u64, String> {
        // SAFETY: fences of ours, of values that were given to the card already.
        unsafe {
            self.compute.Wait(engine, n).map_err(err("the compute queue waits"))?;
            self.compute.Wait(&self.lays.fence, self.lays.n).map_err(err("the compute queue waits"))?;
        }
        self.makes.fly(makes, &self.compute)?;
        // SAFETY: as above.
        unsafe { self.direct.Wait(&self.makes.fence, self.makes.n) }.map_err(err("the laying queue waits"))?;
        self.lays.fly(lays, &self.direct)?;
        self.late.push_back((n, self.lays.n));
        Ok(self.lays.n)
    }

    /// Of the engine's queue's lists, that up to which nothing here still reads their panels, if the queue itself is through up to `done`.
    pub(super) fn through(&mut self, done: u64) -> u64 {
        // SAFETY: a plain query.
        let laid = unsafe { self.lays.fence.GetCompletedValue() };
        while self.late.front().is_some_and(|&(_, lays)| lays <= laid) {
            self.late.pop_front();
        }
        self.late.front().map_or(done, |&(n, _)| done.min(n - 1))
    }

    /// Until the card is through with all of it.
    pub(super) fn settle(&mut self) -> Result<(), String> {
        self.makes.settle(&self.compute)?;
        self.lays.settle(&self.direct)
    }
}

/// The first level of one into the other's.
///
/// # Safety
/// An open list, which both lie right for and which they outlive.
unsafe fn copy(list: &ID3D12GraphicsCommandList7, to: &ID3D12Resource, from: &ID3D12Resource) {
    let place = |r: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the copy never releases.
        pResource: unsafe { std::mem::transmute_copy(r) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    };
    // SAFETY: the caller's.
    unsafe { list.CopyTextureRegion(&place(to), 0, 0, 0, &place(from), None) };
}
