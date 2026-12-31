//! Packet format. Every packet repeats all inputs the other side hasn't
//! acknowledged, so a lost packet costs nothing once the next one lands.

use crate::Buttons;

const MAGIC: u8 = 0xA7;
const HELLO: u8 = 0;
const PLAY: u8 = 1;
/// Longest run of inputs one packet may carry.
pub const MAX_INPUTS: usize = 127;

#[derive(Clone, PartialEq, Debug)]
pub enum Packet {
    Hello { heard: bool, game: u32 },
    Play(Play),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Play {
    /// The sender's current frame.
    pub frame: u32,
    /// First frame the sender still needs from us.
    pub ack: u32,
    pub sent_ms: u16,
    /// Our own timestamp sent back, moved forward by the time the sender held it.
    pub echo_ms: Option<u16>,
    /// How many quarter frames the sender thinks it is ahead.
    pub lead: i8,
    pub check: (u32, u32),
    pub start: u32,
    pub inputs: Vec<Buttons>,
}

pub fn encode(packet: &Packet) -> Vec<u8> {
    let mut out = vec![MAGIC];
    match packet {
        Packet::Hello { heard, game } => {
            out.extend([HELLO, *heard as u8]);
            out.extend(game.to_le_bytes());
        }
        Packet::Play(p) => {
            out.push(PLAY | (p.echo_ms.is_some() as u8) << 1);
            put_varint(&mut out, p.frame);
            put_near(&mut out, p.frame, p.ack);
            out.extend(p.sent_ms.to_le_bytes());
            if let Some(echo) = p.echo_ms {
                out.extend(echo.to_le_bytes());
            }
            out.push(p.lead as u8);
            put_near(&mut out, p.frame, p.check.0);
            out.extend(p.check.1.to_le_bytes());
            put_near(&mut out, p.frame, p.start);
            out.push(p.inputs.len() as u8);
            put_runs(&mut out, &p.inputs);
        }
    }
    let sum = checksum(&out);
    out.extend(sum.to_le_bytes());
    out
}

pub fn decode(bytes: &[u8]) -> Option<Packet> {
    let (body, sum) = bytes.split_at_checked(bytes.len().checked_sub(2)?)?;
    if checksum(body).to_le_bytes() != sum {
        return None;
    }
    let mut r = Reader(body);
    if r.byte()? != MAGIC {
        return None;
    }
    let kind = r.byte()?;
    let packet = if kind == HELLO {
        Packet::Hello {
            heard: r.byte()? != 0,
            game: u32::from_le_bytes(r.array()?),
        }
    } else if kind & !2 == PLAY {
        let frame = r.varint()?;
        let ack = r.near(frame)?;
        let sent_ms = u16::from_le_bytes(r.array()?);
        let echo_ms = if kind & 2 != 0 {
            Some(u16::from_le_bytes(r.array()?))
        } else {
            None
        };
        let lead = r.byte()? as i8;
        let check = (r.near(frame)?, u32::from_le_bytes(r.array()?));
        let start = r.near(frame)?;
        let count = r.byte()? as usize;
        let inputs = r.runs(count)?;
        Packet::Play(Play {
            frame,
            ack,
            sent_ms,
            echo_ms,
            lead,
            check,
            start,
            inputs,
        })
    } else {
        return None;
    };
    r.0.is_empty().then_some(packet)
}

fn checksum(bytes: &[u8]) -> u16 {
    let hash = bytes.iter().fold(0x811c_9dc5u32, |h, &b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    });
    (hash ^ hash >> 16) as u16
}

fn put_varint(out: &mut Vec<u8>, mut n: u32) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// Frame numbers in one packet sit close together, so most fit in a byte as a
/// signed distance from the sender's frame.
fn put_near(out: &mut Vec<u8>, base: u32, n: u32) {
    let d = n.wrapping_sub(base) as i32;
    put_varint(out, ((d << 1) ^ (d >> 31)) as u32);
}

/// Buttons are held for many frames, so store runs of (length, value).
fn put_runs(out: &mut Vec<u8>, inputs: &[Buttons]) {
    for run in inputs.chunk_by(|a, b| a == b) {
        out.push(run.len() as u8);
        put_varint(out, run[0] as u32);
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (&b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(b)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn varint(&mut self) -> Option<u32> {
        let mut n = 0u64;
        for shift in (0..35).step_by(7) {
            let b = self.byte()?;
            n |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                return u32::try_from(n).ok();
            }
        }
        None
    }

    fn near(&mut self, base: u32) -> Option<u32> {
        let z = self.varint()?;
        let d = (z >> 1) as i32 ^ -((z & 1) as i32);
        base.checked_add_signed(d)
    }

    fn runs(&mut self, count: usize) -> Option<Vec<Buttons>> {
        if count > MAX_INPUTS {
            return None;
        }
        let mut inputs = Vec::with_capacity(count);
        while inputs.len() < count {
            let len = self.byte()? as usize;
            let value = Buttons::try_from(self.varint()?).ok()?;
            if len == 0 || inputs.len() + len > count {
                return None;
            }
            inputs.resize(inputs.len() + len, value);
        }
        Some(inputs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    fn sample() -> Packet {
        Packet::Play(Play {
            frame: 70_000,
            ack: 69_991,
            sent_ms: 65_530,
            echo_ms: Some(12),
            lead: -7,
            check: (69_990, 0xdead_beef),
            start: 69_985,
            inputs: vec![1, 1, 1, 9, 9, 0, 0, 0, 0, 0, 32, 32, 0xffff, 1, 1, 1],
        })
    }

    #[test]
    fn packets_survive_the_round_trip() {
        let hello = Packet::Hello {
            heard: true,
            game: 77,
        };
        let first = Packet::Play(Play::default());
        for packet in [sample(), hello, first] {
            assert_eq!(decode(&encode(&packet)), Some(packet));
        }
    }

    #[test]
    fn any_flipped_byte_is_rejected() {
        let good = encode(&sample());
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 0x10;
            assert_eq!(decode(&bad), None, "byte {i}");
        }
    }

    #[test]
    fn garbage_with_a_valid_checksum_never_panics() {
        let mut rng = Rng::new(3);
        for _ in 0..200_000 {
            let len = rng.below(40) as usize;
            let mut bytes: Vec<u8> = (0..len).map(|_| rng.next_u32() as u8).collect();
            bytes.splice(0..0, [MAGIC, PLAY | (rng.below(2) as u8) << 1]);
            let sum = checksum(&bytes);
            bytes.extend(sum.to_le_bytes());
            if let Some(Packet::Play(p)) = decode(&bytes) {
                assert!(p.inputs.len() <= MAX_INPUTS);
            }
        }
    }
}
