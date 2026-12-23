//! Pictures: fetched by a few threads and kept on disk for two weeks. A page
//! needs only their sizes; one is decoded when it is about to be seen, right to
//! the size it has there, and its pixels go once the terminal has them. Those
//! that move (GIF, WebP, SVG) are played while they are to be seen.

use crate::gh::{Client, cache_dir, private_dir};
use image::{AnimationDecoder, RgbaImage};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use underlay::{Frame, Options, Style};

const WORKERS: usize = 4;
const KEEP: Duration = Duration::from_secs(14 * 24 * 3600);
/// No picture is kept larger than this: a screen shows no more.
const MAX: u32 = 1800;
/// Drawn ones kept: mostly without their pixels.
const DRAWN: usize = 16 << 20;

type Queue = Arc<(Mutex<VecDeque<Job>>, Condvar)>;
/// Picture, columns, rows, style, cell size.
pub type Key = (String, u16, u16, Style, (u16, u16));

enum Job {
    /// Fetch it, and see how large it is.
    Look(String),
    Draw(Key),
}

enum Done {
    Look(String, Option<Look>),
    Draw(Key, Option<Drawn>),
}

/// What a page needs to know of a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    size: (u32, u32),
    moves: bool,
}

/// A picture drawn over some cells: its text, and the pixels under it until
/// the terminal has them.
#[derive(Clone)]
pub struct Drawn {
    pub text: Arc<Frame>,
    /// Of the pixels; None for a style that has none.
    pub size: Option<(u32, u32)>,
    pub layer: Option<Arc<RgbaImage>>,
}

impl From<Frame> for Drawn {
    fn from(mut f: Frame) -> Drawn {
        let layer = f.layer.take();
        Drawn { size: layer.as_ref().map(RgbaImage::dimensions), layer: layer.map(Arc::new), text: Arc::new(f) }
    }
}

impl Drawn {
    fn bytes(&self) -> usize {
        self.layer.as_ref().map_or(0, |l| l.as_raw().len()) + self.text.cells.len() * std::mem::size_of::<underlay::Cell>()
    }
}

struct Kept<K, V> {
    map: HashMap<K, (V, usize)>,
    order: VecDeque<K>,
    bytes: usize,
    max: usize,
}

impl<K: Clone + Eq + std::hash::Hash, V: Clone> Kept<K, V> {
    fn new(max: usize) -> Kept<K, V> {
        Kept { map: HashMap::new(), order: VecDeque::new(), bytes: 0, max }
    }

    fn get(&mut self, k: &K) -> Option<V> {
        let v = self.map.get(k).map(|v| v.0.clone())?;
        // (used now: goes last)
        if let Some(i) = self.order.iter().position(|x| x == k)
            && let Some(k) = self.order.remove(i)
        {
            self.order.push_back(k);
        }
        Some(v)
    }

    fn put(&mut self, k: K, v: V, size: usize) {
        self.drop(&k);
        self.map.insert(k.clone(), (v, size));
        self.order.push_back(k);
        self.bytes += size;
        while self.bytes > self.max && self.order.len() > 1 {
            let Some((_, n)) = self.order.pop_front().and_then(|k| self.map.remove(&k)) else { break };
            self.bytes -= n;
        }
    }

    fn drop(&mut self, k: &K) {
        if let Some((_, n)) = self.map.remove(k) {
            self.bytes -= n;
            self.order.retain(|x| x != k);
        }
    }
}

/// One that is played: a thread makes a picture when the one before is shown.
struct Movie {
    next: Receiver<(Drawn, Duration)>,
    /// Asks the thread for one more.
    more: Sender<()>,
    ready: Option<(Drawn, Duration)>,
    now: Option<Drawn>,
    /// The number of this moment among all of all.
    nth: u64,
    due: Instant,
    seen: bool,
    ended: bool,
}

