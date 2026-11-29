# Networking

Seto's networking support is small and deliberate: one built-in function, `tcp_open`, that answers the
question **"does this host accept a TCP connection on this port?"**. That is enough to write port
scanners, health checks and "wait until the database is up" scripts. It is not a socket API: you cannot
send or receive data with it. The function is built into the runtime, which contains its own DNS resolver
because Seto programs do not link against a C library.

```text
tcp_open(host: ref[str], port: i64) -> bool
```

## Using `tcp_open`

`tcp_open("127.0.0.1", 8080)` tries to connect, closes the connection again straight away, and returns
`true` if the connection was accepted. It returns `false` for **every** kind of failure: nothing is
listening, the host name does not resolve, the connection is refused, the host does not answer within a
second, the port is out of range. Because the answer is a plain `bool`, there is nothing to handle:

```seto
if tcp_open("127.0.0.1", 1):
    print("port 1 is open")
else:
    print("port 1 is closed")

print(tcp_open("no-such-host.invalid", 80))
print(tcp_open("", 80))
```

Output:

```text
port 1 is closed
false
false
```

Here is a small tool that takes a host and a port on the command line and reports on them:

```seto
def check(host: ref[str], text: ref[str]):
    match parse_int(text):
        case Ok(port):
            if tcp_open(host, port):
                print(host + ":" + text + " is open")
            else:
                print(host + ":" + text + " is closed")
        case Err(message):
            print(message)

a = args()
if len(a) == 2:
    check(a[0], a[1])
else:
    print("usage: portcheck HOST PORT")
```

Output:

```text
usage: portcheck HOST PORT
```

To try it, start something that listens (any server will do; here a throwaway web server on port 8765),
and compare an open port with a closed one:

```sh
$ python3 -m http.server 8765 --bind 127.0.0.1 &
$ seto portcheck.seto 127.0.0.1 8765
127.0.0.1:8765 is open
$ seto portcheck.seto localhost 8765
localhost:8765 is open
$ seto portcheck.seto 127.0.0.1 8766
127.0.0.1:8766 is closed
$ seto portcheck.seto localhost abc
invalid integer: abc
$ seto portcheck.seto
usage: portcheck HOST PORT
```

### Scanning a range of ports

Because `tcp_open` is quick for local and well-behaved hosts, a loop is a complete port scanner. (Scan only
machines you own or are allowed to test.)

```seto
host = "127.0.0.1"
port = 20
found = 0
while port <= 25:
    if tcp_open(host, port):
        print("open: " + str(port))
        found += 1
    port += 1
print("scan finished, " + str(found) + " open")
```

Output:

```text
scan finished, 0 open
```

### Waiting for a service

`sleep_ms` pauses the program, so a retry loop is easy to write:

```seto
def wait_for(host: ref[str], port: i64, attempts: i64) -> bool:
    for i in range(attempts):
        if tcp_open(host, port):
            return True
        sleep_ms(100)
    return False

print(wait_for("127.0.0.1", 1, 3))
```

Output:

```text
false
```

## What a host can be

The `host` argument goes through the following steps, in this order. The first one that gives addresses
decides; if none does, the result is `false`.

1. **`*`** means the loopback addresses (`127.0.0.1` and `::1`).
2. **An address literal** is used as it is. IPv4 literals are accepted in all the traditional forms: dotted
   decimal (`127.0.0.1`), shortened forms (`127.1`), hexadecimal and octal parts (`0x7f.1`,
   `0177.0.0.1`), and a single number (`2130706433`). IPv6 literals are accepted as usual (`::1`,
   `::ffff:127.0.0.1`, `fe80::1%eth0` with an optional interface name or number after `%`).
3. **The hosts file**, `/etc/hosts`. Each line is an address followed by one or more names; `#` starts a
   comment; names are compared without regard to case, and both IPv4 and IPv6 entries are used.
4. **DNS**, using the settings in `/etc/resolv.conf`: the `nameserver` lines, the `search` or `domain` list
   and the options `ndots`, `timeout` and `attempts`. The resolver asks for IPv4 addresses (an `A` query)
   first; only if none of them accepts the connection does it ask for IPv6 addresses (`AAAA`), so a service
   that answers on IPv4 never waits for an IPv6 lookup. It follows `CNAME` chains and retries over TCP when
   an answer is too large for UDP.

All the addresses found are tried in turn, and the first that accepts the connection wins.

The `127.0.0.1`, `localhost`, `127.1` and `2130706433` of the earlier examples are therefore the same
address written four ways, and you can see the same result for each:

```seto
for host in ["127.0.0.1", "127.1", "0x7f.1", "2130706433", "localhost"]:
    print(host + " -> " + str(tcp_open(host, 1)))
```

Output:

```text
127.0.0.1 -> false
127.1 -> false
0x7f.1 -> false
2130706433 -> false
localhost -> false
```

## Ports and timeouts

* A port is a number from 1 to 65535. A larger number is taken modulo 65536, as the operating system's
  own address functions do (so `65537` means port 1), a negative port is never open, and nothing listens
  on port 0.
* Each connection attempt waits **one second** for an answer. A host that silently drops packets (a
  firewalled address, for example) therefore makes `tcp_open` take about a second before it returns `false`.
* Nothing is cached. Every call reads `/etc/hosts` and `/etc/resolv.conf` again and sends its own DNS
  queries.
* `tcp_open` is safe to call from several threads at once; each call has its own working state (see
  [Concurrency](ch08-00-concurrency.md)).

## Pointing the resolver at other files

Two environment variables replace the files the resolver reads. They are meant for tests, and they are
handy for trying a host name without editing the system's files:

| Variable | Replaces |
|---|---|
| `SETO_HOSTS` | `/etc/hosts` |
| `SETO_RESOLV_CONF` | `/etc/resolv.conf` (and a `nameserver` line may then carry a port, like `127.0.0.1:5353`) |

```sh
$ printf '127.0.0.1 myserver.test alias.test\n' > hosts.txt
$ SETO_HOSTS=$PWD/hosts.txt seto portcheck.seto myserver.test 8765
myserver.test:8765 is open
$ SETO_HOSTS=$PWD/hosts.txt seto portcheck.seto ALIAS.TEST 8765
ALIAS.TEST:8765 is open
```

## What is not here

* No way to send or receive bytes: `tcp_open` only tests that a connection can be made.
* No UDP, no server sockets, no HTTP.
* No function that returns the resolved address.

The runtime's own tests exercise the resolver against fake name servers (see
[Threads and I/O](ch11-03-threads-and-io.md) for how the runtime is built), and the reasons for writing the
resolver in Seto are in [The Runtime](ch11-01-runtime-overview.md).

## Summary

* `tcp_open(host, port)` returns `true` if a TCP connection to `host:port` is accepted within a second, and
  `false` in every other case.
* `host` may be `*`, an IPv4 or IPv6 literal, a name from `/etc/hosts`, or a name that DNS can resolve.
* There is no cache, no way to read or write data, and no error value: the answer is just a `bool`.
* `SETO_HOSTS` and `SETO_RESOLV_CONF` redirect the resolver to other files.
