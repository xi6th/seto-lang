//! A small scheduler for independent pieces of work with dependencies between some of them.
//!
//! `run` executes the nodes of a dependency graph on a pool of worker threads: a node starts as soon as every
//! node it depends on has finished successfully, and up to `jobs` nodes run at the same time. Everything about
//! the outcome is deterministic, whatever the number of jobs:
//!
//! * `results[i]` is the result of node `i` (`None` when it never ran), so callers print in node order;
//! * a node is started in ascending index order among the nodes that are ready, so with one job the run is the
//!   plain sequential order;
//! * when a node fails, nodes with a higher index are not started any more (the ones already running finish),
//!   while nodes with a lower index still are, so the failure reported is the one with the lowest index, the
//!   same node a sequential run would have stopped at.
//!
//! Nodes should be numbered so that a node's dependencies have lower indices (a topological order); then
//! "the first failure" is also the first in dependency order.
//!
//! `Ordered` prints text produced out of order in index order: a piece is shown as soon as every lower piece has
//! been shown, so output never interleaves and is the same for every job count.

use std::collections::BTreeSet;
use std::sync::{Condvar, Mutex};

/// What happened to every node.
pub struct Outcome<R, E> {
    pub results: Vec<Option<Result<R, E>>>,
}

impl<R, E> Outcome<R, E> {
    /// The lowest-numbered node that failed, with its error.
    pub fn first_failure(&self) -> Option<(usize, &E)> {
        self.results.iter().enumerate().find_map(|(i, r)| match r {
            Some(Err(e)) => Some((i, e)),
            _ => None,
        })
    }
}

/// The number of jobs when none is asked for: one per CPU.
pub fn default_jobs() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

struct State<R, E> {
    waiting: Vec<usize>,
    ready: BTreeSet<usize>,
    running: usize,
    failed: Option<usize>,
    results: Vec<Option<Result<R, E>>>,
}

/// Run `work(i)` for every node `i` of the graph `deps` (`deps[i]` lists the nodes `i` waits for) with at most
/// `jobs` of them running at once. A node whose dependency failed or never ran does not run.
pub fn run<R, E, F>(deps: &[Vec<usize>], jobs: usize, work: F) -> Outcome<R, E>
where
    R: Send,
    E: Send,
    F: Fn(usize) -> Result<R, E> + Sync,
{
    let n = deps.len();
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut waiting = vec![0usize; n];
    for (i, ds) in deps.iter().enumerate() {
        for &d in ds {
            assert!(d < n && d != i, "a node cannot depend on itself or on a node that does not exist");
            dependents[d].push(i);
            waiting[i] += 1;
        }
    }
    let ready: BTreeSet<usize> = (0..n).filter(|&i| waiting[i] == 0).collect();
    let state = Mutex::new(State { waiting, ready, running: 0, failed: None, results: (0..n).map(|_| None).collect() });
    let wake = Condvar::new();

    let worker = || loop {
        let node = {
            let mut s = state.lock().unwrap();
            loop {
                // after a failure only nodes below the failed one still start (they may fail with a lower index)
                let limit = s.failed.unwrap_or(usize::MAX);
                let next = s.ready.iter().next().copied();
                if let Some(i) = next {
                    s.ready.remove(&i);
                    if i < limit {
                        s.running += 1;
                        break Some(i);
                    }
                    continue;
                }
                if s.running == 0 {
                    wake.notify_all();
                    break None;
                }
                s = wake.wait(s).unwrap();
            }
        };
        let Some(i) = node else { return };
        let result = work(i);
        let mut s = state.lock().unwrap();
        s.running -= 1;
        match &result {
            Ok(_) => {
                for &d in &dependents[i] {
                    s.waiting[d] -= 1;
                    if s.waiting[d] == 0 {
                        s.ready.insert(d);
                    }
                }
            }
            Err(_) => s.failed = Some(s.failed.map_or(i, |f| f.min(i))),
        }
        s.results[i] = Some(result);
        wake.notify_all();
    };

    let jobs = jobs.clamp(1, n.max(1));
    if jobs == 1 {
        worker();
    } else {
        std::thread::scope(|scope| {
            for _ in 0..jobs {
                scope.spawn(worker);
            }
        });
    }
    Outcome { results: state.into_inner().unwrap().results }
}

/// Text that arrives out of order and is shown in order.
pub struct Ordered {
    inner: Mutex<(usize, Vec<Option<String>>)>,
}

impl Ordered {
    pub fn new(count: usize) -> Ordered {
        Ordered { inner: Mutex::new((0, vec![None; count])) }
    }