pub struct Pics {
    dir: PathBuf,
    moving: HashSet<String>,
    movies: HashMap<Key, Movie>,
    queue: Queue,
    got: Receiver<Done>,
    asked: HashSet<String>,
    sizes: HashMap<String, (u32, u32)>,
    drawn: Kept<Key, Drawn>,
    /// Being drawn, and which of them the screen last asked for.
    drawing: HashSet<Key>,
    wanted: HashSet<Key>,
}

fn limits() -> image::Limits {
    let mut l = image::Limits::default();
    (l.max_image_width, l.max_image_height, l.max_alloc) = (Some(16_000), Some(16_000), Some(400 << 20));
    l
}

/// The pictures of a WebP that moves.
fn frames(bytes: &[u8]) -> Option<image::Frames<'_>> {
    use image::ImageDecoder as _;
    if bytes.get(8..12) != Some(b"WEBP") {
        return None;
    }
    let mut d = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok().filter(|d| d.has_animation())?;
    d.set_limits(limits()).ok()?;
    Some(d.into_frames())
}

/// Its size and whether it moves, without decoding it.
fn look(bytes: &[u8]) -> Option<Look> {
    if crate::svg::is(bytes) {
        let text = std::str::from_utf8(bytes).ok()?;
        return Some(Look { size: crate::svg::size(text)?, moves: crate::svg::Moving::new(text).moves() });
    }
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    r.limits(limits());
    let (w, h) = r.into_dimensions().ok().filter(|(w, h)| *w > 0 && *h > 0)?;
    let k = (f64::from(MAX) / f64::from(w.max(h))).min(1.0);
    let less = |n: u32| ((f64::from(n) * k) as u32).max(1);
    let moves = if bytes.starts_with(b"GIF8") { second(bytes) } else { frames(bytes).is_some() };
    Some(Look { size: (less(w), less(h)), moves })
}

/// Has this GIF more than one picture?
fn second(bytes: &[u8]) -> bool {
    let mut o = gif::DecodeOptions::new();
    o.skip_frame_decoding(true);
    o.read_info(bytes).is_ok_and(|mut d| (0..2).all(|_| matches!(d.next_frame_info(), Ok(Some(_)))))
}

/// Drawn as `o` says; an SVG as it is in the end (what comes in bit by bit is
/// all there), as fine as the screen.
fn draw(bytes: &[u8], round: bool, style: Style, o: &Options) -> Option<Drawn> {
    let mut image = if crate::svg::is(bytes) {
        let m = crate::svg::Moving::new(std::str::from_utf8(bytes).ok()?);
        crate::svg::draw(&m.at(m.end), |w, h| fits(o, w, h))?
    } else {
        decode(bytes)?
    };
    if round {
        circle(&mut image);
    }
    Some(render(&image, style, o).into())
}

/// How much larger than `w` x `h` a picture is over the cells of `o`.
fn fits(o: &Options, w: f32, h: f32) -> f32 {
    let (cw, ch) = (f32::from(o.cols) * f32::from(o.cell.0), f32::from(o.rows) * f32::from(o.cell.1));
    let most = (o.max_layer_pixels as f32 / (w * h).max(1.0)).sqrt();
    (cw / w).min(ch / h).min(most).min(4096.0 / w.max(h))
}

