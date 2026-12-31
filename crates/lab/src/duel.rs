use std::collections::VecDeque;

use mirage::rng::Rng;
use mirage::{Buttons, Config, Predictor, Rollback, Session, Tick, FRAME_US};
use puck::{Bot, Puck};

use crate::{Link, Net};

const STRIP_LEN: usize = 120;
const SECOND_US: u64 = 1_000_000;

/// A tab that was in the background for a minute should not replay the minute.
const MAX_CATCH_UP_US: u64 = 250_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Lockstep,
    Rollback,
}

/// What one driver step looked like on the viewer's machine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    Clean,
    /// How many frames were replayed.
    Rollback(u8),
    Stall,
}

/// The input delay a well tuned delay-based game would pick for this link: long
/// enough that nearly every packet is there in time, and no longer.
///
/// Two jitters cover 95% of packets. The extra frame is there because the peers'
/// frames are not aligned, so a packet can wait almost a frame to be read.
pub fn lockstep_delay(net: Net) -> u32 {
    let one_way_ms = net.ping_ms / 2.0 + 2.0 * net.jitter_ms;
    (one_way_ms * 1000.0 / FRAME_US as f64).ceil() as u32 + 1
}

struct Peer {
    session: Session<Puck>,
    bot: Bot,
    /// When this peer's own clock next asks for a frame.
    due_us: u64,
    /// Buttons sampled but not taken by the session yet, and since when.
    offered: Option<(Buttons, u64)>,
    /// Frame that will use an accepted sample, and when it was sampled.
    accepted: VecDeque<(u32, u64)>,
    /// Frames simulated over the last second: when, and how old their input was.
    recent: VecDeque<(u64, Option<u64>)>,
}

impl Peer {
    fn new(side: usize, config: Config, bot_seed: u64, first_step_us: u64) -> Peer {
        Peer {
            session: Session::new(Puck::new(), side, config),
            bot: Bot::new(bot_seed, side),
            due_us: first_step_us,
            offered: None,
            accepted: VecDeque::new(),
            recent: VecDeque::new(),
        }
    }

    /// One pass of the loop a real game would run: read the network, read the
    /// controller, simulate, send.
    fn step(&mut self, input: Option<Buttons>, inbox: &mut Link, outbox: &mut Link) -> Tick<Puck> {
        let now = self.due_us;
        while let Some(packet) = inbox.recv(now) {
            self.session.receive(&packet, now);
        }

        let buttons = input.unwrap_or_else(|| match self.offered {
            // The bot decides once per frame, so a stalled frame keeps its choice.
            Some((buttons, _)) => buttons,
            None => self.bot.think(self.session.state()),
        });
        let since = match self.offered {
            Some((waiting, since)) if waiting == buttons => since,
            _ => now,
        };
        self.offered = Some((buttons, since));

        let frame = self.session.frame();
        let tick = self.session.tick(buttons, now);
        if let Tick::Advanced { .. } = tick {
            self.offered = None;
            self.note_frame(frame, since, now);
        }
        while self
            .recent
            .front()
            .is_some_and(|(at, _)| at + SECOND_US <= now)
        {
            self.recent.pop_front();
        }

        outbox.send(now, self.session.packet(now));
        self.due_us += (FRAME_US as f64 / self.session.pace()).round() as u64;
        tick
    }

    fn note_frame(&mut self, frame: u32, sampled_us: u64, now: u64) {
        self.accepted
            .push_back((frame + self.session.input_delay(), sampled_us));
        let mut age = None;
        // After the delay is lowered, older samples can be for the same frame or
        // a later one, so look at all of them.
        self.accepted.retain(|&(used_at, sampled)| {
            if used_at == frame {
                age = Some(now - sampled);
            }
            used_at > frame
        });
        self.recent.push_back((now, age));
    }
}

/// A match between two peers over two simulated links, on a virtual clock.
/// Peer 0 is the viewer. Peer 1 is a bot that only sees its own screen.
pub struct Duel {
    mode: Mode,
    peers: [Peer; 2],
    /// `links[i]` carries packets towards peer `i`.
    links: [Link; 2],
    now_us: u64,
    strip: VecDeque<Cell>,
    rollback: Option<Rollback<Puck>>,
}

