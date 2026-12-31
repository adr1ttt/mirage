use std::collections::BTreeMap;
use std::f64::consts::TAU;

use mirage::rng::Rng;

#[derive(Clone, Copy, Debug)]
pub struct Net {
    /// Round trip.
    pub ping_ms: f64,
    pub jitter_ms: f64,
    /// Long-run share of packets lost, `0..=1`.
    pub loss: f64,
    /// How clumped the losses are, `0..=1`. Does not change how many there are.
    pub burst: f64,
}

/// Late packets on real links are a few times the usual jitter, not unbounded.
const MAX_JITTER: f64 = 3.0;

/// Loss correlation between neighbouring packets at `burst = 1`. The average
/// loss run is then twenty times longer than with independent losses.
const MAX_CORRELATION: f64 = 0.95;

/// One direction of a connection.
pub struct Link {
    net: Net,
    rng: Rng,
    dropping: bool,
    sent: u64,
    /// Keyed by arrival time, with the send count to break ties.
    in_flight: BTreeMap<(u64, u64), Vec<u8>>,
}

impl Link {
    pub fn new(net: Net, seed: u64) -> Link {
        let mut rng = Rng::new(seed);
        let dropping = rng.chance(net.loss);
        Link {
            net,
            rng,
            dropping,
            sent: 0,
            in_flight: BTreeMap::new(),
        }
    }

    /// Packets already in flight keep the delay they were sent with.
    pub fn set(&mut self, net: Net) {
        self.net = net;
    }

    pub fn send(&mut self, now_us: u64, packet: Vec<u8>) {
        // Both are drawn for every packet, so packet n meets the same fate on
        // every link with this seed no matter what was sent.
        let delay_ms = self.delay_ms();
        self.step_loss();
        self.sent += 1;
        if !self.dropping {
            let due = now_us + (delay_ms * 1000.0) as u64;
            self.in_flight.insert((due, self.sent), packet);
        }
    }

    /// The next packet that has arrived by `now_us`. Call until it gives `None`.
    pub fn recv(&mut self, now_us: u64) -> Option<Vec<u8>> {
        let next = self.in_flight.first_entry()?;
        (next.key().0 <= now_us).then(|| next.remove())
    }

    /// Half the ping plus half-normal jitter: mostly small, sometimes large,
    /// never faster than the wire.
    fn delay_ms(&mut self) -> f64 {
        let radius = (-2.0 * (1.0 - self.rng.unit()).ln()).sqrt();
        let normal = radius * (TAU * self.rng.unit()).cos();
        self.net.ping_ms / 2.0 + self.net.jitter_ms * normal.abs().min(MAX_JITTER)
    }

    /// Gilbert-Elliott loss: a good state that delivers everything and a bad one
    /// that drops everything. Scaling both switching odds by the same factor makes
    /// the runs longer and leaves the share of time in each state alone.
    fn step_loss(&mut self) {
        let Net { loss, burst, .. } = self.net;
        let switch = 1.0 - MAX_CORRELATION * burst.clamp(0.0, 1.0);
        let roll = self.rng.unit();
        self.dropping = if loss <= 0.0 {
            false
        } else if loss >= 1.0 {
            true
        } else if self.dropping {
            roll >= (1.0 - loss) * switch
        } else {
            roll < loss * switch
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(ping_ms: f64, jitter_ms: f64, loss: f64, burst: f64) -> Net {
        Net {
            ping_ms,
            jitter_ms,
            loss,
            burst,
        }
    }

    /// Sends one numbered packet per millisecond and returns `(number, delay_us)`
    /// in arrival order.
    fn deliveries(net: Net, seed: u64, count: u32) -> Vec<(u32, u64)> {
        let mut link = Link::new(net, seed);
        for n in 0..count {
            link.send(n as u64 * 1000, n.to_le_bytes().to_vec());
        }
        let mut out = Vec::new();
        for now in (0..count as u64 * 1000 + 2_000_000).step_by(100) {
            while let Some(packet) = link.recv(now) {
                let n = u32::from_le_bytes(packet.try_into().unwrap());
                out.push((n, now - n as u64 * 1000));
            }
        }
        out
    }

    fn loss_and_mean_run(net: Net) -> (f64, f64) {
        const COUNT: u32 = 400_000;
        let mut arrived = vec![false; COUNT as usize];
        for (n, _) in deliveries(net, 11, COUNT) {
            arrived[n as usize] = true;
        }
        let lost = arrived.iter().filter(|a| !**a).count() as f64;
        let runs = arrived.windows(2).filter(|w| w[0] && !w[1]).count() as f64;
        (lost / COUNT as f64, lost / runs)
    }

    #[test]
    fn burst_stretches_loss_runs_but_not_the_average() {
        let mut last_run = 0.0;
        for burst in [0.0, 0.5, 1.0] {
            let (loss, run) = loss_and_mean_run(net(0.0, 0.0, 0.2, burst));
            assert!((loss - 0.2).abs() < 0.02, "burst {burst}: lost {loss}");
            let expected = 1.0 / (0.8 * (1.0 - MAX_CORRELATION * burst));
            assert!(
                (run / expected - 1.0).abs() < 0.1,
                "burst {burst}: run {run}"
            );
            assert!(run > last_run);
            last_run = run;
        }
    }

    #[test]
    fn total_and_zero_loss_are_exact() {
        assert_eq!(deliveries(net(10.0, 5.0, 0.0, 1.0), 3, 5000).len(), 5000);
        assert!(deliveries(net(10.0, 5.0, 1.0, 1.0), 3, 5000).is_empty());
    }

    #[test]
    fn delay_starts_at_half_ping_and_jitter_is_its_scale() {
        let delays: Vec<f64> = deliveries(net(80.0, 10.0, 0.0, 0.0), 5, 50_000)
            .iter()
            .map(|(_, us)| *us as f64 / 1000.0)
            .collect();
        assert!(delays.iter().all(|d| (40.0..=70.1).contains(d)));
        let within = delays.iter().filter(|d| **d <= 50.0).count() as f64;
        let share = within / delays.len() as f64;
        assert!((share - 0.683).abs() < 0.02, "{share} within one jitter");
    }

    #[test]
    fn jitter_reorders_and_a_steady_link_does_not() {
        let in_order = |jitter| {
            deliveries(net(40.0, jitter, 0.0, 0.0), 9, 2000)
                .windows(2)
                .all(|w| w[0].0 < w[1].0)
        };
        assert!(in_order(0.0));
        assert!(!in_order(8.0));
    }

    #[test]
    fn the_seed_decides_everything() {
        let bad = net(120.0, 30.0, 0.2, 0.6);
        assert_eq!(deliveries(bad, 42, 3000), deliveries(bad, 42, 3000));
        assert_ne!(deliveries(bad, 42, 3000), deliveries(bad, 43, 3000));
    }

    #[test]
    fn a_new_setting_leaves_packets_in_flight_alone() {
        let mut link = Link::new(net(200.0, 0.0, 0.0, 0.0), 1);
        link.send(0, vec![1]);
        link.set(net(20.0, 0.0, 0.0, 0.0));
        link.send(0, vec![2]);
        assert_eq!(link.recv(9_999), None);
        assert_eq!(link.recv(10_000), Some(vec![2]));
        assert_eq!(link.recv(99_999), None);
        assert_eq!(link.recv(100_000), Some(vec![1]));
    }
}