/// Plays `bytes` drawn as `o` says, for as long as somebody takes the pictures
/// (`next`): one is ready, and the one after it is made when that is shown.
fn play(bytes: &[u8], style: Style, o: &Options, tx: &Sender<(Drawn, Duration)>, next: &Receiver<()>) {
    let send = |i: RgbaImage, d: Duration| {
        let drawn = render(&i, style, o).into();
        drop(i);
        let ok = tx.send((drawn, d)).is_ok();
        crate::wake::wake();
        ok && next.recv().is_ok()
    };
    if crate::svg::is(bytes) {
        let Ok(text) = std::str::from_utf8(bytes) else { return };
        let m = crate::svg::Moving::new(text);
        // (in tenths of a second)
        let (mut t, last) = (0u32, (m.play() * 10.0).ceil() as u32 + 1);
        while t <= last {
            let (now, from) = (m.at(f64::from(t) / 10.0), t);
            while t <= last && (t == from || m.at(f64::from(t) / 10.0) == now) {
                t += 1;
            }
            let Some(i) = crate::svg::draw(&now, |w, h| fits(o, w, h)) else { return };
            // (the end stays)
            if !send(i, if t > last { Duration::ZERO } else { Duration::from_millis(100) * (t - from) }) {
                return;
            }
        }
        return;
    }
    // (as browsers do: one that asks for no time at all gets a tenth of a second)
    let time = |d: Duration| if d < Duration::from_millis(20) { Duration::from_millis(100) } else { d };
    loop {
        let mut any = false;
        if bytes.starts_with(b"GIF8") {
            let Some(mut g) = Gif::new(bytes) else { return };
            while let Some((i, d)) = g.next() {
                if !send(i, time(d)) {
                    return;
                }
                any = true;
            }
        }
        for f in frames(bytes).into_iter().flatten().map_while(Result::ok) {
            let d = Duration::from(f.delay());
            if !send(f.into_buffer(), time(d)) {
                return;
            }
            any = true;
        }
        if !any {
            return;
        }
    }
}

/// A GIF's pictures one after the other, each laid over the last.
struct Gif<'a> {
    from: gif::Decoder<&'a [u8]>,
    canvas: RgbaImage,
}

impl<'a> Gif<'a> {
    fn new(bytes: &'a [u8]) -> Option<Gif<'a>> {
        let mut o = gif::DecodeOptions::new();
        o.set_color_output(gif::ColorOutput::RGBA);
        let from = o.read_info(bytes).ok()?;
        let (w, h) = (u32::from(from.width()), u32::from(from.height()));
        // (as large as `limits` allows)
        (w > 0 && h > 0 && w <= 16_000 && h <= 16_000 && u64::from(w) * u64::from(h) * 4 <= 400 << 20).then(|| Gif { from, canvas: RgbaImage::new(w, h) })
    }

    fn next(&mut self) -> Option<(RgbaImage, Duration)> {
        let f = self.from.read_next_frame().ok()??;
        let (cw, ch) = self.canvas.dimensions();
        let (x, y) = (usize::from(f.left).min(cw as usize), usize::from(f.top).min(ch as usize));
        let (w, h) = (usize::from(f.width).min(cw as usize - x), usize::from(f.height).min(ch as usize - y));
        let (line, from) = (cw as usize * 4, usize::from(f.width) * 4);
        let old = matches!(f.dispose, gif::DisposalMethod::Previous).then(|| self.canvas.clone());
        let part = |row: usize| (y + row) * line + x * 4..(y + row) * line + (x + w) * 4;
        for row in 0..h {
            let canvas: &mut [u8] = &mut self.canvas;
            let to = &mut canvas[part(row)];
            for (p, q) in to.as_chunks_mut::<4>().0.iter_mut().zip(f.buffer[row * from..].as_chunks::<4>().0) {
                if q[3] != 0 {
                    p.copy_from_slice(q);
                }
            }
        }
        let shown = self.canvas.clone();
        match f.dispose {
            gif::DisposalMethod::Background => {
                let canvas: &mut [u8] = &mut self.canvas;
                (0..h).for_each(|row| canvas[part(row)].fill(0));
            }
            gif::DisposalMethod::Previous => self.canvas = old?,
            _ => {}
        }
        Some((shown, Duration::from_millis(u64::from(f.delay) * 10)))
    }
}

/// `from` in another size, by the processor's quick way.
fn scaled(from: &RgbaImage, w: u32, h: u32) -> Option<RgbaImage> {
    use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images::Image, images::ImageRef};
    if from.dimensions() == (w, h) {
        return Some(from.clone());
    }
    let src = ImageRef::new(from.width(), from.height(), from.as_raw(), PixelType::U8x4).ok()?;
    let mut to = Image::new(w, h, PixelType::U8x4);
    let how = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Bilinear));
    Resizer::new().resize(&src, &mut to, &how).ok()?;
    RgbaImage::from_raw(w, h, to.into_vec())
}

