//! What the recorder does for Ray Reconstruction behind the engine's programs that write or read what it wants ([`Behind`]).
//!
//! What is still there when the engine calls its upscaler is only noted: the numbers of the textures ([`rr::layers`]). What is written over again before
//! that is copied here, right behind the program: into textures of ours, with a marker the card writes behind the copy ([`rr::copies`]). What the light
//! under skin changes has a pass in front of its draws and one behind them ([`rr::skin`]).
use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_UINT;

use super::super::decode::pc_format;
use super::super::engine::{Pipe, Roots};
use super::super::fidelity::words::Word;
use super::super::layouts::Range;
use super::super::pipelines::Made;
use super::super::plan::Source;
use super::super::records::Says;
use super::super::regeneration::soft::{self, Does, Part};
use super::super::regeneration::{self, At};
use super::super::rr::copies::{Kind, Markers};
use super::super::rr::gbuffer::Named;
use super::super::rr::{self, Behind, skin};
use super::super::textures::Tex;
use super::super::views::Views;
use super::{Recorder, Said, Set, clock, peek};

/// Where a program has a view: the title's root parameter and the entry of its table. (The console's programs say so many words into the table; a view
/// has eight of them there.)
type Entry = (u8, u32);

/// The distances of the rays that stand for four points each, and the depth of what the mirror shows where every point has its own.
const DISTANCES: Entry = (1, 2);
const MIRROR_DEPTHS: Entry = (1, 5);
/// What both read: the picture's depth and motion.
const DEPTH: Entry = (0, 56);
const MOTION: Entry = (0, 66);
/// The surfaces' normals as they were drawn; those for the reflections, and which finish was chosen.
const SURFACES: Entry = (0, 146);
const FINISH: Entry = (1, 3);
const WHICH: Entry = (1, 6);
/// The water: its surface, its depth, how far its rays went, and the frame's constants with (at a byte) what is added to its roughness.
const WATER: [Entry; 3] = [(1, 9), (1, 3), (1, 15)];
const FRAME: Entry = (0, 129);
const BIAS: u64 = 0x264;
/// What rays hit, of the water and the glass.
const RAYS: Entry = (1, 5);
/// The glass, and how far its rays went.
const GLASS: [Entry; 2] = [(0, 117), (1, 2)];
/// The structure reflections are traced through, and three words for each ray about what it met.
const STRUCTURE: Entry = (1, 4);
const MET: Entry = (1, 16);

/// The engine's filter of reflections: the light it reads, and how far its rays went.
const FILTERED: [Entry; 2] = [(1, 8), (1, 7)];
/// The program that puts them together: depth, normals, the mask, what it writes (plain or packed), and where the exposure, the camera's sizes, its
/// constants and the camera's words are.
const RESOLVED: [Entry; 2] = [(0, 94), (1, 11)];
const MASK: Entry = (1, 7);
const RESOLVES_TO: [Entry; 2] = [(1, 16), (1, 18)];
const NUMBERS: [Entry; 3] = [(0, 22), (1, 1), (0, 129)];
const NUMBERS_BYTES: [u64; 3] = [16, 96, 43 * 16];
const EYE: Entry = (1, 19);
const EYE_WHOLE: Entry = (1, 18);
const EYE_WORDS: usize = 120;
/// The same of the water's, which reads its rays itself: their light, their lengths and their numbers.
const WATER_RESOLVED: [Entry; 2] = [(1, 4), (1, 12)];
const WATER_RESOLVES: [Entry; 3] = [(1, 13), (1, 2), (1, 6)];

/// The engine's distant shadows: the mask, depth, motion, the lens' words and the camera's.
const SHADOWS: [Entry; 5] = [(1, 10), (1, 7), (1, 9), (1, 4), (1, 12)];
/// The same of the program that puts the probes' light together; and its normals and exposure.
const LIGHT: [Entry; 5] = [(1, 15), (0, 86), (0, 65), (1, 0), (1, 27)];
const LIGHT_NORMALS: Entry = (1, 2);
const LIGHT_EXPOSURE: Entry = (0, 23);
const LENS_BYTES: u64 = 96;

