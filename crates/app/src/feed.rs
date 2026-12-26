//! The thread that looks at the machine again and again and tells the window.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

use futures::channel::mpsc::UnboundedSender;

use crate::prefs;
use crate::sys::perf::{CpuFacts, Machine, MemoryFacts, Sampler, cpu_facts, memory_facts};
use crate::sys::procs::{self, Proc};
use crate::sys::services::{self, Service};
use crate::sys::users::{self, User};
use crate::sys::info;

pub struct Shot {
    pub procs: Vec<Proc>,
    pub machine: Machine,
    pub services: Vec<Service>,
    pub users: Vec<User>,
}

pub enum News {
    Facts(Box<(CpuFacts, MemoryFacts)>),
    Shot(Box<Shot>),
    /// Pictures of programs that were not known before.
    Icons,
}

pub struct Feed(Sender<()>);

impl Feed {
    pub fn start(to: UnboundedSender<News>) -> Feed {
        let (ask, asked) = channel();
        std::thread::spawn(move || {
            let _ = to.unbounded_send(News::Facts(Box::new((cpu_facts(), memory_facts()))));
            let (mut sampler, mut procs, mut services) = (Sampler::new(), procs::Looker::default(), services::Looker::default());
            // (rates need two looks: the second one comes soon)
            let mut first = true;
            loop {
                let (machine, gpu) = sampler.look();
                let all = procs.look(&gpu);
                let paths: Vec<_> = all.iter().map(|p| p.still.clone()).collect();
                if to.unbounded_send(News::Shot(Box::new(Shot { procs: all, machine, services: services.look(), users: users::list() }))).is_err() {
                    return;
                }
                let mut new = false;
                for s in paths {
                    new |= info::load_icon(&s.path);
                }
                if new {
                    let _ = to.unbounded_send(News::Icons);
                }
                let wait = if first { 300 } else { prefs::get().speed as u64 };
                first = false;
                let end = if wait == 0 { asked.recv().is_err() } else { asked.recv_timeout(Duration::from_millis(wait)) == Err(RecvTimeoutError::Disconnected) };
                if end {
                    return;
                }
            }
        });
        Feed(ask)
    }

    /// Looks again at once.
    pub fn now(&self) {
        let _ = self.0.send(());
    }
}