/// `underlay::render`, but a picture shown as it is needs none of what the
/// other styles do: it is scaled once and laid in the middle.
fn render(from: &RgbaImage, style: Style, o: &Options) -> Frame {
    let quick = || {
        let (mut cw, mut ch) = (u32::from(o.cell.0.max(1)), u32::from(o.cell.1.max(1)));
        let (cols, rows) = (u32::from(o.cols), u32::from(o.rows));
        while cols * cw * rows * ch > o.max_layer_pixels && cw > 2 && ch > 4 {
            (cw, ch) = (cw * 3 / 4, ch * 3 / 4);
        }
        // (no finer than the picture itself: the terminal scales it up for nothing)
        let k = ((cols * cw) as f32 / from.width() as f32).min((rows * ch) as f32 / from.height() as f32);
        if k > 1.0 {
            let less = |n: u32| ((n as f32 / k).round() as u32).max(1);
            (cw, ch) = (less(cw), less(ch));
        }
        let (w, h) = (cols * cw, rows * ch);
        let k = (w as f32 / from.width() as f32).min(h as f32 / from.height() as f32);
        let (pw, ph) = (((from.width() as f32 * k).round() as u32).clamp(1, w), ((from.height() as f32 * k).round() as u32).clamp(1, h));
        let small = scaled(from, pw, ph)?;
        let layer = if (pw, ph) == (w, h) {
            small
        } else {
            let mut all = vec![0; (w * h * 4) as usize];
            let (x, y) = (((w - pw) / 2) as usize * 4, ((h - ph) / 2) as usize);
            let (line, wide) = (pw as usize * 4, w as usize * 4);
            for (i, row) in small.as_raw().chunks_exact(line).enumerate() {
                let at = (y + i) * wide + x;
                all[at..at + line].copy_from_slice(row);
            }
            RgbaImage::from_raw(w, h, all)?
        };
        Some(Frame { cols: o.cols, rows: o.rows, cells: vec![underlay::Cell::BLANK; (cols * rows) as usize], layer: Some(layer), layer_rows: o.rows })
    };
    let quick = if style == Style::Image && o.cols > 0 && o.rows > 0 && from.width() > 0 && from.height() > 0 { quick() } else { None };
    quick.unwrap_or_else(|| underlay::render(from, style, o))
}

fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    r.limits(limits());
    let img = r.decode().ok()?;
    let img = img.into_rgba8();
    let (w, h) = img.dimensions();
    if w.max(h) <= MAX {
        return Some(img);
    }
    let k = f64::from(MAX) / f64::from(w.max(h));
    scaled(&img, ((f64::from(w) * k) as u32).max(1), ((f64::from(h) * k) as u32).max(1))
}

fn name(src: &str) -> String {
    // (a signed address changes its signature, not its picture)
    let src = src.split("?jwt=").next().unwrap_or(src);
    format!("{:016x}", src.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)))
}

/// People's faces are round (`#round` after the address).
fn circle(i: &mut RgbaImage) {
    let (w, h) = i.dimensions();
    let (r, x0, y0) = (w.min(h) as f32 / 2.0, w as f32 / 2.0, h as f32 / 2.0);
    for (x, y, p) in i.enumerate_pixels_mut() {
        let d = (x as f32 + 0.5 - x0).hypot(y as f32 + 0.5 - y0);
        p.0[3] = (f32::from(p.0[3]) * (r - d + 0.5).clamp(0.0, 1.0)) as u8;
    }
}

