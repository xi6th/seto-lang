#!/usr/bin/env python3
"""Local servers for the network tests (tests/run.sh starts this once and stops it at the end).

Everything listens on the loopback interface only. The script prints shell `export` lines on stdout,
then the line READY, and serves until it is killed:

  SETO_NET_OPEN     a TCP port that accepts connections (IPv4)
  SETO_NET_OPEN6    the same on ::1 (only when the machine has IPv6 loopback)
  SETO_NET_CLOSED   a TCP port nothing listens on: connections are refused
  SETO_NET_HANG     a TCP port whose accept queue is full: connections neither succeed nor fail
  SETO_HOSTS        a hosts file (names -> 127.0.0.1 / ::1) for the resolver's SETO_HOSTS hook
  SETO_RESOLV_CONF  a resolv.conf with two fake nameservers (127.0.0.1:PORT) for SETO_RESOLV_CONF

The fake nameservers (UDP and TCP on one port each) answer from the zone below; they exist to exercise
what a real resolver meets: CNAME chains, compression pointers, NXDOMAIN and NODATA, truncation with a TCP
retry, a dropped query (the retry), SERVFAIL (the next nameserver), an answer with the wrong id first, and
an AAAA query that is never answered (it must not be sent when the A address already connected).
"""
import os
import select
import socket
import struct
import sys
import tempfile
import threading
import time

A, CNAME, AAAA = 1, 5, 28

# name -> list of (type, data). A name that is not here does not exist (NXDOMAIN); a name with no record of
# the asked type is NODATA.
ZONE = {
    "web.test": [(A, "127.0.0.1")],
    "alias.test": [(CNAME, "web.test")],
    "chain.test": [(CNAME, "alias.test")],
    "cnameonly.test": [(CNAME, "web.test")],     # the answer holds only the CNAME: the client must ask again
    "v6.test": [(AAAA, "::1")],
    "both.test": [(A, "127.0.0.2"), (AAAA, "::1")],  # nothing listens on 127.0.0.2: the AAAA address is the one
    "two.test": [(A, "127.0.0.3"), (A, "127.0.0.1")],  # the first address refuses, the second accepts
    "trunc.test": [(A, "127.0.0.1")],            # over UDP: truncated; over TCP: the answer
    "junk.test": [(A, "127.0.0.1")],             # a reply with the wrong id comes first
    "slowaaaa.test": [(A, "127.0.0.1")],         # AAAA queries are never answered
    "servfail.test": [(A, "127.0.0.1")],         # SERVFAIL from the first nameserver
    "svc.lab.test": [(A, "127.0.0.1")],          # found through the search domain lab.test
    "a.b.lab.test": [(A, "127.0.0.1")],          # "a.b" is tried as it is, then with the search domain
    "long.test": [(A, "127.0.0.1")],
    "empty.test": [],                             # exists, has no records
}

# Hostile answers (raw bytes), for names starting with "evil-": a client must neither hang nor overflow.
EVIL = ("evil-ptrloop.test", "evil-short.test", "evil-badlen.test", "evil-longcname.test", "evil-manya.test",
        "evil-cnameloop.test", "evil-ancount.test")


# Wildcard zones: LABEL.flaky.test and LABEL.retry.test (a test makes a fresh LABEL, since the drops below
# count the queries per name).
WILD = {
    "flaky.test": [(A, "127.0.0.1")],            # the first nameserver drops the first UDP query: the next one answers
    "retry.test": [(A, "127.0.0.1")],            # both nameservers drop the first query: the second attempt works
}


def lookup(name):
    if name in ZONE:
        return ZONE[name]
    for suffix, recs in WILD.items():
        if name.endswith("." + suffix):
            return recs
    return None


def encode_name(name, comp, base):
    """Wire form of a name; comp maps a suffix to its offset so repeated suffixes become pointers."""
    out = b""
    labels = name.split(".") if name else []
    for i in range(len(labels)):
        suffix = ".".join(labels[i:])
        if suffix in comp:
            return out + struct.pack(">H", 0xC000 | comp[suffix])
        comp[suffix] = base + len(out)
        out += bytes([len(labels[i])]) + labels[i].encode()
    return out + b"\0"


def parse_query(data):
    if len(data) < 17:
        return None
    qid, flags, qd = struct.unpack(">HHH", data[:6])
    pos = 12
    labels = []
    while data[pos] != 0:
        n = data[pos]
        labels.append(data[pos + 1:pos + 1 + n].decode())
        pos += n + 1
    pos += 1
    qtype, qclass = struct.unpack(">HH", data[pos:pos + 4])
    return qid, ".".join(labels).lower(), qtype, data[12:pos + 4]


def rdata(rtype, value, comp, base):
    if rtype == A:
        return socket.inet_aton(value)
    if rtype == AAAA:
        return socket.inet_pton(socket.AF_INET6, value)
    return encode_name(value, comp, base)