    /// Hand in the text of piece `i`; `show` is called, in index order, for every piece that is now ready.
    pub fn put(&self, i: usize, text: String, mut show: impl FnMut(&str)) {
        let mut g = self.inner.lock().unwrap();
        g.1[i] = Some(text);
        while g.0 < g.1.len() {
            let next = g.0;
            match g.1[next].take() {
                Some(t) => {
                    show(&t);
                    g.0 += 1;
                }
                None => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::time::Duration;

    /// Run a graph recording the order nodes started in and checking that dependencies had finished.
    fn traced(deps: &[Vec<usize>], jobs: usize, fail: &[usize], pause: u64) -> (Outcome<usize, String>, Vec<usize>, usize) {
        let done: Vec<AtomicUsize> = deps.iter().map(|_| AtomicUsize::new(0)).collect();
        let started = Mutex::new(Vec::new());
        let now = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let out = run(deps, jobs, |i| {
            for &d in &deps[i] {
                assert_eq!(done[d].load(SeqCst), 1, "node {i} started before its dependency {d} finished");
            }
            started.lock().unwrap().push(i);
            let c = now.fetch_add(1, SeqCst) + 1;
            peak.fetch_max(c, SeqCst);
            std::thread::sleep(Duration::from_millis(pause));
            now.fetch_sub(1, SeqCst);
            if fail.contains(&i) {
                return Err(format!("node {i} failed"));
            }
            done[i].store(1, SeqCst);
            Ok(i * 10)
        });
        (out, started.into_inner().unwrap(), peak.load(SeqCst))
    }

    fn values(o: &Outcome<usize, String>) -> Vec<Option<usize>> {
        o.results.iter().map(|r| r.as_ref().and_then(|r| r.as_ref().ok().copied())).collect()
    }

    #[test]
    fn diamond_runs_in_dependency_order() {
        // 0 -> 1, 2 -> 3
        let deps = vec![vec![], vec![0], vec![0], vec![1, 2]];
        let (o, order, _) = traced(&deps, 1, &[], 0);
        assert_eq!(order, vec![0, 1, 2, 3]);
        assert_eq!(values(&o), vec![Some(0), Some(10), Some(20), Some(30)]);
        let (o4, order4, peak) = traced(&deps, 4, &[], 30);
        assert_eq!(values(&o4), values(&o));
        assert_eq!(order4[0], 0);
        assert_eq!(order4[3], 3);
        assert_eq!(peak, 2, "the two middle nodes can run together, nothing else can");
    }

    #[test]
    fn chain_never_overlaps() {
        let deps: Vec<Vec<usize>> = (0..6).map(|i| if i == 0 { vec![] } else { vec![i - 1] }).collect();
        let (o, order, peak) = traced(&deps, 8, &[], 5);
        assert_eq!(order, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(peak, 1);
        assert!(o.first_failure().is_none());
    }

    #[test]
    fn wide_fan_out_uses_the_workers() {
        let deps: Vec<Vec<usize>> = vec![vec![]; 24];
        let t = std::time::Instant::now();
        let (o, _, peak) = traced(&deps, 6, &[], 40);
        let took = t.elapsed();
        assert!((2..=6).contains(&peak), "peak {peak}");
        assert!(took < Duration::from_millis(24 * 40 / 2), "ran {took:?}: too close to sequential");
        assert_eq!(values(&o), (0..24).map(|i| Some(i * 10)).collect::<Vec<_>>());
        let (_, order1, peak1) = traced(&deps, 1, &[], 0);
        assert_eq!(peak1, 1);
        assert_eq!(order1, (0..24).collect::<Vec<_>>());
    }

    #[test]
    fn jobs_do_not_change_the_results() {
        // a small layered graph
        let deps = vec![vec![], vec![], vec![0], vec![0, 1], vec![2, 3], vec![1], vec![4, 5]];
        let (base, _, _) = traced(&deps, 1, &[], 0);
        for jobs in [2, 3, 8] {
            let (o, _, _) = traced(&deps, jobs, &[], 3);
            assert_eq!(values(&o), values(&base), "jobs = {jobs}");
        }
    }

    #[test]
    fn a_failure_stops_new_work_and_reports_the_lowest_node() {
        // five independent nodes, then one that needs 1 and 3
        let deps = vec![vec![], vec![], vec![], vec![], vec![], vec![1, 3]];
        for jobs in [1, 2, 5] {
            let (o, order, _) = traced(&deps, jobs, &[1, 3], 20);
            let (i, msg) = o.first_failure().expect("a failure");
            assert_eq!((i, msg.as_str()), (1, "node 1 failed"), "jobs = {jobs}");
            assert!(o.results[5].is_none(), "a dependent of a failed node never runs (jobs = {jobs})");
            assert!(order.contains(&0) && order.contains(&1), "jobs = {jobs}");
        }
        // with one job nothing after the first failure starts
        let (o, order, _) = traced(&deps, 1, &[1], 0);
        assert_eq!(order, vec![0, 1]);
        assert!(o.results[2].is_none() && o.results[3].is_none() && o.results[4].is_none());
    }

    #[test]
    fn a_lower_node_still_runs_after_a_higher_one_failed() {
        // node 0 is slow and fails, node 1 is quick and fails: with two jobs node 1 fails first in time, but the
        // reported failure must be node 0, as in a sequential run
        let deps = vec![vec![], vec![]];
        let out = run(&deps, 2, |i| {
            if i == 0 {
                std::thread::sleep(Duration::from_millis(60));
            }
            Err::<(), _>(format!("node {i} failed"))
        });
        assert_eq!(out.first_failure().map(|(i, e)| (i, e.as_str())), Some((0, "node 0 failed")));
    }

    #[test]
    fn empty_graph_and_more_jobs_than_nodes() {
        let out = run::<(), String, _>(&[], 4, |_| Ok(()));
        assert!(out.results.is_empty());
        let (o, _, _) = traced(&[vec![]], 16, &[], 0);
        assert_eq!(values(&o), vec![Some(0)]);
    }

    #[test]
    fn ordered_output_is_in_index_order() {
        let ord = Ordered::new(4);
        let mut shown = Vec::new();
        ord.put(2, "c".into(), |t| shown.push(t.to_string()));
        ord.put(0, "a".into(), |t| shown.push(t.to_string()));
        assert_eq!(shown, vec!["a"]);
        ord.put(3, "d".into(), |t| shown.push(t.to_string()));
        ord.put(1, "b".into(), |t| shown.push(t.to_string()));
        assert_eq!(shown, vec!["a", "b", "c", "d"]);
    }
}