/// The texture an entry shows.
struct Shown {
    object: usize,
    tex: Arc<Tex>,
    /// The format and the plane of its view (0: as the texture is).
    view: [u32; 2],
}

impl Shown {
    fn named(&self) -> Named {
        Named::new(self.object, &self.tex)
    }
}

impl Recorder {
    /// One of those programs was dispatched, `made` as it is: that is the last thing in the list so far.
    ///
    /// # Safety
    /// See [`Recorder::begin`].
    pub(super) unsafe fn behind(&mut self, list: &ID3D12GraphicsCommandList7, pipe: Pipe, which: Behind, made: &Made) {
        // SAFETY: the caller's, all the way down.
        let kept = unsafe {
            let Some(roots) = pipe.roots(self.ctx) else { return };
            match which {
                Behind::Distances => self.keep_distances(list, &roots, false),
                Behind::MirrorDepths => self.keep_distances(list, &roots, true),
                Behind::Finish => self.keep_finish(list, &roots),
                Behind::Water => self.note_water(list, &roots, made),
                Behind::WaterRays => self.shown(&roots, RAYS).map(|rays| rr::layers::water_rays(rr::now(self.shared()), &rays.tex)),
                Behind::Glass => self.note_glass(&roots),
                Behind::Traced => self.note_rays(pipe, &roots),
                // (Those are draws: [`Recorder::around_skin`].)
                Behind::Skin => Ok(()),
            }
        };
        if let Err(why) = kept {
            which.failed(&why);
        }
    }

    /// The same for AMD's Ray Regeneration, in lists by themselves behind the one with the program. (AMD's library leaves nothing of a list's state.)
    ///
    /// # Safety
    /// See [`Recorder::begin`].
    pub(super) unsafe fn regenerate(&mut self, pipe: Pipe, at: At) {
        // SAFETY: the caller's, all the way down.
        unsafe {
            let Some(roots) = pipe.roots(self.ctx) else { return };
            if matches!(at, At::Resolve | At::Whole) && soft::wants_any() {
                let now = rr::now(self.shared());
                let eye = if at == At::Whole { EYE_WHOLE } else { EYE };
                soft::note_view(self.words_at(&roots, eye, EYE_WORDS), now);
                if !regeneration::wanted_at(at) {
                    return;
                }
            }
            let work = match at {
                At::Filter => self.filtered(&roots),
                At::Resolve | At::Water => self.resolved(&roots, at == At::Water),
                At::Whole => return,
            };
            match work {
                Ok(Some(work)) => {
                    let textures = work.textures.clone();
                    if !self.aside_as(clock::ASIDE, "FSR Ray Regeneration", &textures, |list| work.record(list)) {
                        regeneration::left("there is no list for it");
                    }
                }
                Ok(None) => {}
                Err(why) => regeneration::left(&why),
            }
        }
    }

    /// In front of a dispatch, with a list open and nothing of the dispatch recorded: light is cleaned here, where its resolve is about to read it. Shadows are once every
    /// program that fills their mask is recorded, if this one can be told to trace alone.
    ///
    /// # Safety
    /// See [`Recorder::begin`].
    pub(super) unsafe fn soft_ahead(&mut self) {
        // SAFETY: the caller's, all the way down.
        unsafe {
            let object = self.object_now();
            let program = if object == 0 { None } else { self.program_of(object) };
            let does = program.and_then(|p| p.soft);
            if self.shadows_due.is_some() {
                if matches!(does, Some(Does::Traces | Does::Tiles)) {
                    return;
                }
                self.shadows_over();
            }
            let part = match does {
                Some(Does::Traces) => Part::Shadows,
                Some(Does::Light) => Part::Light,
                Some(Does::Tiles) | None => return,
            };
            let r = self.shared();
            let (now, compute) = (rr::now(r), self.compute_queue);
            if part == Part::Shadows {
                let Some(made) = program.and_then(|p| r.programs.ready(p, false, false)) else { return };
                let mut words = made.plan.stages.iter().filter_map(|s| s.words.as_ref()).flat_map(|w| &w.from);
                if !words.any(|(_, from)| matches!(from, Source::Said(Word::Alone))) {
                    if soft::wants(part) {
                        regeneration::left("shadows: its program is the pack's yet, not ours");
                    }
                    return;
                }
            }
            let pipe = if compute { Pipe::Async } else { Pipe::Compute };
            let Some(roots) = pipe.roots(self.ctx) else { return };
            // (The tables as they are for this program: nobody has looked at them since the engine changed them.)
            (0..4).for_each(|i| self.table(pipe, 1, i, &roots));
            let ready = soft::ready(&r.device, now, compute, part, || self.soft_inputs(&roots, part));
            match (ready, part) {
                (Some(ready), Part::Shadows) => self.shadows_due = Some(Box::new(ready)),
                (Some(ready), Part::Light) => self.cleaned(ready),
                (None, _) => {}
            }
        }
    }