def build_answer(qid, qname, qtype, question, rcode=0, tc=False, records=None):
    flags = 0x8180 | rcode | (0x0200 if tc else 0)
    comp = {}
    body = question
    # the question name is at offset 12: register its suffixes for compression
    encode_name(qname, comp, 12)
    answers = []
    for rtype, owner, value in (records or []):
        rec = encode_name(owner, comp, 12 + len(body) + sum(len(a) for a in answers))
        base = 12 + len(body) + sum(len(a) for a in answers) + len(rec) + 10
        rd = rdata(rtype, value, comp, base)
        answers.append(rec + struct.pack(">HHIH", rtype, 1, 60, len(rd)) + rd)
    header = struct.pack(">HHHHHH", qid, flags, 1, len(answers), 0, 0)
    return header + body + b"".join(answers)


def answers_for(qname, qtype):
    """The records a recursive resolver would return, or None for NXDOMAIN."""
    if lookup(qname) is None:
        return None
    recs = []
    cur = qname
    for _ in range(8):
        entries = lookup(cur)
        if entries is None:
            break
        cn = [v for t, v in entries if t == CNAME]
        if cn:
            recs.append((CNAME, cur, cn[0]))
            if qname == "cnameonly.test":
                return recs
            cur = cn[0]
            continue
        for t, v in entries:
            if t == qtype:
                recs.append((t, cur, v))
        break
    return recs


