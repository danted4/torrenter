//! GitHub and Discord marks for the GUI footer links, drawn from their SVG
//! paths (Simple Icons, CC0, 24×24 view box) without an SVG crate: the path
//! is flattened to polygons and rasterised to a coverage mask, which the GUI
//! uploads as a white texture and tints with the theme colour.

/// Simple Icons `github` (CC0).
pub const GITHUB: &str = "M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12";

/// Simple Icons `discord` (CC0).
pub const DISCORD: &str = "M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z";

const VIEW_BOX: f32 = 24.0;
const CURVE_STEPS: usize = 12;
const SAMPLES: usize = 4;

type Point = [f32; 2];

/// A `size`×`size` coverage mask (0 = clear, 255 = covered), row-major, using
/// the non-zero fill rule like SVG.
pub fn mask(path: &str, size: usize) -> Vec<u8> {
    let edges: Vec<(Point, Point)> = outline(path)
        .iter()
        .flat_map(|ring| {
            ring.iter()
                .zip(ring.iter().cycle().skip(1))
                .map(|(a, b)| (*a, *b))
        })
        .collect();
    let scale = VIEW_BOX / size as f32;
    let mut out = vec![0_u8; size * size];
    for y in 0..size {
        for x in 0..size {
            let mut hits = 0;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = (x as f32 + (sx as f32 + 0.5) / SAMPLES as f32) * scale;
                    let py = (y as f32 + (sy as f32 + 0.5) / SAMPLES as f32) * scale;
                    if winding(&edges, [px, py]) != 0 {
                        hits += 1;
                    }
                }
            }
            out[y * size + x] = (hits * 255 / (SAMPLES * SAMPLES)) as u8;
        }
    }
    out
}

fn winding(edges: &[(Point, Point)], [x, y]: Point) -> i32 {
    let mut wind = 0;
    for &([ax, ay], [bx, by]) in edges {
        let side = (bx - ax) * (y - ay) - (x - ax) * (by - ay);
        if ay <= y && by > y && side > 0.0 {
            wind += 1;
        } else if by <= y && ay > y && side < 0.0 {
            wind -= 1;
        }
    }
    wind
}

/// Closed polygons in view-box units. Supports every path command; curves and
/// arcs are flattened.
fn outline(path: &str) -> Vec<Vec<Point>> {
    let mut reader = Reader {
        bytes: path.as_bytes(),
        at: 0,
    };
    let mut rings: Vec<Vec<Point>> = Vec::new();
    let mut ring: Vec<Point> = Vec::new();
    let mut current = [0.0_f32, 0.0];
    let mut start = current;
    // The last control point, for S / T reflection.
    let mut last_cubic: Option<Point> = None;
    let mut last_quad: Option<Point> = None;
    let mut command = b'M';
    loop {
        reader.skip_separators();
        let Some(&next) = reader.bytes.get(reader.at) else {
            break;
        };
        if next.is_ascii_alphabetic() {
            command = next;
            reader.at += 1;
            if command.eq_ignore_ascii_case(&b'z') {
                if ring.len() > 2 {
                    rings.push(std::mem::take(&mut ring));
                }
                // A drawing command right after Z starts from the old start.
                ring.clear();
                ring.push(start);
                current = start;
                last_cubic = None;
                last_quad = None;
                continue;
            }
        } else if command.eq_ignore_ascii_case(&b'z') {
            // Numbers after Z: malformed; stop rather than loop.
            break;
        }
        let relative = command.is_ascii_lowercase();
        let base = if relative { current } else { [0.0, 0.0] };
        let step = (|| -> Option<()> {
            match command.to_ascii_uppercase() {
                b'M' => {
                    let p = add(base, reader.point()?);
                    if ring.len() > 2 {
                        rings.push(std::mem::take(&mut ring));
                    }
                    ring.clear();
                    ring.push(p);
                    current = p;
                    start = p;
                    // Further pairs after a move are line-tos.
                    command = if relative { b'l' } else { b'L' };
                    last_cubic = None;
                    last_quad = None;
                }
                b'L' => {
                    current = add(base, reader.point()?);
                    ring.push(current);
                    last_cubic = None;
                    last_quad = None;
                }
                b'H' => {
                    let x = reader.number()? + base[0];
                    current = [x, current[1]];
                    ring.push(current);
                    last_cubic = None;
                    last_quad = None;
                }
                b'V' => {
                    let y = reader.number()? + base[1];
                    current = [current[0], y];
                    ring.push(current);
                    last_cubic = None;
                    last_quad = None;
                }
                b'C' | b'S' => {
                    let c1 = if command.eq_ignore_ascii_case(&b'c') {
                        add(base, reader.point()?)
                    } else {
                        last_cubic.map_or(current, |c| reflect(c, current))
                    };
                    let c2 = add(base, reader.point()?);
                    let end = add(base, reader.point()?);
                    cubic(&mut ring, current, c1, c2, end);
                    current = end;
                    last_cubic = Some(c2);
                    last_quad = None;
                }
                b'Q' | b'T' => {
                    let control = if command.eq_ignore_ascii_case(&b'q') {
                        add(base, reader.point()?)
                    } else {
                        last_quad.map_or(current, |c| reflect(c, current))
                    };
                    let end = add(base, reader.point()?);
                    let lift = |p: Point, q: Point| -> Point {
                        [
                            p[0] + (q[0] - p[0]) * 2.0 / 3.0,
                            p[1] + (q[1] - p[1]) * 2.0 / 3.0,
                        ]
                    };
                    cubic(
                        &mut ring,
                        current,
                        lift(current, control),
                        lift(end, control),
                        end,
                    );
                    current = end;
                    last_quad = Some(control);
                    last_cubic = None;
                }
                b'A' => {
                    let rx = reader.number()?;
                    let ry = reader.number()?;
                    let rotation = reader.number()?;
                    let large = reader.flag()?;
                    let sweep = reader.flag()?;
                    let end = add(base, reader.point()?);
                    arc(&mut ring, current, [rx, ry], rotation, large, sweep, end);
                    current = end;
                    last_cubic = None;
                    last_quad = None;
                }
                _ => return None,
            }
            Some(())
        })();
        if step.is_none() {
            break;
        }
    }
    if ring.len() > 2 {
        rings.push(ring);
    }
    rings
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}

