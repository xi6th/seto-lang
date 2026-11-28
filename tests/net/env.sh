# Sourced by tests/run.sh and tests/asan.sh: start the local test servers (tests/net/server.py) and give
# the tests that need them their environment.
#
#   net_start <dir>     start the servers (state in <dir>); sets NET_SKIP=1 when python3 is missing
#   net_stop            stop them
#   net_run <test> cmd  run cmd; a test whose file name starts with net_ gets the ports, the hosts file and
#                       the resolv.conf of the servers; netreal_ gets the ports only (it must see the real
#                       /etc/hosts and /etc/resolv.conf); any other test gets nothing extra
#   net_skipped <test>  true when the test needs the servers and they are not available
#
# The test programs read their environment: SETO_NET_OPEN, SETO_NET_OPEN6 (absent without IPv6 loopback),
# SETO_NET_CLOSED, SETO_NET_HANG, SETO_HOSTS, SETO_RESOLV_CONF (documented in docs/RUNTIME.md and in
# tests/net/server.py).

NET_SKIP=0
NET_PID=""
NET_ALL=()
NET_PORTS=()

net_start() {
    local dir=$1
    if ! command -v python3 >/dev/null 2>&1; then
        echo "skip  the network tests (python3 is not installed)"
        NET_SKIP=1
        return
    fi
    python3 "$(dirname "${BASH_SOURCE[0]}")/server.py" >"$dir/net.env" 2>"$dir/net.err" &
    NET_PID=$!
    local i
    for i in $(seq 1 100); do
        grep -q '^READY$' "$dir/net.env" 2>/dev/null && break
        sleep 0.1
    done
    if ! grep -q '^READY$' "$dir/net.env" 2>/dev/null; then
        echo "skip  the network tests (the test servers did not start: $(head -c 200 "$dir/net.err"))"
        NET_SKIP=1
        kill "$NET_PID" 2>/dev/null
        return
    fi
    local line kv
    while read -r line; do
        case "$line" in
            export\ *)
                kv=${line#export }
                NET_ALL+=("$kv")
                case "$kv" in
                    SETO_HOSTS=* | SETO_RESOLV_CONF=*) ;;
                    *) NET_PORTS+=("$kv") ;;
                esac
                ;;
        esac
    done <"$dir/net.env"
}

net_stop() {
    if [ -n "$NET_PID" ]; then
        kill "$NET_PID" 2>/dev/null
        wait "$NET_PID" 2>/dev/null
        NET_PID=""
    fi
}

net_skipped() {
    case "$(basename "$1")" in
        net_* | netreal_*) [ "$NET_SKIP" = 1 ] ;;
        *) return 1 ;;
    esac
}

net_run() {
    local name
    name=$(basename "$1")
    shift
    case "$name" in
        netreal_*) env "${NET_PORTS[@]}" "$@" ;;
        net_*) env "${NET_ALL[@]}" "$@" ;;
        *) "$@" ;;
    esac
}