def evil_answer(qid, qname, qtype, question):
    """A malformed or hostile response for one of the EVIL names (A queries only; AAAA gets NODATA)."""
    def header(an):
        return struct.pack(">HHHHHH", qid, 0x8180, 1, an, 0, 0)
    pos = 12 + len(question)                               # where the first answer starts
    if qtype != A:
        return header(0) + question
    rr_fixed = lambda rtype, rdlen: struct.pack(">HHIH", rtype, 1, 60, rdlen)
    if qname == "evil-ptrloop.test":
        # a CNAME whose target is a compression pointer to itself: decoding it must stop
        rdata_at = pos + 2 + 10
        return header(1) + question + struct.pack(">H", 0xC00C) + rr_fixed(CNAME, 2) + struct.pack(">H", 0xC000 | rdata_at)
    if qname == "evil-short.test":
        return header(1) + question + b"\xc0\x0c\x00\x01\x00"          # cut in the middle of a record
    if qname == "evil-badlen.test":
        return header(1) + question + b"\xc0\x0c" + rr_fixed(A, 500) + b"\x7f\x00\x00\x01"
    if qname == "evil-longcname.test":
        target = b"".join(bytes([63]) + b"x" * 63 for _ in range(5)) + b"\0"      # 321 bytes of name
        return header(1) + question + b"\xc0\x0c" + rr_fixed(CNAME, len(target)) + target
    if qname == "evil-manya.test":
        rrs = b"".join(b"\xc0\x0c" + rr_fixed(A, 4) + socket.inet_aton("10.0.%d.%d" % (i // 250, i % 250 + 1)) for i in range(100))
        return header(100) + question + rrs
    if qname == "evil-cnameloop.test":
        target = encode_name("evil-cnameloop.test", {}, 0)
        return header(1) + question + b"\xc0\x0c" + rr_fixed(CNAME, len(target)) + target
    if qname == "evil-ancount.test":
        # claims 60 answers, holds one
        return header(60) + question + b"\xc0\x0c" + rr_fixed(A, 4) + socket.inet_aton("127.0.0.1")
    return header(0) + question


class Dns:
    def __init__(self, role, log):
        self.role = role
        self.log = log
        self.seen = {}          # (name, type) -> number of UDP queries so far
        self.udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.udp.bind(("127.0.0.1", 0))
        self.port = self.udp.getsockname()[1]
        self.tcp = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.tcp.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.tcp.bind(("127.0.0.1", self.port))
        self.tcp.listen(16)

    def reply(self, data, via_tcp):
        q = parse_query(data)
        if q is None:
            return []
        qid, qname, qtype, question = q
        tname = {A: "A", AAAA: "AAAA"}.get(qtype, str(qtype))
        self.log.write("%s %s %s %s\n" % (self.role, "tcp" if via_tcp else "udp", tname, qname))
        self.log.flush()
        n = self.seen.get((qname, qtype), 0) + (0 if via_tcp else 1)
        if not via_tcp:
            self.seen[(qname, qtype)] = n
        if qname.endswith(".flaky.test") and qtype == A and not via_tcp and n == 1 and self.role == "first":
            return []                                       # dropped: the client moves on to the next nameserver
        if qname.endswith(".retry.test") and qtype == A and not via_tcp and n == 1:
            return []                                       # dropped by both: the client must retry
        if qname == "slowaaaa.test" and qtype == AAAA:
            return []                                       # never answered
        if qname == "trunc.test" and not via_tcp:
            return [build_answer(qid, qname, qtype, question, tc=True)]
        if qname == "servfail.test" and self.role == "first":
            return [build_answer(qid, qname, qtype, question, rcode=2)]
        if qname in EVIL:
            return [evil_answer(qid, qname, qtype, question)]
        recs = answers_for(qname, qtype)
        if recs is None:
            out = build_answer(qid, qname, qtype, question, rcode=3)
        else:
            out = build_answer(qid, qname, qtype, question, records=recs)
        if qname == "junk.test" and not via_tcp:
            bad = struct.pack(">H", qid ^ 0x5555) + out[2:]
            return [bad, out]
        return [out]

    def serve_udp(self):
        while True:
            data, addr = self.udp.recvfrom(4096)
            try:
                for r in self.reply(data, False):
                    self.udp.sendto(r, addr)
            except Exception as e:                          # a malformed query: ignore it
                sys.stderr.write("dns udp: %r\n" % (e,))

    def serve_tcp(self):
        while True:
            c, _ = self.tcp.accept()
            threading.Thread(target=self.one_tcp, args=(c,), daemon=True).start()

    def one_tcp(self, c):
        try:
            c.settimeout(3)
            hdr = b""
            while len(hdr) < 2:
                hdr += c.recv(2 - len(hdr))
            (n,) = struct.unpack(">H", hdr)
            data = b""
            while len(data) < n:
                data += c.recv(n - len(data))
            for r in self.reply(data, True):
                c.sendall(struct.pack(">H", len(r)) + r)
        except Exception as e:
            sys.stderr.write("dns tcp: %r\n" % (e,))
        finally:
            c.close()

    def start(self):
        threading.Thread(target=self.serve_udp, daemon=True).start()
        threading.Thread(target=self.serve_tcp, daemon=True).start()


def accept_forever(s):
    while True:
        try:
            c, _ = s.accept()
            c.close()
        except OSError:
            return


def listener(family, host):
    s = socket.socket(family, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind((host, 0))
    s.listen(64)
    threading.Thread(target=accept_forever, args=(s,), daemon=True).start()
    return s


def main():
    tmp = tempfile.mkdtemp(prefix="seto-net-")
    log = open(os.path.join(tmp, "queries.log"), "w")
    keep = []                                               # sockets that must stay open

    open_s = listener(socket.AF_INET, "127.0.0.1")
    keep.append(open_s)
    env = {"SETO_NET_OPEN": open_s.getsockname()[1]}

    open6 = None
    try:
        open6 = listener(socket.AF_INET6, "::1")
        keep.append(open6)
        env["SETO_NET_OPEN6"] = open6.getsockname()[1]
    except OSError:
        pass

    closed = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    closed.bind(("127.0.0.1", 0))
    env["SETO_NET_CLOSED"] = closed.getsockname()[1]
    closed.close()

    # a port whose accept queue is full: further SYNs are dropped, so a connect just hangs
    hang = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    hang.bind(("127.0.0.1", 0))
    hang.listen(0)
    keep.append(hang)
    hang_port = hang.getsockname()[1]
    for _ in range(8):
        c = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        c.setblocking(False)
        try:
            c.connect(("127.0.0.1", hang_port))
        except BlockingIOError:
            pass
        keep.append(c)
        _, w, _ = select.select([], [c], [], 0.2)
        if not w:
            break
    env["SETO_NET_HANG"] = hang_port

    dns1, dns2 = Dns("first", log), Dns("second", log)
    dns1.start()
    dns2.start()

    hosts = os.path.join(tmp, "hosts")
    with open(hosts, "w") as f:
        f.write("# names for the resolver tests\n")
        f.write("127.0.0.1 seto-a.test   seto-alias.test # a comment\n")
        f.write("::1       seto-v6.test\n")
        f.write("127.0.0.1\tMixed-Case.TEST\n")
        f.write("127.0.0.1 seto-dual.test\n::1 seto-dual.test\n")
        f.write("0.0.0.0 seto-blackhole.test\n")
        f.write("bad-line-without-names\n\n   \t  \n")
        f.write("127.0.0.1 web.test.hosts-shadow\n")
    resolv = os.path.join(tmp, "resolv.conf")
    with open(resolv, "w") as f:
        f.write("# fake nameservers\n")
        f.write("nameserver 127.0.0.1:%d\n" % dns1.port)
        f.write("nameserver 127.0.0.1:%d\n" % dns2.port)
        f.write("search lab.test\n")
        f.write("options ndots:1 timeout:1 attempts:2\n")
    env["SETO_HOSTS"] = hosts
    env["SETO_RESOLV_CONF"] = resolv
    env["SETO_NET_DIR"] = tmp

    for k, v in env.items():
        print("export %s=%s" % (k, v))
    print("READY")
    sys.stdout.flush()
    while True:
        time.sleep(3600)


if __name__ == "__main__":
    main()
