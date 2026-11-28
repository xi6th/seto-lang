// Seto runtime, concurrency layer: threads ("tasks"), channels and atomic counters.
//
// Ownership story: a value is owned by exactly one thread. Moving a value into a task or sending
// it through a channel transfers that ownership; nothing else is shared. The only shared things
// are the runtime cores below (channel, atomic), which are reference counted. The Seto classes
// Channel / Mutex / Atomic (library/core/prelude.seto) hold one reference each; `.share()` takes
// another, and their __del__ releases it.
#include <atomic>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <mutex>
#include <pthread.h>
#include <vector>

extern "C" {
long rt_sys_write(long fd, const char *buf, long len);  // runtime/core/sys.seto
void rt_alloc_set_threaded();                           // runtime/core/mem.seto
void rt_drop(void *p);                                  // rt.cpp
}

[[noreturn]] static void fatal_c(const char *msg) {
    rt_sys_write(2, "seto: ", 6);
    rt_sys_write(2, msg, (long)std::strlen(msg));
    rt_sys_write(2, "\n", 1);
    std::exit(1);
}

// Cores (tasks, channels, atomics) that are still alive; reported by SETO_DEBUG_LEAKS.
static std::atomic<long> core_live{0};
extern "C" long rt_conc_live() { return core_live.load(); }

// ---- tasks ------------------------------------------------------------------------------------

struct Task {
    pthread_t th;
    bool joined;
    void *fn;
    long args[6];
};

static std::mutex tasks_mu;
static std::vector<Task *> tasks;

static void *task_main(void *p) {
    Task *t = (Task *)p;
    // The arguments are plain 64-bit words in the C calling convention, like every Seto function.
    ((void (*)(long, long, long, long, long, long))t->fn)(t->args[0], t->args[1], t->args[2], t->args[3], t->args[4], t->args[5]);
    return nullptr;
}

extern "C" {
// Start fn(args...) on a new thread. The arguments come straight off the machine stack, first
// argument pushed first (so reversed in memory), and have been moved into the task.
long rt_spawn(void *fn, long n, const long *rev) {
    if (n > 6) fatal_c("a spawned function takes at most 6 arguments");
    Task *t = new Task();
    t->joined = false;
    t->fn = fn;
    for (long i = 0; i < 6; i++) t->args[i] = i < n ? rev[n - 1 - i] : 0;
    core_live++;
    {
        std::lock_guard<std::mutex> g(tasks_mu);
        tasks.push_back(t);
        rt_alloc_set_threaded();  // from now on the allocator locks its free lists (runtime/core/mem.seto)
        if (pthread_create(&t->th, nullptr, task_main, t) != 0) fatal_c("cannot start a thread");
        return (long)tasks.size();
    }
}

void rt_task_join(long h) {
    Task *t;
    {
        std::lock_guard<std::mutex> g(tasks_mu);
        if (h < 1 || h > (long)tasks.size()) return;
        t = tasks[(size_t)h - 1];
        if (t->joined) return;
        t->joined = true;
    }
    pthread_join(t->th, nullptr);
}

// Called when main finishes: wait for every task that was not joined, then free them. (Tasks
// may start more tasks, so keep going until none is left.)
void rt_wait_all() {
    for (size_t i = 0;; i++) {
        Task *t;
        {
            std::lock_guard<std::mutex> g(tasks_mu);
            if (i >= tasks.size()) break;
            t = tasks[i];
            if (t->joined) continue;
            t->joined = true;
        }
        pthread_join(t->th, nullptr);
    }
    std::lock_guard<std::mutex> g(tasks_mu);
    for (Task *t : tasks) {
        delete t;
        core_live--;
    }
    tasks.clear();
}
}

// ---- channels ---------------------------------------------------------------------------------

struct Chan {
    std::mutex mu;
    std::condition_variable not_empty, not_full;
    std::deque<long> q;
    long cap;      // 0 = unbounded
    bool closed;
    bool heap;     // the words are owned heap pointers (dropped if never received)
    std::atomic<long> refs;
};

static thread_local long last_word = 0;

static void chan_free(Chan *c) {
    if (c->heap)
        for (long w : c->q) rt_drop((void *)w);
    delete c;
    core_live--;
}

extern "C" {
// A new channel, or (handle != 0) one more reference to an existing channel.
long rt_chan_open(long cap, long heap, long handle) {
    if (handle) {
        ((Chan *)handle)->refs++;
        return handle;
    }
    Chan *c = new Chan();
    c->cap = cap;
    c->closed = false;
    c->heap = heap != 0;
    c->refs = 1;
    core_live++;
    return (long)c;
}

void rt_chan_release(long h) {
    Chan *c = (Chan *)h;
    if (--c->refs == 0) chan_free(c);
}

// Send a word (it moves into the channel). Blocks while a bounded channel is full. Returns 0 (and
// drops the value) if the channel is closed.
long rt_chan_send(long h, long w) {
    Chan *c = (Chan *)h;
    std::unique_lock<std::mutex> lk(c->mu);
    while (c->cap > 0 && (long)c->q.size() >= c->cap && !c->closed) c->not_full.wait(lk);
    if (c->closed) {
        lk.unlock();
        if (c->heap) rt_drop((void *)w);
        return 0;
    }
    c->q.push_back(w);
    c->not_empty.notify_one();
    return 1;
}

// Receive into the thread's "last word". Blocks while the channel is empty and open. Returns 0
// when the channel is closed and drained.
long rt_chan_recv(long h) {
    Chan *c = (Chan *)h;
    std::unique_lock<std::mutex> lk(c->mu);
    while (c->q.empty() && !c->closed) c->not_empty.wait(lk);
    if (c->q.empty()) return 0;
    last_word = c->q.front();
    c->q.pop_front();
    c->not_full.notify_one();
    return 1;
}

long rt_chan_try_recv(long h) {
    Chan *c = (Chan *)h;
    std::unique_lock<std::mutex> lk(c->mu);
    if (c->q.empty()) return 0;
    last_word = c->q.front();
    c->q.pop_front();
    c->not_full.notify_one();
    return 1;
}

long rt_chan_word() { return last_word; }

long rt_chan_len(long h) {
    Chan *c = (Chan *)h;
    std::lock_guard<std::mutex> g(c->mu);
    return (long)c->q.size();
}

void rt_chan_close(long h) {
    Chan *c = (Chan *)h;
    std::lock_guard<std::mutex> g(c->mu);
    c->closed = true;
    c->not_empty.notify_all();
    c->not_full.notify_all();
}

long rt_chan_closed(long h) {
    Chan *c = (Chan *)h;
    std::lock_guard<std::mutex> g(c->mu);
    return c->closed;
}
}

// ---- atomic counters ----------------------------------------------------------------------------

struct Atomic {
    std::atomic<long> v;
    std::atomic<long> refs;
};

extern "C" {
long rt_atomic_open(long init, long handle) {
    if (handle) {
        ((Atomic *)handle)->refs++;
        return handle;
    }
    Atomic *a = new Atomic();
    a->v = init;
    a->refs = 1;
    core_live++;
    return (long)a;
}

void rt_atomic_release(long h) {
    Atomic *a = (Atomic *)h;
    if (--a->refs == 0) {
        delete a;
        core_live--;
    }
}

long rt_atomic_add(long h, long n) { return ((Atomic *)h)->v.fetch_add(n) + n; }
long rt_atomic_get(long h) { return ((Atomic *)h)->v.load(); }
}