/// The picture's file: from the disk, or fetched and kept if it is a picture.
fn file(c: &Client, dir: &std::path::Path, src: &str) -> Option<(Vec<u8>, Look)> {
    let seen = |b: Vec<u8>| look(&b).map(|l| (b, l));
    // (a chart: made here, not fetched)
    if let Some(s) = src.strip_prefix("svg:") {
        return seen(s.as_bytes().to_vec());
    }
    let path = dir.join(name(src));
    if let Some(f) = std::fs::read(&path).ok().and_then(seen) {
        return Some(f);
    }
    let bytes = match src.strip_prefix("api:") {
        Some(p) => c.raw(p, "application/vnd.github.raw+json"),
        None => c.plain(src),
    }
    .ok()?;
    let f = seen(bytes)?;
    let _ = std::fs::write(&path, &f.0);
    Some(f)
}

fn work(c: &Client, dir: &std::path::Path, job: Job) -> Done {
    let split = |src: &str| src.strip_suffix("#round").map_or((src.to_string(), false), |s| (s.to_string(), true));
    match job {
        Job::Look(src) => {
            let (from, round) = split(&src);
            let l = file(c, dir, &from).map(|(_, l)| Look { moves: l.moves && !round, ..l });
            Done::Look(src, l)
        }
        Job::Draw(key) => {
            let (from, round) = split(&key.0);
            let mut o = Options::new(key.1, key.2, key.4);
            o.max_layer_pixels = 3_000_000;
            // (it was looked at before: it is on the disk)
            let kept = std::fs::read(dir.join(name(&from))).ok();
            let d = kept.or_else(|| file(c, dir, &from).map(|f| f.0)).and_then(|b| draw(&b, round, key.3, &o));
            Done::Draw(key, d)
        }
    }
}

fn worker(c: &Client, dir: &std::path::Path, queue: &Queue, tx: &Sender<Done>) {
    loop {
        let job = {
            let mut q = queue.0.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                match q.pop_front() {
                    Some(s) => break s,
                    None => q = queue.1.wait(q).unwrap_or_else(|e| e.into_inner()),
                }
            }
        };
        if tx.send(work(c, dir, job)).is_err() {
            return;
        }
        crate::wake::wake();
    }
}

