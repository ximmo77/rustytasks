//! Which processes belong together, like in Windows' own list: a program and the helpers it started from its own folder.

use std::collections::HashMap;

use crate::sys::procs::{Kind, Proc};

pub struct Group {
    pub kind: Kind,
    /// Places in the process list; the first one leads.
    pub members: Vec<usize>,
}

fn folder(path: &str) -> &str {
    path.rsplit_once('\\').map_or("", |x| x.0)
}

fn together(parent: &Proc, child: &Proc) -> bool {
    let (a, b) = (parent.still.path.to_lowercase(), child.still.path.to_lowercase());
    let windows = a.starts_with(r"c:\windows\");
    !a.is_empty() && parent.kind != Kind::Windows && (a == b || !windows && !folder(&a).is_empty() && (folder(&b) == folder(&a) || b.starts_with(&format!(r"{}\", folder(&a)))))
}

pub fn build(all: &[Proc]) -> Vec<Group> {
    let at: HashMap<u32, usize> = all.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    let lead = |mut i: usize| {
        for _ in 0..64 {
            // (a number may have gone to a younger process: that is no parent)
            match at.get(&all[i].parent) {
                Some(&p) if p != i && all[p].start <= all[i].start && together(&all[p], &all[i]) => i = p,
                _ => break,
            }
        }
        i
    };
    let mut out: Vec<Group> = Vec::new();
    let mut place: HashMap<usize, usize> = HashMap::new();
    for (i, p) in all.iter().enumerate().filter(|x| x.1.pid != 0) {
        let l = lead(i);
        let g = *place.entry(l).or_insert_with(|| {
            out.push(Group { kind: all[l].kind, members: vec![l] });
            out.len() - 1
        });
        if i != l {
            out[g].members.push(i);
        }
        if p.kind == Kind::App {
            out[g].kind = Kind::App;
        }
    }
    out
}

/// The process and everything it started, itself first.
pub fn tree(all: &[Proc], pid: u32) -> Vec<(u32, u64)> {
    let Some(first) = all.iter().find(|p| p.pid == pid) else { return Vec::new() };
    let mut out = vec![(first.pid, first.start)];
    let mut n = 0;
    while n < out.len() {
        let (pid, start) = out[n];
        for p in all.iter().filter(|p| p.parent == pid && p.start >= start && p.pid != pid) {
            if !out.contains(&(p.pid, p.start)) {
                out.push((p.pid, p.start));
            }
        }
        n += 1;
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::sys::procs::Still;
    use std::sync::Arc;

    pub fn proc(pid: u32, parent: u32, start: u64, path: &str, kind: Kind) -> Proc {
        let still = Arc::new(Still { path: path.into(), exe: path.rsplit('\\').next().unwrap().into(), description: path.into(), ..Still::default() });
        Proc { pid, parent, start, session: 1, threads: 1, handles: 1, cpu_time: 0, memory: 0, working_set: 0, commit: 0, priority: 8, suspended: false, eco: false, windows: Vec::new(), kind, still, cpu: 0., disk: 0., net: 0., gpu: 0., gpu_engine: String::new(), gpu_memory: 0 }
    }

    #[test]
    fn helpers_join_their_program() {
        let all = [
            proc(20, 10, 2, r"C:\P\app\bin\helper.exe", Kind::Background),
            proc(10, 5, 1, r"C:\P\app\app.exe", Kind::App),
            proc(5, 0, 0, r"C:\Windows\explorer.exe", Kind::Windows),
            // its parent's number was given anew: older than that process
            proc(30, 10, 0, r"C:\P\app\app.exe", Kind::Background),
            proc(40, 5, 3, r"C:\Windows\notepad.exe", Kind::App),
        ];
        let g = build(&all);
        let of = |pid: u32| g.iter().find(|g| g.members.iter().any(|m| all[*m].pid == pid)).unwrap();
        assert_eq!(g.len(), 4);
        assert_eq!(of(20).members, [1, 0]);
        assert_eq!((of(20).kind, of(30).kind), (Kind::App, Kind::Background));
        assert_eq!(of(40).members.len(), 1);
    }

    #[test]
    fn trees() {
        let all = [proc(1, 9, 1, "a", Kind::App), proc(2, 1, 2, "b", Kind::App), proc(3, 2, 3, "c", Kind::App), proc(4, 1, 0, "old", Kind::App)];
        assert_eq!(tree(&all, 1), [(1, 1), (2, 2), (3, 3)]);
        assert!(tree(&all, 77).is_empty());
    }
}
