//! Rows for the title's processor, carried by the card's copy engine beside the drawing.
//!
//! What a frame drew for the title's processor to read goes to the title's memory at the frame's end ([`super::transfer`]). That is as slow as the
//! way there: on the graphics queue the next frame's work waits meanwhile (nine megabytes: 0.7 ms on an RX 9060 XT, 0.14 so). Here the graphics
//! queue only copies them into a buffer of the card's ([`Room`]), and a queue for copies takes them on from there.
//!
//! The title must find them where it did: the batch that wrote them, and every word its queue writes behind them, is told of when the rows are
//! there ([`super::submit::Submission::land`]), not when the graphics queue is through.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::mapper::Mapper;
use super::rays::own_buffer;
use crate::d3d::err;

/// As many frames may be on their way; one more goes the old way, by the graphics queue.
const ROOMS: usize = 4;
/// A room's size is a multiple of this.
const STEP: u64 = 4 << 20;
/// More than this is not carried here.
const MOST: u64 = 64 << 20;

/// Bytes from a place in a room to one of the title's.
pub(crate) struct Row {
    pub(crate) from: u64,
    pub(crate) onto: ID3D12Resource,
    pub(crate) at: u64,
    pub(crate) bytes: u64,
}

struct Place {
    buffer: ID3D12Resource,
    bytes: u64,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    /// Somebody has it, or the queue comes to this signal when it is through with it.
    taken: bool,
    until: u64,
}

/// The queue for copies, and the rooms.
pub(crate) struct Carrier {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    /// The graphics queue signals the first behind what fills a room; the copies' queue the second behind the copies.
    filled: ID3D12Fence,
    came: ID3D12Fence,
    sent: AtomicU64,
    places: Mutex<Vec<Place>>,
    full: AtomicU64,
}

/// A buffer of the card's for the rows of a frame, until it is sent or let go.
pub(crate) struct Room {
    of: Arc<Carrier>,
    number: usize,
    pub(crate) buffer: ID3D12Resource,
}

/// A filled room and where its bytes go.
pub(crate) struct Load {
    pub(crate) room: Room,
    pub(crate) rows: Vec<Row>,
}

impl Drop for Room {
    fn drop(&mut self) {
        self.of.places()[self.number].taken = false;
    }
}

impl Carrier {
    pub(crate) fn new(device: &ID3D12Device) -> Result<Carrier, String> {
        let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_COPY, ..Default::default() };
        // SAFETY: plain creations.
        let (queue, filled, came) = unsafe {
            (
                device.CreateCommandQueue(&desc).map_err(err("a queue for copies"))?,
                device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(err("a fence for copies"))?,
                device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(err("a fence for copies"))?,
            )
        };
        Ok(Carrier { device: device.clone(), queue, filled, came, sent: AtomicU64::new(0), places: Mutex::default(), full: AtomicU64::new(0) })
    }

    fn places(&self) -> MutexGuard<'_, Vec<Place>> {
        self.places.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Signalled with what [`Self::send`] says.
    pub(crate) fn fence(&self) -> &ID3D12Fence {
        &self.came
    }

    pub(crate) fn done(&self) -> u64 {
        // SAFETY: a plain query. (All ones when the device is gone: nothing waits for it then.)
        unsafe { self.came.GetCompletedValue() }
    }

    fn make(&self, bytes: u64) -> Result<Place, String> {
        let bytes = bytes.next_multiple_of(STEP);
        // SAFETY: plain creations.
        unsafe {
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY).map_err(err("memory for a list of copies"))?;
            let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &allocator, None).map_err(err("a list of copies"))?;
            list.Close().map_err(err("a list of copies"))?;
            Ok(Place { buffer: own_buffer(&self.device, bytes)?, bytes, allocator, list, taken: true, until: 0 })
        }
    }

    /// `None`: too many are on their way, or it cannot be had.
    pub(crate) fn room(self: &Arc<Self>, bytes: u64) -> Option<Room> {
        if bytes == 0 || bytes > MOST {
            return None;
        }
        let done = self.done();
        let mut places = self.places();
        let free = |p: &Place| !p.taken && p.until <= done;
        let number = match places.iter().position(|p| free(p) && p.bytes >= bytes) {
            Some(n) => n,
            None if places.len() < ROOMS => {
                places.push(self.make(bytes).ok()?);
                places.len() - 1
            }
            None => {
                let Some(n) = places.iter().position(free) else {
                    self.full.fetch_add(1, Relaxed);
                    return None;
                };
                places[n] = self.make(bytes).ok()?;
                n
            }
        };
        places[number].taken = true;
        Some(Room { of: self.clone(), number, buffer: places[number].buffer.clone() })
    }

    /// The lists that fill the room were given to `queue`: the copies run behind them. What [`Self::done`] says when the rows are there.
    pub(crate) fn send(&self, queue: &ID3D12CommandQueue, mapper: &Mapper, load: &Load) -> Result<u64, String> {
        let mut places = self.places();
        let p = &mut places[load.room.number];
        // SAFETY: the room is ours and the card is through with its list; every row lies inside two live buffers.
        unsafe {
            p.allocator.Reset().map_err(err("a list of copies again"))?;
            p.list.Reset(&p.allocator, None).map_err(err("a list of copies again"))?;
            load.rows.iter().for_each(|r| p.list.CopyBufferRegion(&r.onto, r.at, &p.buffer, r.from, r.bytes));
            p.list.Close().map_err(err("a list of copies"))?;
            mapper.before(&self.queue)?;
            let n = self.sent.load(Relaxed) + 1;
            queue.Signal(&self.filled, n).map_err(err("a signal for copies"))?;
            self.queue.Wait(&self.filled, n).map_err(err("a wait of copies"))?;
            self.queue.ExecuteCommandLists(&[Some(p.list.cast().map_err(err("a list of copies"))?)]);
            self.queue.Signal(&self.came, n).map_err(err("a signal of copies"))?;
            self.sent.store(n, Relaxed);
            p.until = n;
            Ok(n)
        }
    }

    pub(crate) fn line(&self) -> String {
        let places = self.places();
        let bytes: u64 = places.iter().map(|p| p.bytes).sum();
        format!(
            "{} frames' rows for the processor went beside the drawing, by way of {} rooms with {} MiB; {} found none free",
            self.sent.load(Relaxed),
            places.len(),
            bytes >> 20,
            self.full.load(Relaxed)
        )
    }
}

#[cfg(test)]
impl Carrier {
    /// The queue for copies stands still until the fence says 1.
    pub(super) fn held(&self, gate: &ID3D12Fence) {
        // SAFETY: a fence of the same device.
        unsafe { self.queue.Wait(gate, 1) }.unwrap();
    }
}
