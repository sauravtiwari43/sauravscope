//! Small pictures of image files, made in the background and kept for a while.

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use sauravscope::os;
use sauravscope::tree::NodeId;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

const SIDE: u32 = 256;
/// About 100 MB at most.
const KEEP: usize = 400;
/// Older wishes are dropped, as the person has moved on.
const WAITING: usize = 200;
const WORKERS: usize = 2;

type Made = (u64, NodeId, Option<ColorImage>);

#[derive(Default)]
struct Queue {
    wishes: Vec<(u64, NodeId, String)>,
    closed: bool,
}

struct Slot {
    texture: Option<TextureHandle>,
    waiting: bool,
    used: Cell<u64>,
}

pub struct Pictures {
    slots: RefCell<HashMap<NodeId, Slot>>,
    queue: Arc<(Mutex<Queue>, Condvar)>,
    made: Receiver<Made>,
    sender: Sender<Made>,
    working: Cell<bool>,
    /// Tells pictures of an earlier scan from the current one.
    round: u64,
    frame: u64,
}

impl Default for Pictures {
    fn default() -> Self {
        let (sender, made) = channel();
        Pictures {
            slots: RefCell::default(),
            queue: Arc::default(),
            made,
            sender,
            working: Cell::new(false),
            round: 0,
            frame: 0,
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        self.queue.0.lock().unwrap().closed = true;
        self.queue.1.notify_all();
    }
}

impl Pictures {
    pub fn clear(&mut self) {
        self.round += 1;
        self.slots.get_mut().clear();
        self.queue.0.lock().unwrap().wishes.clear();
    }

    /// Takes in finished pictures. Call it once a frame.
    pub fn step(&mut self, ctx: &Context) {
        self.frame += 1;
        let slots = self.slots.get_mut();
        // A few at a time, so that no frame takes long.
        for _ in 0..6 {
            let Ok((round, id, image)) = self.made.try_recv() else { break };
            if round == self.round
                && let Some(slot) = slots.get_mut(&id)
            {
                slot.waiting = false;
                slot.texture = image.map(|i| ctx.load_texture("picture", i, TextureOptions::LINEAR));
            }
            ctx.request_repaint();
        }
        if slots.len() > KEEP {
            let mut ages: Vec<u64> = slots.values().map(|s| s.used.get()).collect();
            ages.sort_unstable();
            let limit = ages[slots.len() - KEEP * 3 / 4].min(self.frame.saturating_sub(1));
            slots.retain(|_, s| s.waiting || s.used.get() >= limit);
        }
    }

    /// The picture of a file, or None while there is none yet. `path` is only
    /// asked for the first time.
    pub fn get(&self, ctx: &Context, id: NodeId, path: impl FnOnce() -> String) -> Option<TextureHandle> {
        let mut slots = self.slots.borrow_mut();
        if let Some(slot) = slots.get(&id) {
            slot.used.set(self.frame);
            return slot.texture.clone();
        }
        let (lock, bell) = &*self.queue;
        let mut q = lock.lock().unwrap();
        q.wishes.push((self.round, id, path()));
        if q.wishes.len() > WAITING {
            let (_, old, _) = q.wishes.remove(0);
            slots.remove(&old);
        }
        drop(q);
        bell.notify_one();
        slots.insert(id, Slot { texture: None, waiting: true, used: Cell::new(self.frame) });
        if !self.working.replace(true) {
            for _ in 0..WORKERS {
                let (queue, sender, ctx) = (self.queue.clone(), self.sender.clone(), ctx.clone());
                std::thread::spawn(move || work(&queue, &sender, &ctx));
            }
        }
        None
    }
}

fn work(queue: &(Mutex<Queue>, Condvar), sender: &Sender<Made>, ctx: &Context) {
    os::never_download();
    os::picture_thread();
    loop {
        let mut q = queue.0.lock().unwrap();
        let (round, id, path) = loop {
            if q.closed {
                return;
            }
            // The latest wish is the one on screen.
            match q.wishes.pop() {
                Some(w) => break w,
                None => q = queue.1.wait(q).unwrap(),
            }
        };
        drop(q);
        let image = os::picture(&path, SIDE).map(|(w, h, px)| ColorImage::from_rgba_premultiplied([w, h], &px));
        if sender.send((round, id, image)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}
