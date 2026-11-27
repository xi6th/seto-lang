// dict runtime: included at the end of stdlib_rt.cpp (one translation unit with rt.cpp).
//
// A hash map that remembers insertion order (like Python's). Keys are integers, bools or strings.
// The dict owns its keys and values (heap ones are dropped with it); lookups borrow the key.

enum : long { K_DICT = 40, T_DICT = 40 };

struct DictImpl {
    std::vector<long> keys, vals;
    std::vector<char> alive;
    std::vector<long> table;  // -1 empty, -2 deleted, otherwise an entry index
    long live = 0;
};
struct Dict { long rc; long kind; long len; long ktag; long vtag; DictImpl *d; };

static uint64_t mix64(uint64_t x) {
    x ^= x >> 33;
    x *= 0xff51afd7ed558ccdULL;
    x ^= x >> 33;
    x *= 0xc4ceb9fe1a85ec53ULL;
    x ^= x >> 33;
    return x;
}

static uint64_t hash_key(long tag, long v) {
    if (tag == T_STR) {
        const Str *s = (const Str *)v;
        uint64_t h = 1469598103934665603ULL;
        for (long i = 0; i < s->len; i++) h = (h ^ (unsigned char)s->data[i]) * 1099511628211ULL;
        return mix64(h);
    }
    return mix64((uint64_t)v);
}

static long dict_find(const Dict *d, long key) {
    const DictImpl *m = d->d;
    if (m->table.empty()) return -1;
    size_t mask = m->table.size() - 1, h = hash_key(d->ktag, key) & mask;
    for (;;) {
        long e = m->table[h];
        if (e == -1) return -1;
        if (e >= 0 && val_eq(d->ktag, m->keys[(size_t)e], key)) return e;
        h = (h + 1) & mask;
    }
}

// Drop the dead entries and size the table for at least `want` entries.
static void dict_rebuild(Dict *d, size_t want) {
    DictImpl *m = d->d;
    std::vector<long> k2, v2;
    for (size_t i = 0; i < m->keys.size(); i++)
        if (m->alive[i]) { k2.push_back(m->keys[i]); v2.push_back(m->vals[i]); }
    m->keys.swap(k2);
    m->vals.swap(v2);
    m->alive.assign(m->keys.size(), 1);
    size_t cap = 8;
    while (cap < want * 4) cap *= 2;
    m->table.assign(cap, -1);
    for (size_t i = 0; i < m->keys.size(); i++) {
        size_t h = hash_key(d->ktag, m->keys[i]) & (cap - 1);
        while (m->table[h] != -1) h = (h + 1) & (cap - 1);
        m->table[h] = (long)i;
    }
}

static void dict_insert_new(Dict *d, long key, long val) {  // takes ownership of key and val
    DictImpl *m = d->d;
    if ((m->keys.size() + 1) * 2 > m->table.size()) dict_rebuild(d, (size_t)m->live + 1);
    size_t mask = m->table.size() - 1, h = hash_key(d->ktag, key) & mask;
    while (m->table[h] >= 0) h = (h + 1) & mask;
    m->table[h] = (long)m->keys.size();
    m->keys.push_back(key);
    m->vals.push_back(val);
    m->alive.push_back(1);
    m->live++;
    d->len = m->live;
}

static Dict *dict_alloc(long ktag, long vtag) {
    Dict *d = (Dict *)std::malloc(sizeof(Dict));
    if (!d) fatal("out of memory");
    d->rc = 1;
    d->kind = K_DICT;
    d->len = 0;
    d->ktag = ktag;
    d->vtag = vtag;
    d->d = new DictImpl();
    live_objects++;
    return d;
}

static void dict_repr(std::string &out, const Dict *d) {
    out += '{';
    bool first = true;
    for (size_t i = 0; i < d->d->keys.size(); i++) {
        if (!d->d->alive[i]) continue;
        if (!first) out += ", ";
        first = false;
        repr_val(out, d->ktag, d->d->keys[i]);
        out += ": ";
        repr_val(out, d->vtag, d->d->vals[i]);
    }
    out += '}';
}

static Dict *dict_clone(const Dict *d) {
    Dict *r = dict_alloc(d->ktag, d->vtag);
    for (size_t i = 0; i < d->d->keys.size(); i++)
        if (d->d->alive[i]) dict_insert_new(r, clone_val(d->ktag, d->d->keys[i]), clone_val(d->vtag, d->d->vals[i]));
    return r;
}

static bool dict_eq(const Dict *a, const Dict *b) {
    if (a->len != b->len) return false;
    for (size_t i = 0; i < a->d->keys.size(); i++) {
        if (!a->d->alive[i]) continue;
        long e = dict_find(b, a->d->keys[i]);
        if (e < 0 || !val_eq(a->vtag, a->d->vals[i], b->d->vals[(size_t)e])) return false;
    }
    return true;
}

