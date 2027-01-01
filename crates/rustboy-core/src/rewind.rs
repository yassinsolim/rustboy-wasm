//! A bounded history of machine states for rewinding.
//!
//! Only the newest state is stored whole. Each older one is the difference
//! from its successor, so stepping back needs no keyframes and the oldest can
//! be dropped at any time. Pictures are left out: replaying a frame from its
//! state draws it again.

use crate::state::StateIo;
use crate::{FRAME_CYCLES, GameBoy};
use std::collections::VecDeque;

/// Zero bytes that end a literal run; shorter gaps cost more than they save.
const MIN_GAP: usize = 4;

pub struct Rewind {
    capacity: usize,
    /// State at the start of the latest recorded frame; empty without one.
    newest: Vec<u8>,
    /// Differences between successive states, oldest first.
    deltas: VecDeque<Box<[u8]>>,
    /// Reused between frames.
    scratch: Vec<u8>,
}

impl Rewind {
    /// Keeps up to `frames` frames.
    pub fn new(frames: usize) -> Self {
        assert!(frames > 0);
        Self {
            capacity: frames,
            newest: Vec::new(),
            deltas: VecDeque::new(),
            scratch: Vec::new(),
        }
    }

    /// Frames that can be rewound.
    pub fn len(&self) -> usize {
        if self.newest.is_empty() {
            0
        } else {
            self.deltas.len() + 1
        }
    }

    pub fn is_empty(&self) -> bool {
        self.newest.is_empty()
    }

    /// Heap bytes held by the recorded states.
    pub fn size(&self) -> usize {
        self.newest.len() + self.deltas.iter().map(|delta| delta.len()).sum::<usize>()
    }

    pub fn clear(&mut self) {
        self.newest.clear();
        self.deltas.clear();
    }

    /// Records the state before a frame is run. All states between two calls
    /// of [`Rewind::clear`] must come from the same cartridge.
    pub fn record(&mut self, gb: &mut GameBoy) {
        self.scratch.clear();
        gb.sync(&mut SnapshotWriter(&mut self.scratch));
        if !self.newest.is_empty() {
            while self.deltas.len() + 1 >= self.capacity {
                if self.deltas.pop_front().is_none() {
                    break;
                }
            }
            if self.capacity > 1 {
                self.deltas.push_back(encode(&self.newest, &self.scratch));
            }
        }
        std::mem::swap(&mut self.newest, &mut self.scratch);
    }

    /// Goes back to the latest recorded frame and replays it to draw its
    /// picture. The machine is then where the host saw it at that frame.
    /// Returns false when the history is used up. Produces no sound.
    pub fn step_back(&mut self, gb: &mut GameBoy) -> bool {
        if self.newest.is_empty() {
            return false;
        }
        let buttons = gb.bus.joypad.buttons();
        gb.sync(&mut SnapshotReader(&self.newest));
        match self.deltas.pop_back() {
            Some(delta) => apply(&delta, &mut self.newest),
            None => self.newest.clear(),
        }
        if !gb.bus.ppu.lcd_enabled() {
            gb.bus.ppu.blank();
        }
        let cycles = gb.run_frame();
        debug_assert!(cycles < 2 * FRAME_CYCLES);
        gb.bus.apu.clear_samples();
        // The replay used the recorded buttons; from here on they are live.
        gb.set_buttons(buttons);
        true
    }
}

struct SnapshotWriter<'a>(&'a mut Vec<u8>);

impl StateIo for SnapshotWriter<'_> {
    fn bytes(&mut self, data: &mut [u8]) {
        self.0.extend_from_slice(data);
    }
    fn picture(&mut self, _: &mut [u16]) {}
}

/// Reads what [`SnapshotWriter`] wrote for the same cartridge, so the lengths
/// always match.
struct SnapshotReader<'a>(&'a [u8]);

impl StateIo for SnapshotReader<'_> {
    fn bytes(&mut self, data: &mut [u8]) {
        let (head, tail) = self.0.split_at(data.len());
        data.copy_from_slice(head);
        self.0 = tail;
    }
    fn picture(&mut self, _: &mut [u16]) {}
}

/// XOR of two equally long states as (equal bytes, changed bytes, changes)
/// records; both counts are variable-length integers.
fn encode(old: &[u8], new: &[u8]) -> Box<[u8]> {
    assert_eq!(old.len(), new.len());
    let mut out = Vec::new();
    let mut position = 0;
    while position < old.len() {
        let start = position + equal_prefix(&old[position..], &new[position..]);
        if start == old.len() {
            break;
        }
        let mut end = start + 1;
        let mut gap = 0;
        for i in start + 1..old.len() {
            if old[i] == new[i] {
                gap += 1;
                if gap == MIN_GAP {
                    break;
                }
            } else {
                gap = 0;
                end = i + 1;
            }
        }
        write_count(&mut out, start - position);
        write_count(&mut out, end - start);
        out.extend((start..end).map(|i| old[i] ^ new[i]));
        position = end;
    }
    out.into_boxed_slice()
}

/// Length of the common start of two equally long slices.
fn equal_prefix(a: &[u8], b: &[u8]) -> usize {
    const BLOCK: usize = 32;
    let blocks = a
        .as_chunks::<BLOCK>()
        .0
        .iter()
        .zip(b.as_chunks::<BLOCK>().0)
        .take_while(|(a, b)| a == b)
        .count();
    let start = blocks * BLOCK;
    start
        + a[start..]
            .iter()
            .zip(&b[start..])
            .take_while(|(a, b)| a == b)
            .count()
}

/// Turns the newer state into the older one.
fn apply(mut delta: &[u8], state: &mut [u8]) {
    let mut position = 0;
    while !delta.is_empty() {
        position += read_count(&mut delta);
        let length = read_count(&mut delta);
        let (changes, rest) = delta.split_at(length);
        for (byte, change) in state[position..][..length].iter_mut().zip(changes) {
            *byte ^= change;
        }
        position += length;
        delta = rest;
    }
}

fn write_count(out: &mut Vec<u8>, mut count: usize) {
    while count >= 0x80 {
        out.push(count as u8 | 0x80);
        count >>= 7;
    }
    out.push(count as u8);
}

fn read_count(data: &mut &[u8]) -> usize {
    let mut count = 0;
    let mut shift = 0;
    while let [byte, rest @ ..] = *data {
        *data = rest;
        count |= usize::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
    }
    count
}
