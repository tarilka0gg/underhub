//! Charts as GitHub draws them: SVG, made for the very size they are shown at.

use crate::doc::Rgb;
use crate::pages::many;
use std::fmt::Write as _;

pub const BAR: Rgb = [0, 117, 255];
pub const UP: Rgb = [63, 185, 80];
pub const DOWN: Rgb = [248, 81, 73];

#[derive(Clone, Debug)]
pub enum Plot {
    Bars(Vec<i64>),
    /// Up from the middle line, and down from it.
    UpDown(Vec<i64>, Vec<i64>),
    Lines(Vec<(Rgb, Vec<i64>)>),
}

#[derive(Clone, Debug)]
pub struct Chart {
    /// Under each point.
    pub labels: Vec<String>,
    pub plot: Plot,
    /// The value at the top; 0: the largest there is.
    pub top: i64,
    /// What is counted, written at the edge.
    pub word: &'static str,
}

/// A round step that needs at most `n` lines up to `max`.
fn step(max: i64, n: i64) -> i64 {
    let mut ten = 1;
    loop {
        for s in [1, 2, 5] {
            if s * ten * n >= max {
                return s * ten;
            }
        }
        ten *= 10;
    }
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

impl Chart {
    fn ends(&self) -> (i64, i64) {
        let max = |v: &[i64]| v.iter().copied().max().unwrap_or(0);
        let (low, high) = match &self.plot {
            Plot::Bars(v) => (0, max(v)),
            Plot::UpDown(a, z) => (max(z), max(a)),
            Plot::Lines(l) => (0, l.iter().map(|l| max(&l.1)).max().unwrap_or(0)),
        };
        (low, high.max(self.top).max(1))
    }

    /// One line of blocks, where no picture can be shown.
    pub fn words(&self) -> String {
        match &self.plot {
            Plot::Bars(v) | Plot::UpDown(v, _) => crate::pages::repo::bars(v),
            Plot::Lines(l) => l.first().map_or(String::new(), |l| crate::pages::repo::bars(&l.1)),
        }
    }

    pub fn svg(&self, w: u32, h: u32, line: u16) -> String {
        let (low, high) = self.ends();
        let by = step(low + high, 5);
        let (lines_down, lines_up) = ((low + by - 1) / by, (high + by - 1) / by);
        // (a line over the highest bar only when the bar is not near its own)
        let (bottom, top) = (lines_down * by, (lines_up * by).max(1));
        let (w, h, font) = (f64::from(w), f64::from(h), f64::from(line) * 0.62);
        let digits = (0..=lines_up).map(|i| many(i * by).len()).max().unwrap_or(1) as f64;
        let edge = w - digits * font * 0.62 - 10.0 - if self.word.is_empty() { 0.0 } else { font * 1.6 };
        let (above, floor) = (font * 0.7, h - font * 1.9);
        let y = |v: i64| above + (top - v) as f64 / (top + bottom) as f64 * (floor - above);
        let n = self.labels.len().max(1);
        let one = edge / n as f64;
        let x = |i: usize| match self.plot {
            Plot::Lines(_) if n > 1 => 8.0 + (edge - 16.0) * i as f64 / (n - 1) as f64,
            _ => one * (i as f64 + 0.5),
        };
        let mut s = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\"><g font-family=\"sans-serif\" font-size=\"{font:.1}\" fill=\"#9198a1\">"
        );
        for i in -lines_down..=lines_up {
            let at = y(i * by);
            let dash = if i == 0 { "" } else { " stroke-dasharray=\"5 4\"" };
            let _ = write!(s, "<path d=\"M0 {at:.1}H{edge:.1}\" stroke=\"{}\"{dash}/>", if i == 0 { "#656c76" } else { "#30363d" });
            let _ = write!(s, "<text x=\"{:.1}\" y=\"{:.1}\">{}</text>", edge + 8.0, at + font * 0.35, many((i * by).abs()));
        }
        if !self.word.is_empty() {
            let (a, b) = (w - font * 1.1, f64::midpoint(above, floor));
            let _ = write!(s, "<text transform=\"translate({a:.1} {b:.1}) rotate(90)\" text-anchor=\"middle\">{}</text>", self.word);
        }
        let long = self.labels.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f64 * font * 0.6 + font;
        let every = ((long / one).ceil() as usize).max(1);
        for (i, l) in self.labels.iter().enumerate().skip((every - 1) / 2).step_by(every) {
            // (whole at both ends)
            let at = x(i);
            let half = l.chars().count() as f64 * font * 0.3;
            if at - half < 0.0 || at + half > w {
                continue;
            }
            let _ = write!(s, "<path d=\"M{at:.1} {above:.1}V{floor:.1}\" stroke=\"#30363d\" stroke-dasharray=\"5 4\"/>");
            let _ = write!(s, "<text x=\"{at:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{l}</text>", h - font * 0.4);
        }
        s += "</g>";
        let gap = if one > 6.0 { 1.0 } else { 0.0 };
        let mut bar = |i: usize, from: i64, to: i64, c: Rgb| {
            if from != to {
                let (a, z) = (y(to), y(from));
                let _ = write!(
                    s,
                    "<rect x=\"{:.2}\" y=\"{a:.1}\" width=\"{:.2}\" height=\"{:.1}\" rx=\"{}\" fill=\"{}\"/>",
                    one * i as f64 + gap / 2.0,
                    (one - gap).max(0.5),
                    (z - a).max(1.0),
                    gap * 2.0,
                    hex(c)
                );
            }
        };
        match &self.plot {
            Plot::Bars(v) => v.iter().enumerate().for_each(|(i, v)| bar(i, 0, *v, BAR)),
            Plot::UpDown(a, z) => {
                a.iter().enumerate().for_each(|(i, v)| bar(i, 0, *v, UP));
                z.iter().enumerate().for_each(|(i, v)| bar(i, -*v, 0, DOWN));
            }
            Plot::Lines(l) => {
                for (c, v) in l {
                    let to: Vec<String> = v.iter().enumerate().map(|(i, v)| format!("{:.1} {:.1}", x(i), y(*v))).collect();
                    let _ = write!(s, "<path d=\"M{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"2\" stroke-linejoin=\"round\"/>", to.join("L"), hex(*c));
                    for p in &to {
                        let (a, b) = p.split_once(' ').unwrap_or_default();
                        let _ = write!(s, "<circle cx=\"{a}\" cy=\"{b}\" r=\"3.5\" fill=\"{}\"/>", hex(*c));
                    }
                }
            }
        }
        s + "</svg>"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chart_is_drawn() {
        assert_eq!((step(1100, 5), step(4, 5), step(7, 5)), (500, 1, 2));
        let labels: Vec<String> = (1..=4).map(|i| format!("Nov {i}")).collect();
        let c = Chart { labels: labels.clone(), plot: Plot::Bars(vec![0, 5, 10, 2]), top: 0, word: "Contributions" };
        let s = c.svg(400, 200, 20);
        let (i, size) = (crate::svg::draw(&s, |_, _| 1.0).unwrap(), crate::svg::size(&s).unwrap());
        assert_eq!(size, (400, 200));
        let blue = |x: u32, y: u32| i.get_pixel(x, y).0[..3] == BAR;
        assert!(blue(210, 60) && !blue(130, 60) && blue(130, 150) && !blue(40, 150));
        for plot in [Plot::UpDown(vec![9, 0, 3, 1], vec![1, 2, 0, 90]), Plot::Lines(vec![(UP, vec![0, 0, 0, 0])])] {
            let c = Chart { labels: labels.clone(), plot, top: 0, word: "" };
            assert!(crate::svg::draw(&c.svg(400, 200, 20), |_, _| 1.0).is_some());
        }
        assert!(crate::svg::draw(&Chart { labels: vec![], plot: Plot::Bars(vec![]), top: 0, word: "" }.svg(80, 60, 20), |_, _| 1.0).is_some());
    }
}