static void dict_clear_all(Dict *d) {
    DictImpl *m = d->d;
    for (size_t i = 0; i < m->keys.size(); i++) {
        if (!m->alive[i]) continue;
        if (tag_heap(d->ktag)) rt_drop((void *)m->keys[i]);
        if (tag_heap(d->vtag)) rt_drop((void *)m->vals[i]);
    }
    m->keys.clear();
    m->vals.clear();
    m->alive.clear();
    m->table.clear();
    m->live = 0;
    d->len = 0;
}

extern "C" {
// A literal {k: v, ...}: 2n owned words laid out in REVERSE on the stack (see rt_list_from_rev).
Dict *rt_dict_from_rev(long n, long ktag, long vtag, const long *rev) {
    Dict *d = dict_alloc(ktag, vtag);
    for (long j = 0; j < n; j++) {
        long key = rev[2 * n - 1 - 2 * j], val = rev[2 * n - 2 - 2 * j];
        long e = dict_find(d, key);
        if (e >= 0) {  // a repeated key: the later value wins
            if (tag_heap(ktag)) rt_drop((void *)key);
            if (tag_heap(vtag)) rt_drop((void *)d->d->vals[(size_t)e]);
            d->d->vals[(size_t)e] = val;
        } else {
            dict_insert_new(d, key, val);
        }
    }
    return d;
}

long rt_dict_len(Dict *d) { return d->len; }

long rt_dict_has(Dict *d, long key) { return dict_find(d, key) >= 0; }

long rt_dict_get(Dict *d, long key, long line) {  // a borrowed value
    long e = dict_find(d, key);
    if (e < 0) {
        std::string m = "key not found: ";
        repr_val(m, d->ktag, key);
        fatal_at(line, m.c_str());
    }
    return d->d->vals[(size_t)e];
}

// d[key] = val: the key is borrowed (copied when new), the value moves in
void rt_dict_set(Dict *d, long key, long val, long) {
    long e = dict_find(d, key);
    if (e >= 0) {
        if (tag_heap(d->vtag)) rt_drop((void *)d->d->vals[(size_t)e]);
        d->d->vals[(size_t)e] = val;
    } else {
        dict_insert_new(d, clone_val(d->ktag, key), val);
    }
}

// Remove the entry and hand its value to the caller (the key is dropped).
long rt_dict_take(Dict *d, long key, long line) {
    long e = dict_find(d, key);
    if (e < 0) fatal_at(line, "key not found");
    DictImpl *m = d->d;
    size_t mask = m->table.size() - 1, h = hash_key(d->ktag, key) & mask;
    while (m->table[h] != e) h = (h + 1) & mask;
    m->table[h] = -2;
    long v = m->vals[(size_t)e];
    if (tag_heap(d->ktag)) rt_drop((void *)m->keys[(size_t)e]);
    m->alive[(size_t)e] = 0;
    m->live--;
    d->len = m->live;
    return v;
}

List *rt_dict_keys(Dict *d) {
    List *l = list_alloc(d->len, d->ktag);
    for (size_t i = 0; i < d->d->keys.size(); i++)
        if (d->d->alive[i]) list_push(l, clone_val(d->ktag, d->d->keys[i]));
    return l;
}

List *rt_dict_values(Dict *d) {
    List *l = list_alloc(d->len, d->vtag);
    for (size_t i = 0; i < d->d->keys.size(); i++)
        if (d->d->alive[i]) list_push(l, clone_val(d->vtag, d->d->vals[i]));
    return l;
}

void rt_dict_clear(Dict *d) { dict_clear_all(d); }
Dict *rt_dict_clone(Dict *d) { return dict_clone(d); }
long rt_dict_eq(Dict *a, Dict *b) { return dict_eq(a, b); }

void rt_write_dict(Dict *d) {
    std::string s;
    dict_repr(s, d);
    rt_sys_write(1, s.data(), (long)s.size());
}

void rt_print_dict(Dict *d) {
    std::string s;
    dict_repr(s, d);
    s += '\n';
    rt_sys_write(1, s.data(), (long)s.size());
}

Str *rt_str_from_dict(Dict *d) {
    std::string s;
    dict_repr(s, d);
    return mkstr(s.data(), (long)s.size());
}
}

// ---- the core runtime's hooks for heap types it does not know
static void ext_drop(void *obj) {
    Obj *o = (Obj *)obj;
    if (o->kind == K_DICT) {
        Dict *d = (Dict *)o;
        dict_clear_all(d);
        delete d->d;
    }
}

static long ext_clone(long tag, long v) { return tag == T_DICT ? (long)dict_clone((const Dict *)v) : v; }
static bool ext_eq(long tag, long a, long b) { return tag == T_DICT ? dict_eq((const Dict *)a, (const Dict *)b) : a == b; }
static void ext_repr(std::string &out, long tag, long v) {
    if (tag == T_DICT) dict_repr(out, (const Dict *)v);
}