    /// The last program that fills the shadows' mask was recorded.
    ///
    /// # Safety
    /// See [`Recorder::begin`].
    pub(super) unsafe fn shadows_over(&mut self) {
        if let Some(ready) = self.shadows_due.take() {
            // SAFETY: the caller's.
            unsafe { self.cleaned(*ready) };
        }
    }

    unsafe fn cleaned(&mut self, ready: soft::Ready) {
        let textures = ready.textures.clone();
        // SAFETY: the caller's.
        if !unsafe { self.aside_as(clock::ASIDE, "FSR Ray Regeneration", &textures, |list| ready.record(list)) } {
            regeneration::left("there is no list for it");
        }
    }

    unsafe fn soft_inputs(&mut self, roots: &Roots, part: Part) -> Result<soft::Inputs, String> {
        let light = part == Part::Light;
        let [signal, depth, motion, lens_at, eye] = if light { LIGHT } else { SHADOWS };
        // SAFETY: the caller's; records of the engine's that the program is about to use.
        unsafe {
            let lens = self.words_at(roots, lens_at, 19);
            let (mut signal, depth, motion) = (self.seen(roots, signal)?, self.seen(roots, depth)?, self.seen(roots, motion)?);
            if light {
                // (The resolve reads it as RGB9E5, which no program writes; the engine fills it as the number it is packed in.)
                signal.view[0] = DXGI_FORMAT_R32_UINT.0 as u32;
            }
            let title = &depth.tex.title;
            // Where the card writes them they cannot be read here: the passes check the size there.
            let size = soft::size_of_lens(&lens).unwrap_or([title.width as u32, title.height]);
            let mut view = self.words_at(roots, eye, EYE_WORDS);
            if !soft::known(&view) {
                let first = if view.is_empty() { self.words_at(roots, eye, 12) } else { view };
                view = soft::view_of(&first, &lens, rr::now(self.shared()));
            }
            let normals = if light { Some(self.seen(roots, LIGHT_NORMALS)?) } else { None };
            let exposure = if light { Some(self.bytes_at(roots, LIGHT_EXPOSURE, 16)?) } else { None };
            Ok(soft::Inputs { size, signal, depth, motion, normals, view, lens: self.bytes_at(roots, lens_at, LENS_BYTES)?, exposure })
        }
    }

    /// Where the first `len` bytes an entry shows are.
    unsafe fn bytes_at(&mut self, roots: &Roots, entry: Entry, len: u64) -> Result<(ID3D12Resource, u64), String> {
        let nothing = || format!("no {len} bytes at entry {} of its table {}", entry.1, entry.0);
        let r = self.shared();
        // SAFETY: the caller's.
        let record = unsafe { self.record_at(roots, entry) };
        // SAFETY: a record of the engine's.
        let shown = if record == 0 { None } else { unsafe { r.views.bytes_shown(record) } };
        let (address, _) = shown.filter(|&(address, bytes)| bytes >= len && r.space.room(address) >= len).ok_or_else(nothing)?;
        let (buffer, from) = r.space.place(address).ok_or_else(nothing)?;
        Ok((buffer.clone(), from))
    }