impl Pics {
    pub fn new(c: &Client) -> Pics {
        let dir: PathBuf = cache_dir().join("pics");
        let _ = private_dir(&dir);
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a > KEEP)) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let queue: Queue = Arc::default();
        let (tx, got) = channel();
        for _ in 0..WORKERS {
            let (c, d, q, t) = (c.clone(), dir.clone(), queue.clone(), tx.clone());
            std::thread::spawn(move || worker(&c, &d, &q, &t));
        }
        Pics {
            dir,
            moving: HashSet::new(),
            movies: HashMap::new(),
            queue,
            got,
            asked: HashSet::new(),
            sizes: HashMap::new(),
            drawn: Kept::new(DRAWN),
            drawing: HashSet::new(),
            wanted: HashSet::new(),
        }
    }

    pub fn want(&mut self, src: &str) {
        if self.asked.insert(src.to_string()) {
            self.ask(Job::Look(src.to_string()), false);
        }
    }

    fn ask(&self, job: Job, now: bool) {
        let mut q = self.queue.0.lock().unwrap_or_else(|e| e.into_inner());
        if now {
            q.push_front(job)
        } else {
            q.push_back(job)
        }
        self.queue.1.notify_one();
    }

    /// Take what has come: whether there was something, and whether the page
    /// must be laid out anew for it.
    pub fn poll(&mut self) -> (bool, bool) {
        let (mut any, mut sizes) = (false, false);
        while let Ok(d) = self.got.try_recv() {
            any = true;
            match d {
                Done::Look(src, Some(l)) => {
                    sizes = true;
                    if l.moves {
                        self.moving.insert(src.clone());
                    }
                    self.sizes.insert(src, l.size);
                }
                Done::Look(_, None) => {}
                Done::Draw(key, d) => {
                    self.drawing.remove(&key);
                    match d {
                        Some(d) => {
                            let n = d.bytes();
                            self.drawn.put(key, d, n);
                        }
                        // no picture after all: its words are shown
                        None => {
                            sizes = true;
                            self.moving.remove(&key.0);
                            self.sizes.remove(&key.0);
                        }
                    }
                }
            }
        }
        (any, sizes)
    }

    pub fn size(&self, src: &str) -> Option<(u32, u32)> {
        self.sizes.get(src).copied()
    }

    /// On to the next picture of what moves: whether something changed, and
    /// when the next is due.
    pub fn play(&mut self) -> (bool, Option<Duration>) {
        let (mut any, mut wait) = (false, None::<Duration>);
        let now = Instant::now();
        for m in self.movies.values_mut() {
            if m.ready.is_none() && !m.ended {
                match m.next.try_recv() {
                    Ok(f) => m.ready = Some(f),
                    Err(TryRecvError::Disconnected) => m.ended = true,
                    Err(TryRecvError::Empty) => {}
                }
            }
            if m.due <= now
                && let Some((f, d)) = m.ready.take()
            {
                m.now = Some(f);
                static NTH: AtomicU64 = AtomicU64::new(1);
                m.nth = NTH.fetch_add(1, Relaxed);
                let _ = m.more.send(());
                // (late by much, after a pause: from now on)
                m.due = if now - m.due > Duration::from_millis(200) { now + d } else { m.due + d };
                any = true;
            }
            // (one that is not ready yet wakes the window itself)
            if !m.ended && m.ready.is_none() {
                match m.next.try_recv() {
                    Ok(f) => m.ready = Some(f),
                    Err(TryRecvError::Disconnected) => m.ended = true,
                    Err(TryRecvError::Empty) => {}
                }
            }
            if m.ready.is_some() {
                let left = m.due.saturating_duration_since(now).max(Duration::from_millis(5));
                wait = Some(wait.map_or(left, |w| w.min(left)));
            }
        }
        (any, wait)
    }

    /// The screen was drawn: what moves and is not on it stops. Its thread ends
    /// when it finds nobody listening. What was scrolled past is not drawn.
    pub fn drawn(&mut self) {
        self.movies.retain(|_, m| std::mem::take(&mut m.seen));
        let wanted = std::mem::take(&mut self.wanted);
        if self.drawing.iter().any(|k| !wanted.contains(k)) {
            let mut q = self.queue.0.lock().unwrap_or_else(|e| e.into_inner());
            q.retain(|j| match j {
                Job::Draw(k) if !wanted.contains(k) => {
                    self.drawing.remove(k);
                    false
                }
                _ => true,
            });
        }
    }

    /// The moment of a picture that moves, and its number; the first asking starts it.
    pub fn moment(&mut self, src: &str, cols: u16, rows: u16, style: Style, cell: (u16, u16)) -> Option<(Drawn, u64)> {
        if !self.moving.contains(src) {
            return None;
        }
        let key = (src.to_string(), cols, rows, style, cell);
        let m = self.movies.entry(key).or_insert_with(|| {
            let ((tx, next), (more, ask)) = (channel(), channel());
            let path = self.dir.join(name(src));
            let mut o = Options::new(cols, rows, cell);
            o.max_layer_pixels = 1_500_000;
            std::thread::spawn(move || {
                if let Ok(b) = std::fs::read(path) {
                    play(&b, style, &o, &tx, &ask);
                }
                drop(tx);
                crate::wake::wake();
            });
            Movie { next, more, ready: None, now: None, nth: 0, due: Instant::now(), seen: true, ended: false }
        });
        m.seen = true;
        m.now.clone().map(|f| (f, m.nth))
    }

    /// The moment shown now of what already plays.
    pub fn now(&self, src: &str, cols: u16, rows: u16, style: Style, cell: (u16, u16)) -> Option<(Drawn, u64)> {
        let m = self.movies.get(&(src.to_string(), cols, rows, style, cell))?;
        m.now.clone().map(|f| (f, m.nth))
    }

    /// Will a first moment of it come by itself?
    pub fn starts(&self, key: &Key) -> bool {
        self.movies.get(key).is_some_and(|m| m.now.is_none() && !m.ended)
    }

    /// The picture drawn over some cells; None until it is.
    pub fn draw(&mut self, key: Key) -> Option<Drawn> {
        let d = self.drawn.get(&key);
        if d.is_none() {
            self.soon(key, true);
        }
        d
    }

    /// It is to be seen now, or if one scrolls on.
    /// Gives it when its pixels are here and not in the terminal yet.
    pub fn soon(&mut self, key: Key, now: bool) -> Option<Drawn> {
        if let Some(d) = self.drawn.map.get(&key).map(|d| &d.0) {
            return d.layer.is_some().then(|| d.clone());
        }
        // (a chart, a face on a card: the page did not ask for its size)
        if !self.sizes.contains_key(&key.0) {
            self.want(&key.0);
        } else if now || !self.moving.contains(&key.0) {
            if self.drawing.insert(key.clone()) {
                self.ask(Job::Draw(key.clone()), now);
            }
            self.wanted.insert(key);
        }
        None
    }

    /// The terminal has its pixels: they need not be here too.
    pub fn sent(&mut self, key: &Key) {
        if let Some(d) = self.movies.get_mut(key).and_then(|m| m.now.as_mut()) {
            d.layer = None;
        }
        if let Some((d, n)) = self.drawn.map.get_mut(key)
            && d.layer.take().is_some()
        {
            let now = d.bytes();
            self.drawn.bytes -= *n - now;
            *n = now;
        }
    }

    /// The terminal has not: it is drawn again.
    pub fn lost(&mut self, key: &Key) {
        self.movies.remove(key);
        self.drawn.drop(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_picture_is_kept_small_and_rubbish_is_none() {
        let mut b = std::io::Cursor::new(Vec::new());
        RgbaImage::new(4000, 100).write_to(&mut b, image::ImageFormat::Png).unwrap();
        assert_eq!(decode(b.get_ref()).unwrap().dimensions(), (1800, 45));
        assert_eq!(look(b.get_ref()), Some(Look { size: (1800, 45), moves: false }));
        assert!(look(b"<svg><g>").is_none() && look(b"hello").is_none());
        assert_eq!(name("https://a/b.png?jwt=1"), name("https://a/b.png?jwt=2"));
    }

    #[test]
    fn a_picture_lies_as_underlay_lays_it() {
        let img = RgbaImage::from_fn(300, 90, |x, y| image::Rgba([(x / 2) as u8, (y * 2) as u8, 90, if x < 30 { 0 } else { 255 }]));
        for (cols, rows, most) in [(60, 30, 3_000_000), (20, 10, 3_000_000), (9, 1, 3_000_000), (40, 12, 20_000)] {
            let mut o = Options::new(cols, rows, (10, 21));
            o.max_layer_pixels = most;
            let (a, b) = (render(&img, Style::Image, &o), underlay::render(&img, Style::Image, &o));
            assert_eq!(a.cells, b.cells);
            let (a, b) = (a.layer.as_ref().unwrap(), b.layer.as_ref().unwrap());
            assert_eq!(a.dimensions(), b.dimensions());
            let off: u64 = a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
            assert!(off / (a.as_raw().len() as u64) < 4, "{cols}x{rows}: {off}");
        }
    }

    #[test]
    fn a_gif_is_played_over_and_over() {
        let mut b = Vec::new();
        {
            let mut e = image::codecs::gif::GifEncoder::new(&mut b);
            for v in [0, 255] {
                let i = RgbaImage::from_pixel(8, 8, image::Rgba([v, v, v, 255]));
                e.encode_frame(image::Frame::from_parts(i, 0, 0, image::Delay::from_numer_denom_ms(50, 1))).unwrap();
            }
        }
        assert!(look(&b).unwrap().moves);
        let ((tx, rx), (more, ask)) = (channel(), channel());
        (0..5).for_each(|_| more.send(()).unwrap());
        std::thread::spawn(move || play(&b, Style::Image, &Options::new(2, 1, (8, 16)), &tx, &ask));
        let got: Vec<_> = (0..5).map(|_| rx.recv().unwrap()).collect();
        assert!(got.iter().all(|g| g.1 == Duration::from_millis(50)));
        let first = |f: &Drawn| f.layer.as_ref().unwrap().pixels().map(|p| u32::from(p.0[0])).max();
        assert!(first(&got[0].0) == first(&got[4].0) && first(&got[0].0) != first(&got[1].0));
    }

    #[test]
    fn a_gif_is_laid_together_as_the_image_library_does() {
        use gif::DisposalMethod::{Any, Background, Keep, Previous};
        let mut b = Vec::new();
        {
            let mut e = gif::Encoder::new(&mut b, 9, 7, &[]).unwrap();
            for (n, how) in [Keep, Previous, Background, Any, Previous, Keep].into_iter().enumerate() {
                let (w, h) = (9 - n as u16, 7 - n as u16);
                let mut px: Vec<u8> =
                    (0..usize::from(w * h)).flat_map(|i| [(i * 40 % 256) as u8, (n * 50) as u8, 9, if i % 3 == 1 { 0 } else { 255 }]).collect();
                let mut f = gif::Frame::from_rgba_speed(w, h, &mut px, 1);
                (f.left, f.top, f.dispose, f.delay) = (n as u16, n as u16, how, 5);
                e.write_frame(&f).unwrap();
            }
        }
        // (and any given in the environment)
        let more = std::env::var("GIFS").into_iter().flat_map(|l| l.split(' ').map(|p| std::fs::read(p).unwrap()).collect::<Vec<_>>());
        for b in [b].into_iter().chain(more) {
            let mut g = Gif::new(&b).unwrap();
            let theirs = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&b)).unwrap().into_frames();
            let mut n = 0;
            for (i, f) in theirs.map(Result::unwrap).enumerate() {
                let (ours, d) = g.next().unwrap();
                assert_eq!(d, Duration::from(f.delay()));
                // (what is not seen may have any colour)
                assert!(ours.pixels().zip(f.buffer().pixels()).all(|(a, b)| a == b || a.0[3] == 0 && b.0[3] == 0), "picture {i}");
                n += 1;
            }
            assert!(n > 1 && g.next().is_none());
        }
    }

    #[test]
    fn one_nobody_asked_for_before_is_drawn_too() {
        let mut p = Pics::new(&Client::new("t", "http://127.0.0.1:9", false));
        let svg = r#"svg:<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20"/></svg>"#;
        let key: Key = (svg.into(), 4, 1, Style::Image, (10, 20));
        for _ in 0..500 {
            if let Some(d) = p.draw(key.clone()) {
                return assert_eq!(d.size, Some((40, 20)));
            }
            p.drawn();
            std::thread::sleep(Duration::from_millis(10));
            p.poll();
        }
        panic!("it never came");
    }

    #[test]
    fn the_least_used_goes_first() {
        let mut k: Kept<u8, u8> = Kept::new(10);
        k.put(1, 0, 4);
        k.put(2, 0, 4);
        assert!(k.get(&1).is_some());
        k.put(3, 0, 4);
        assert!(k.get(&2).is_none() && k.get(&1).is_some() && k.get(&3).is_some());
        k.drop(&1);
        assert!(k.bytes == 4 && k.order == [3]);
    }

    #[test]
    fn an_svg_is_drawn_as_fine_as_the_screen() {
        let s = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10"><rect width="20" height="10" fill="#f00"/></svg>"##;
        assert_eq!(look(s), Some(Look { size: (20, 10), moves: false }));
        let d = draw(s, false, Style::Image, &Options::new(10, 5, (10, 20))).unwrap();
        assert_eq!((d.size, d.text.cells.len(), d.text.layer.is_none()), (Some((100, 100)), 50, true));
        let l = d.layer.unwrap();
        assert_eq!((l.get_pixel(50, 50).0, l.get_pixel(50, 10).0[3]), ([255, 0, 0, 255], 0));
    }
}
