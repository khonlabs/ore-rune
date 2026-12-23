//! Reads the files the person attaches, off the UI thread: those picked together one after the other,
//! each no further than its message still has room for, and handed to the window as it is read. What
//! blocks as it is read, a file on a server that stopped answering say, can't be called back: once the
//! person stops it, or its composer closes, its turn goes to the next, and what comes of it is let go.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::OutgoingAttachment;
use ore_feature_composer::{Dock, FileBatch, Unattached};

use crate::app::wake::Wake;

/// A file read for a composer: its place among the batch's paths, and the file, or why it can't be
/// attached.
pub(crate) struct FileRead {
    pub(crate) batch: FileBatch,
    pub(crate) index: usize,
    pub(crate) read: Result<OutgoingAttachment, Unattached>,
}

/// Reads the file at a path, no more of it than so many bytes.
type Reader = fn(&Path, u64) -> Result<OutgoingAttachment, Unattached>;

/// The files being read, and those whose turn is to come.
pub(crate) struct Attaching {
    turns: Turns<FileBatch>,
    /// [`read_file`]; a test has one of its own that never comes back.
    pub(super) reader: Reader,
    /// Where the workers hand what they read, and the window takes it from.
    read: Sender<FileRead>,
    attached: Receiver<FileRead>,
    wake: Wake,
}

impl Attaching {
    pub(crate) fn new(wake: Wake) -> Self {
        let (read, attached) = mpsc::channel();
        Self { turns: Turns::default(), reader: read_file, read, attached, wake }
    }

    /// Reads the files at `paths` for `batch`, which `dock` waits for: each comes in
    /// [`Attaching::attached`].
    pub(super) fn start(&mut self, batch: FileBatch, paths: Vec<PathBuf>, dock: &Dock) {
        self.turns.add(batch, paths);
        self.go_on(dock);
    }

    /// The files read since the last look, and those behind them on their way.
    pub(super) fn attached(&mut self, dock: &Dock) -> Vec<FileRead> {
        let attached: Vec<FileRead> = self.attached.try_iter().collect();
        for file in &attached {
            self.turns.came(file.batch, file.index);
        }
        self.go_on(dock);
        attached
    }

    /// Starts reading each file whose turn has come, as `dock` still waits for them.
    fn go_on(&mut self, dock: &Dock) {
        for Turn { batch, index, path, most } in self.turns.next(|batch, index| dock.takes(*batch, index)) {
            let (reader, read, wake) = (self.reader, self.read.clone(), self.wake.clone());
            // Named now, for when no worker starts to read it.
            let name = name(&path);
            let started = rune::task::spawn("ore-attach", move || {
                // Sending fails only once the window has gone, and with it anyone to read for.
                if read.send(FileRead { batch, index, read: reader(&path, most) }).is_ok() {
                    wake.wake();
                }
            });
            if started.is_err() {
                // The receiving end is this one's own, so it is there to take it.
                self.read.send(FileRead { batch, index, read: Err(Unattached::Unreadable(name)) }).ok();
                self.wake.wake();
            }
        }
    }
}

/// Whose turn it is to be read, of batches `B`: one file of each at a time, in the order they were
/// picked.
#[derive(Debug)]
struct Turns<B> {
    batches: Vec<Batch<B>>,
}

#[derive(Debug)]
struct Batch<B> {
    id: B,
    /// The one being read, by its place among those picked.
    reading: Option<usize>,
    waiting: VecDeque<(usize, PathBuf)>,
}

/// A file whose turn it is: read no more of it than `most` bytes.
#[derive(Debug, PartialEq, Eq)]
struct Turn<B> {
    batch: B,
    index: usize,
    path: PathBuf,
    most: u64,
}

impl<B> Default for Turns<B> {
    fn default() -> Self {
        Self { batches: Vec::new() }
    }
}

impl<B: Copy + PartialEq> Turns<B> {
    /// The files at `paths` wait for their turn, as `batch`.
    fn add(&mut self, batch: B, paths: Vec<PathBuf>) {
        self.batches.push(Batch { id: batch, reading: None, waiting: paths.into_iter().enumerate().collect() });
    }

    /// File `index` of `batch` was read. One whose turn passed to another already changes nothing.
    fn came(&mut self, batch: B, index: usize) {
        if let Some(batch) = self.batches.iter_mut().find(|each| each.id == batch && each.reading == Some(index)) {
            batch.reading = None;
        }
    }

    /// The files to read now: the next of each batch that reads none, or whose one is waited for no
    /// longer. `takes` says how many bytes a file may have, and nothing for one no longer waited for,
    /// which has no turn.
    fn next(&mut self, takes: impl Fn(&B, usize) -> Option<u64>) -> Vec<Turn<B>> {
        let mut turns = Vec::new();
        for Batch { id, reading, waiting } in &mut self.batches {
            if reading.is_some_and(|index| takes(id, index).is_some()) {
                continue;
            }
            *reading = None;
            while let Some((index, path)) = waiting.pop_front() {
                if let Some(most) = takes(id, index) {
                    *reading = Some(index);
                    turns.push(Turn { batch: *id, index, path, most });
                    break;
                }
            }
        }
        self.batches.retain(|batch| batch.reading.is_some());
        turns
    }
}

/// The file at `path`, read whole, going out under its name; or why it can't be attached: it is no file
/// to read to its end (a folder, or a pipe or device, which would hold those behind it up for good), or
/// it is more than `most` bytes.
fn read_file(path: &Path, most: u64) -> Result<OutgoingAttachment, Unattached> {
    let name = name(path);
    let unreadable = || Unattached::Unreadable(name.clone());
    let too_large = || Unattached::TooLarge(name.clone());
    // Looked at before it is opened: opening a pipe waits for whoever writes to it.
    let found = std::fs::metadata(path).map_err(|_| unreadable())?;
    if found.is_dir() {
        return Err(Unattached::Folder(name));
    }
    if !found.is_file() {
        return Err(unreadable());
    }
    if found.len() > most {
        return Err(too_large());
    }
    let mut data = Vec::new();
    // A file that grew since is read no further than a byte past the most.
    File::open(path).and_then(|file| file.take(most + 1).read_to_end(&mut data)).map_err(|_| unreadable())?;
    if data.len() as u64 > most {
        return Err(too_large());
    }
    Ok(OutgoingAttachment::read(name, data.into()))
}

/// The name a file goes out under: its own, as the composer showed it while it came.
fn name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests;