    /// The first words an entry shows, as they are now; none where they cannot be read.
    unsafe fn words_at(&mut self, roots: &Roots, entry: Entry, count: usize) -> Vec<u32> {
        let r = self.shared();
        // SAFETY: the caller's.
        let record = unsafe { self.record_at(roots, entry) };
        // SAFETY: a record of the engine's.
        let shown = if record == 0 { None } else { unsafe { r.views.bytes_shown(record) } };
        let (mut words, bytes) = (vec![0u32; count], 4 * count as u64);
        // SAFETY: so many bytes of our own.
        let read = shown.filter(|&(_, size)| size >= bytes).is_some_and(|(at, _)| unsafe { r.space.read(at, words.as_mut_ptr().cast(), bytes) });
        if read { words } else { Vec::new() }
    }

    unsafe fn seen(&mut self, roots: &Roots, at: Entry) -> Result<regeneration::Shown, String> {
        // SAFETY: the caller's.
        unsafe { self.shown(roots, at) }.map(|s| regeneration::Shown { tex: s.tex, view: s.view })
    }

    unsafe fn filtered(&mut self, roots: &Roots) -> Result<Option<regeneration::Work>, String> {
        let [light, hit] = FILTERED;
        // SAFETY: the caller's.
        let (light, hit) = unsafe { (self.seen(roots, light)?, self.seen(roots, hit)?) };
        let r = self.shared();
        Ok(regeneration::keep(&r.device, rr::now(r), light, hit))
    }

    unsafe fn resolved(&mut self, roots: &Roots, water: bool) -> Result<Option<regeneration::Work>, String> {
        let r = self.shared();
        let now = rr::now(r);
        // SAFETY: the caller's; records of the engine's that the program just used.
        unsafe {
            let [depth, normals] = if water { WATER_RESOLVED } else { RESOLVED };
            let (depth, normals) = (self.shown(roots, depth)?, self.seen(roots, normals)?);
            let (motion, mask, rays) = if water {
                let [light, hit, numbers] = WATER_RESOLVES;
                (None, None, Some([self.seen(roots, light)?, self.seen(roots, hit)?, self.seen(roots, numbers)?]))
            } else {
                (Some(self.shown(roots, MOTION)?), Some(self.seen(roots, MASK)?), None)
            };
            let outputs = [self.seen(roots, RESOLVES_TO[0]).ok(), self.seen(roots, RESOLVES_TO[1]).ok()];
            let mut buffers = Vec::with_capacity(NUMBERS.len());
            for (entry, len) in NUMBERS.into_iter().zip(NUMBERS_BYTES) {
                let nothing = || format!("no {len} bytes at entry {} of its table {}", entry.1, entry.0);
                let record = self.record_at(roots, entry);
                let shown = if record == 0 { None } else { r.views.bytes_shown(record) };
                let (address, _) = shown.filter(|&(address, bytes)| bytes >= len && r.space.room(address) >= len).ok_or_else(nothing)?;
                let (buffer, from) = r.space.place(address).ok_or_else(nothing)?;
                buffers.push((buffer.clone(), from));
            }
            let record = self.record_at(roots, EYE);
            let eye = if record == 0 { None } else { r.views.bytes_shown(record) };
            let mut view = vec![0u32; EYE_WORDS];
            let bytes = 4 * EYE_WORDS as u64;
            let (eye, _) = eye.filter(|&(_, size)| size >= bytes).ok_or("the camera's words are not there")?;
            if !r.space.read(eye, view.as_mut_ptr().cast(), bytes) {
                return Err("the camera's words cannot be read".into());
            }
            // (What the surfaces are made of helps it, but is no must.)
            let surfaces = motion.as_ref().and_then(|motion| {
                let size = [depth.tex.title.width as u32, depth.tex.title.height];
                rr::gbuffer::of_call(now, size, motion.named(), depth.named()).ok().map(|s| [s.reflected, s.colours])
            });
            let of = |s: Shown| regeneration::Shown { tex: s.tex, view: s.view };
            let buffers = buffers.try_into().map_err(|_| "its constants")?;
            let resolve = regeneration::Resolve { depth: of(depth), motion: motion.map(of), normals, mask, rays, outputs, view, buffers, surfaces };
            regeneration::denoise(&r.device, now, self.compute_queue, resolve)
        }
    }

