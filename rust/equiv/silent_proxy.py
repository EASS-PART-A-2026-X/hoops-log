"""A TCP proxy for the gate: on SIGUSR1 the connections open now go silent (read and thrown away, never
closed), while new ones work. That is what a stuck pooler looks like: the old connection is dead, the
database is fine. Usage: silent_proxy.py <listen port> <target port>   (both on 127.0.0.1)
"""
import signal
import socket
import sys
import threading

listen, target = int(sys.argv[1]), int(sys.argv[2])
silenced: list[threading.Event] = []


def pump(source: socket.socket, sink: socket.socket, silent: threading.Event) -> None:
    while True:
        try:
            data = source.recv(65536)
            if not data:
                break
            if not silent.is_set():
                sink.sendall(data)
        except OSError:
            break
    if not silent.is_set():
        try:
            sink.shutdown(socket.SHUT_WR)
        except OSError:
            pass


signal.signal(signal.SIGUSR1, lambda *_: [s.set() for s in silenced])
server = socket.socket()
server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
server.bind(("127.0.0.1", listen))
server.listen()
while True:
    client, _ = server.accept()
    upstream = socket.create_connection(("127.0.0.1", target))
    silent = threading.Event()
    silenced.append(silent)
    for a, b in ((client, upstream), (upstream, client)):
        threading.Thread(target=pump, args=(a, b, silent), daemon=True).start()