fn reflect(control: Point, about: Point) -> Point {
    [2.0 * about[0] - control[0], 2.0 * about[1] - control[1]]
}

fn cubic(ring: &mut Vec<Point>, p0: Point, p1: Point, p2: Point, p3: Point) {
    for step in 1..=CURVE_STEPS {
        let t = step as f32 / CURVE_STEPS as f32;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        ring.push([
            a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
            a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1],
        ]);
    }
}

/// SVG elliptical arc (endpoint form, SVG 1.1 appendix F.6.5) as line steps.
fn arc(
    ring: &mut Vec<Point>,
    from: Point,
    [rx, ry]: [f32; 2],
    rotation_deg: f32,
    large: bool,
    sweep: bool,
    to: Point,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if from == to {
        return;
    }
    if rx == 0.0 || ry == 0.0 {
        ring.push(to);
        return;
    }
    let (sin, cos) = rotation_deg.to_radians().sin_cos();
    let dx = (from[0] - to[0]) / 2.0;
    let dy = (from[1] - to[1]) / 2.0;
    let x1 = cos * dx + sin * dy;
    let y1 = -sin * dx + cos * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut coef = (num / den).max(0.0).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let cx1 = coef * rx * y1 / ry;
    let cy1 = -coef * ry * x1 / rx;
    let cx = cos * cx1 - sin * cy1 + (from[0] + to[0]) / 2.0;
    let cy = sin * cx1 + cos * cy1 + (from[1] + to[1]) / 2.0;
    let angle = |u: Point, v: Point| (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
    let u = [(x1 - cx1) / rx, (y1 - cy1) / ry];
    let v = [(-x1 - cx1) / rx, (-y1 - cy1) / ry];
    let theta = angle([1.0, 0.0], u);
    let mut delta = angle(u, v);
    let tau = std::f32::consts::TAU;
    if !sweep && delta > 0.0 {
        delta -= tau;
    } else if sweep && delta < 0.0 {
        delta += tau;
    }
    let steps = ((delta.abs() / (tau / 32.0)).ceil() as usize).max(1);
    for step in 1..steps {
        let t = theta + delta * step as f32 / steps as f32;
        let (st, ct) = t.sin_cos();
        ring.push([
            cx + rx * ct * cos - ry * st * sin,
            cy + rx * ct * sin + ry * st * cos,
        ]);
    }
    ring.push(to);
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip_separators(&mut self) {
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| b.is_ascii_whitespace() || *b == b',')
        {
            self.at += 1;
        }
    }

    fn point(&mut self) -> Option<Point> {
        Some([self.number()?, self.number()?])
    }

    /// One number in SVG's compact grammar: `-.5.25` is -0.5 then 0.25.
    fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let begin = self.at;
        let mut seen_dot = false;
        let mut seen_digit = false;
        if matches!(self.bytes.get(self.at), Some(b'-' | b'+')) {
            self.at += 1;
        }
        while let Some(&b) = self.bytes.get(self.at) {
            if b.is_ascii_digit() {
                seen_digit = true;
            } else if b == b'.' && !seen_dot {
                seen_dot = true;
            } else {
                break;
            }
            self.at += 1;
        }
        if seen_digit && matches!(self.bytes.get(self.at), Some(b'e' | b'E')) {
            let mark = self.at;
            self.at += 1;
            if matches!(self.bytes.get(self.at), Some(b'-' | b'+')) {
                self.at += 1;
            }
            if self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
                while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
                    self.at += 1;
                }
            } else {
                self.at = mark;
            }
        }
        if !seen_digit {
            self.at = begin;
            return None;
        }
        std::str::from_utf8(&self.bytes[begin..self.at])
            .ok()?
            .parse()
            .ok()
    }

    /// Arc flags are single digits and may touch what follows (`00-.07`).
    fn flag(&mut self) -> Option<bool> {
        self.skip_separators();
        let flag = match self.bytes.get(self.at)? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.at += 1;
        Some(flag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coverage(path: &str, [x, y]: Point) -> u8 {
        const SIZE: usize = 96;
        let mask = mask(path, SIZE);
        let to_px = |v: f32| ((v / VIEW_BOX) * SIZE as f32) as usize;
        mask[to_px(y) * SIZE + to_px(x)]
    }

    #[test]
    fn compact_numbers_and_flags_parse() {
        let mut reader = Reader {
            bytes: b"-.6.113-1e1,2 00-.07",
            at: 0,
        };
        assert_eq!(reader.number(), Some(-0.6));
        assert_eq!(reader.number(), Some(0.113));
        assert_eq!(reader.number(), Some(-10.0));
        assert_eq!(reader.number(), Some(2.0));
        assert_eq!(reader.flag(), Some(false));
        assert_eq!(reader.flag(), Some(false));
        assert_eq!(reader.number(), Some(-0.07));
        assert_eq!(reader.number(), None);
    }

    #[test]
    fn a_square_with_a_reversed_hole_is_a_frame() {
        let frame = "M2 2H22V22H2ZM8 8V16H16V8Z";
        assert_eq!(coverage(frame, [4.0, 4.0]), 255);
        assert_eq!(coverage(frame, [12.0, 12.0]), 0, "the hole");
        assert_eq!(coverage(frame, [23.5, 23.5]), 0, "outside");
    }

    #[test]
    fn a_half_circle_arc_bulges_the_right_way() {
        // From (2,12) to (22,12) with radius 10, sweep 1: the upper half (y < 12).
        let dome = "M2 12A10 10 0 0 1 22 12Z";
        assert_eq!(coverage(dome, [12.0, 4.0]), 255);
        assert_eq!(coverage(dome, [12.0, 18.0]), 0);
    }

    #[test]
    fn line_commands_absolute_and_relative_draw_the_same_square() {
        let square = mask("M4 4L20 4L20 20L4 20Z", 48);
        assert_eq!(mask("M4 4H20V20H4Z", 48), square);
        assert_eq!(mask("m4 4l16 0l0 16l-16 0z", 48), square);
        assert_eq!(mask("M4 4h16v16h-16z", 48), square);
        assert_eq!(
            mask("M4 4 20 4 20 20 4 20Z", 48),
            square,
            "implicit L after M"
        );
    }

    #[test]
    fn a_command_right_after_z_starts_from_the_subpath_start() {
        // After Z the pen is back at (4,4); this second triangle needs it.
        let two = "M4 4H12V12ZL20 4V12Z";
        assert_eq!(coverage(two, [10.0, 6.0]), 255);
        assert_eq!(
            coverage(two, [18.0, 6.0]),
            255,
            "second triangle kept its first vertex"
        );
    }

    #[test]
    fn quadratic_and_smooth_curves_bulge_where_their_controls_pull() {
        let hump = "M2 12Q12 -8 22 12Z";
        assert_eq!(coverage(hump, [12.0, 6.0]), 255);
        assert_eq!(coverage(hump, [12.0, 14.0]), 0);
        // T reflects the last control: up over the first half, down over the second.
        let wave = "M2 12Q7 2 12 12T22 12Z";
        assert_eq!(coverage(wave, [7.0, 9.0]), 255);
        assert_eq!(coverage(wave, [17.0, 15.0]), 255);
        assert_eq!(coverage(wave, [7.0, 15.0]), 0);
        // S reflects the last cubic control the same way.
        let curl = "M2 12C2 2 12 2 12 12S22 22 22 12Z";
        assert_eq!(coverage(curl, [7.0, 8.0]), 255);
        assert_eq!(coverage(curl, [17.0, 16.0]), 255);
        assert_eq!(coverage(curl, [7.0, 16.0]), 0);
    }

    #[test]
    fn the_github_mark_is_a_disc_with_the_cat_cut_out() {
        assert_eq!(coverage(GITHUB, [12.0, 1.5]), 255, "the ring");
        assert_eq!(coverage(GITHUB, [12.0, 10.0]), 0, "the cat's head");
        assert_eq!(coverage(GITHUB, [0.5, 0.5]), 0, "outside the disc");
    }

    #[test]
    fn the_discord_mark_has_open_eyes() {
        assert_eq!(coverage(DISCORD, [12.0, 8.0]), 255, "the face");
        assert_eq!(coverage(DISCORD, [8.0, 12.9]), 0, "left eye");
        assert_eq!(coverage(DISCORD, [16.0, 12.9]), 0, "right eye");
        assert_eq!(coverage(DISCORD, [12.0, 23.5]), 0, "below the mark");
    }
}