    /// The record of an entry (0: there is none).
    unsafe fn record_at(&mut self, roots: &Roots, (slot, entry): Entry) -> u64 {
        // SAFETY: the caller's.
        roots.table_at(slot).map_or(0, |i| unsafe { self.cell(1, i, entry) }.record)
    }

    unsafe fn shown(&mut self, roots: &Roots, at: Entry) -> Result<Shown, String> {
        let nothing = |what: &str| format!("{what} at entry {} of its table {}", at.1, at.0);
        // SAFETY: the caller's.
        let record = unsafe { self.record_at(roots, at) };
        if record == 0 {
            return Err(nothing("no view"));
        }
        let r = self.shared();
        // SAFETY: a record of the engine's that the program just used.
        let (object, format, plane) = match unsafe { r.views.read(record) } {
            Some(Says::Shader { resource, desc }) => (resource.what().map(|_| resource.object), desc.map_or(0, |d| d[0]), 0),
            // (Only a flat one says a plane, in its second word behind the dimension.)
            Some(Says::Unordered { resource, desc }) => (resource.what().map(|_| resource.object), desc.map_or(0, |d| d[0]), desc.map_or(0, |d| if d[1] == 4 { d[3] } else { 0 })),
            Some(Says::Placed { unordered, desc, .. }) => {
                let address = r.space.title_address(u64::from(desc[10]) | u64::from(desc[11]) << 32);
                let plane = if unordered && desc[1] == 4 { desc[3] } else { 0 };
                (r.textures.target_at(address).or_else(|| r.textures.copied_at(address)), desc[0], plane)
            }
            _ => (None, 0, 0),
        };
        let object = object.ok_or_else(|| nothing("no texture"))?;
        let tex = r.textures.get(object).ok_or_else(|| nothing("a texture nobody wrote yet"))?;
        Ok(Shown { object, tex, view: [pc_format(format), plane] })
    }

    /// Copies the first level of planes of the engine's textures, as they are now, into textures of ours of the same size.
    fn keep_texels(&mut self, list: &ID3D12GraphicsCommandList7, all: &[(&Arc<Tex>, u32, &ID3D12Resource)]) {
        let part = |plane: u32| Range { mips: [0, 1], slices: [0, 1], planes: [plane, 1] };
        all.iter().for_each(|&(from, plane, _)| self.tracker.visit(from, part(plane)));
        self.tracker.emit(list);
        for &(from, plane, to) in all {
            let place = |resource: &ID3D12Resource, part: u32| D3D12_TEXTURE_COPY_LOCATION {
                // SAFETY: only lent to the call below.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: part },
            };
            let first = plane * from.title.mips.max(1) * from.title.slices();
            // SAFETY: an open list; both are at home and of the same size and family; ours stays until the card is through with the list.
            unsafe { list.CopyTextureRegion(&place(to, 0), 0, 0, 0, &place(&from.resource, first), None) };
        }
        all.iter().for_each(|&(from, plane, _)| self.tracker.after_visit(from, part(plane)));
        self.tracker.memory();
    }

