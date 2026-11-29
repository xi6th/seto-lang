# Networking

If a local connection check fails, confirm the address and port where the service is
listening. Trying the listening address directly helps you work out whether to investigate
hostname resolution or the listener itself.

## Interpret a TCP connection check

`tcp_open` checks whether a host and port accept a TCP connection within a timeout. Use it to
answer a reachability question. A successful connection says the endpoint accepted TCP.
An application-level health check needs a response from the application protocol as well.

For a manual check, run this example against a local service listening on port `8080`.
Save it as `check_local.seto` and run `seto check_local.seto`.

```seto
print(tcp_open("127.0.0.1", 8080))
```

Expect `true` when your service accepts the connection. Stop the service and run the same
check again to see `false`. A timeout and a refused connection can both produce a failed check.

## Names and addresses

The runtime accepts address literals and resolves hostnames through its hosts-file and DNS support.
An address such as `127.0.0.1` lets you check the listener independently of name resolution.
For implementation details, see [Threads and I/O](ch11-03-threads-and-io.md).