impl Duel {
    /// `predictor` only matters in rollback mode, lockstep never guesses.
    pub fn new(mode: Mode, predictor: Predictor, net: Net, seed: u64) -> Duel {
        let config = match mode {
            Mode::Lockstep => Config::lockstep(lockstep_delay(net)),
            Mode::Rollback => Config {
                predictor,
                ..Config::rollback()
            },
        };
        let mut rng = Rng::new(seed);
        let mut next_seed = || (rng.next_u32() as u64) << 32 | rng.next_u32() as u64;
        let bots = [next_seed(), next_seed()];
        let links = [Link::new(net, next_seed()), Link::new(net, next_seed())];
        // Two real machines never start a frame at the same instant.
        let offset = FRAME_US / 4 + next_seed() % (FRAME_US / 2);
        Duel {
            mode,
            peers: [
                Peer::new(0, config.clone(), bots[0], 0),
                Peer::new(1, config, bots[1], offset),
            ],
            links,
            now_us: 0,
            strip: VecDeque::with_capacity(STRIP_LEN),
            rollback: None,
        }
    }

    pub fn set_net(&mut self, net: Net) {
        for link in &mut self.links {
            link.set(net);
        }
        if self.mode == Mode::Lockstep {
            for peer in &mut self.peers {
                peer.session.set_input_delay(lockstep_delay(net));
            }
        }
    }

    /// Runs the match for `dt_us` of virtual time. `None` lets a bot play peer 0.
    /// The size of the steps does not change the outcome, only how often the
    /// input can change.
    pub fn advance(&mut self, dt_us: u64, input: Option<Buttons>) {
        self.now_us += dt_us.min(MAX_CATCH_UP_US);
        loop {
            let next = usize::from(self.peers[1].due_us < self.peers[0].due_us);
            if self.peers[next].due_us > self.now_us {
                return;
            }
            let [to_viewer, to_opponent] = &mut self.links;
            if next == 1 {
                self.peers[1].step(None, to_opponent, to_viewer);
                continue;
            }
            let cell = match self.peers[0].step(input, to_viewer, to_opponent) {
                Tick::Waiting | Tick::Stalled => Cell::Stall,
                Tick::Advanced { rollback: None } => Cell::Clean,
                Tick::Advanced {
                    rollback: Some(rollback),
                } => {
                    let depth = rollback.depth as u8;
                    self.rollback = Some(rollback);
                    Cell::Rollback(depth)
                }
            };
            if self.strip.len() == STRIP_LEN {
                self.strip.pop_front();
            }
            self.strip.push_back(cell);
        }
    }

    pub fn peer(&self, i: usize) -> &Session<Puck> {
        &self.peers[i].session
    }

    /// The viewer's newest rollback since the last call.
    pub fn take_rollback(&mut self) -> Option<Rollback<Puck>> {
        self.rollback.take()
    }

    /// The viewer's last 120 driver steps, oldest first.
    pub fn strip(&self) -> &VecDeque<Cell> {
        &self.strip
    }

    /// Time from sampling the viewer's buttons to the first frame that uses them,
    /// averaged over the last second. In a frozen match it is the age of the
    /// oldest press still waiting.
    pub fn input_lag_ms(&self) -> f32 {
        let viewer = &self.peers[0];
        let ages = viewer.recent.iter().filter_map(|(_, age)| *age);
        let (sum, count) = ages.fold((0, 0), |(sum, count), age| (sum + age, count + 1));
        if count > 0 {
            return sum as f32 / count as f32 / 1000.0;
        }
        let accepted = viewer.accepted.front().map(|(_, since)| *since);
        let waiting = accepted.or(viewer.offered.map(|(_, since)| since));
        waiting.map_or(0.0, |since| (self.now_us - since) as f32 / 1000.0)
    }

    /// Frames the viewer's match advanced over the last virtual second.
    pub fn fps(&self) -> f32 {
        let window = self.now_us.clamp(FRAME_US, SECOND_US);
        self.peers[0].recent.len() as f32 * SECOND_US as f32 / window as f32
    }
}