    fn markers() -> Result<&'static Markers, String> {
        rr::markers().ok_or_else(|| "there are no markers".into())
    }

    unsafe fn keep_distances(&mut self, list: &ID3D12GraphicsCommandList7, roots: &Roots, mirror: bool) -> Result<(), String> {
        let r = self.shared();
        let markers = Self::markers()?;
        let shift = crate::engine::reflections::shift().ok_or("the engine says nothing of its reflections' size that is known")?;
        // SAFETY: the caller's.
        let [from, depth, motion] = unsafe {
            let from = self.shown(roots, if mirror { MIRROR_DEPTHS } else { DISTANCES })?;
            [from, self.shown(roots, DEPTH)?, self.shown(roots, MOTION)?]
        };
        let of = rr::hit::Of { depth: depth.named(), motion: motion.named(), shift, mirror };
        let copy = rr::hit::write(&r.device, rr::now(r), of, &from.tex)?;
        self.keep_texels(list, &[(&from.tex, 0, &copy.place.of.0)]);
        markers.sign(list, Kind::Distances.marker(copy.place.number), copy.ticket);
        Ok(())
    }

    unsafe fn keep_finish(&mut self, list: &ID3D12GraphicsCommandList7, roots: &Roots) -> Result<(), String> {
        let r = self.shared();
        let markers = Self::markers()?;
        // SAFETY: the caller's.
        let [surfaces, normals, which] = unsafe { [self.shown(roots, SURFACES)?, self.shown(roots, FINISH)?, self.shown(roots, WHICH)?] };
        let plane = rr::finish::plane(&which.tex, which.view).ok_or_else(|| format!("which finish a point has is in a texture of format {} seen as {:?}", which.tex.format, which.view))?;
        let copy = rr::finish::write(&r.device, rr::now(r), (surfaces.named(), &surfaces.tex), &normals.tex, normals.view[0], &which.tex)?;
        let [to_normals, to_which] = &copy.place.of;
        self.keep_texels(list, &[(&normals.tex, 0, &to_normals.0), (&which.tex, plane, &to_which.0)]);
        markers.sign(list, Kind::Finish.marker(copy.place.number), copy.ticket);
        Ok(())
    }

    unsafe fn note_water(&mut self, list: &ID3D12GraphicsCommandList7, roots: &Roots, made: &Made) -> Result<(), String> {
        let r = self.shared();
        let markers = Self::markers()?;
        // SAFETY: the caller's.
        let ([surface, depth, distance], frame) = unsafe {
            let [surface, depth, distance] = WATER;
            ([self.shown(roots, surface)?, self.shown(roots, depth)?, self.shown(roots, distance)?], self.record_at(roots, FRAME))
        };
        // SAFETY: a record of the engine's that the program just used.
        let at = if frame == 0 { None } else { unsafe { Views::constants_at(frame) } };
        let at = at.filter(|&(address, size)| address != 0 && u64::from(size) >= BIAS + 4).map(|(address, _)| r.space.title_address(address) + BIAS);
        let seen = at.and_then(|at| {
            let mut bytes = [0u8; 4];
            // SAFETY: four bytes of our own. (If somebody writes them now it is the card's number that counts.)
            unsafe { r.space.read(at, bytes.as_mut_ptr(), 4) }.then(|| f32::from_le_bytes(bytes))
        });
        // (A program of the pack's knows nothing of our numbers.)
        let numbers = made.plan.stages.iter().filter_map(|s| s.words.as_ref()).flat_map(|w| &w.from);
        let spread = numbers.into_iter().any(|(_, from)| matches!(from, Source::Said(w @ (Word::Water | Word::WaterSteps)) if w.now() != 0));
        let card = rr::layers::water(rr::now(r), [&surface.tex, &depth.tex, &distance.tex], seen, spread);
        if let (Some(card), Some((buffer, from))) = (card, at.and_then(|at| r.space.place(at))) {
            let marker = Kind::Bias.marker(card.place.number);
            // (The card may have written the constants itself.)
            self.tracker.memory();
            self.tracker.emit(list);
            // SAFETY: an open list; four bytes the program just read, and the second word of a marker of ours.
            unsafe { list.CopyBufferRegion(&markers.buffer, Markers::at(marker) + 4, buffer, from, 4) };
            markers.sign(list, marker, card.ticket);
            self.tracker.memory();
        }
        Ok(())
    }

    unsafe fn note_glass(&mut self, roots: &Roots) -> Result<(), String> {
        let now = rr::now(self.shared());
        // SAFETY: the caller's.
        let ([layer, distance], rays) = unsafe {
            let [layer, distance] = GLASS;
            ([self.shown(roots, layer)?, self.shown(roots, distance)?], self.shown(roots, RAYS).ok())
        };
        rr::layers::glass(now, [&layer.tex, &distance.tex], rays.as_ref().map(|r| &r.tex));
        Ok(())
    }

    unsafe fn note_rays(&mut self, pipe: Pipe, roots: &Roots) -> Result<(), String> {
        let (_, constants, ..) = pipe.values();
        // (The first root constant says whose reflections they are: 0 the surfaces'. The water's and the glass's come after them.)
        if roots.constants.1 == 0 || peek::<u32>(self.ctx + constants) != 0 {
            return Ok(());
        }
        let r = self.shared();
        let table = roots.table_at(STRUCTURE.0).ok_or("no table with the structure")?;
        // SAFETY: the caller's.
        let (top, record) = unsafe { (self.structure_named(1, table, STRUCTURE.1).ok_or("no structure")?, self.record_at(roots, MET)) };
        // SAFETY: a record of the engine's that the program just used.
        let (address, bytes) = if record == 0 { None } else { unsafe { r.views.bytes_shown(record) } }.ok_or("no words of what rays met")?;
        let (buffer, at) = r.space.place(address).ok_or("the words of what rays met are nowhere")?;
        rr::objects::traced(rr::now(r), top, buffer, at, bytes.min(r.space.room(address)));
        Ok(())
    }

    /// A draw comes next, into the targets that are bound; `lights`: it draws the light under skin. A run of those begins or ends in front of it.
    pub(super) fn around_skin(&mut self, list: &ID3D12GraphicsCommandList7, lights: bool) {
        let first = self.targets_of.filter(|t| t.1 != 0).and(self.bound.first()).map(|b| b.tex.clone());
        let over = self.skin.as_ref().is_some_and(|run| {
            if lights { first.as_ref().is_none_or(|t| t.id != run.picture.id) } else { self.bound.iter().any(|b| b.tex.id == run.picture.id) }
        });
        if over {
            self.skin_ends(list);
        }
        if lights
            && self.skin.is_none()
            && rr::on()
            && rr::tries().skin
            && let Some(picture) = first
        {
            let r = self.shared();
            match skin::begin(&r.device, rr::now(r), &picture) {
                Ok(Some(run)) if self.skin_pass(list, &run, false) => self.skin = Some(run),
                Ok(_) => {}
                Err(why) => Behind::Skin.failed(&why),
            }
        }
        // (A pass has the picture at home.)
        self.tracker.bind(&self.bound);
    }

    /// The engine says something of textures that are used another way from here on: of the picture such a run draws into, too?
    pub(super) unsafe fn skin_named(&mut self, said: &[Said]) {
        let Some(picture) = self.skin.as_ref().map(|run| run.picture.id) else { return };
        let r = self.shared();
        let named = said.iter().any(|s| match s {
            Said::First { object, .. } | Said::Texture { object, .. } => r.textures.get(*object).is_some_and(|t| t.id == picture),
            Said::Memory => false,
        });
        if named {
            // SAFETY: the caller's.
            unsafe { self.skin_over() };
        }
    }

    /// Such a run is over, whether a list is open or not. (None is afterwards if there was none.)
    ///
    /// # Safety
    /// See [`Recorder::begin`].
    pub(super) unsafe fn skin_over(&mut self) {
        let was_open = self.open.is_some();
        // SAFETY: the caller's.
        if self.skin.is_none() || !was_open && !unsafe { self.begin() } {
            self.skin = None;
            return;
        }
        let list = self.list();
        self.skin_ends(&list);
        if !was_open {
            self.end();
        }
    }

    fn skin_ends(&mut self, list: &ID3D12GraphicsCommandList7) {
        if let Some(run) = self.skin.take()
            && self.skin_pass(list, &run, true)
        {
            skin::done(run);
        }
    }

    /// One of the two passes of such a run, in the middle of the list.
    fn skin_pass(&mut self, list: &ID3D12GraphicsCommandList7, run: &skin::Run, after: bool) -> bool {
        let r = self.shared();
        let whole = Range::whole(&run.picture);
        self.mark(clock::ASIDE, || "lists of our own".into());
        self.tracker.visit(&run.picture, whole);
        self.tracker.emit(list);
        let slot = self.ring_slots(2);
        let done = skin::record(&r.device, list, run, after, [r.views.hand(slot), r.views.hand(slot + 1)], r.views.card(slot));
        self.tracker.after_visit(&run.picture, whole);
        (self.state, self.sets[1]) = (0, Set::default());
        self.worked = true;
        done
    }
}
