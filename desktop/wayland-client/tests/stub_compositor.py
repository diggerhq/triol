"""Stub of the X01 compositor for X02 host tests. TEST CONFIGURATION ONLY.

    python3 -m tests.stub_compositor SOCKET [--ignore-levels] [--once] [--log FILE]

X01 (desktop/compositor, PR #68) is not on main. This stub offers the same
globals X01 serves (wl_compositor v4, wl_shm v1, xdg_wm_base v1) plus
tirol_window_manager_v1, over a real AF_UNIX socket. It decodes the Wayland
wire format itself from the protocol XML (it does not use libwayland-server),
so the libwayland client under test is checked against an independent
decoder. Window state is delegated to model/stacking.py; --ignore-levels is
the negative control (a compositor that stacks by recency only and so draws a
floating panel below a normal window).

It is not evidence of X01 or of a guest. Exits when the last client leaves
(--once) or on SIGTERM.
"""
from __future__ import annotations

import argparse
import array
import os
import select
import socket
import struct
import sys
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, ROOT)
from model.stacking import World  # noqa: E402

XML = [os.path.join(ROOT, "third_party/wayland/protocol/wayland.xml"),
       os.path.join(ROOT, "third_party/wayland-protocols/stable/xdg-shell/xdg-shell.xml"),
       os.path.join(ROOT, "protocol/tirol-window-v1.xml")]
GLOBALS = [("wl_compositor", 4), ("wl_shm", 1), ("xdg_wm_base", 1), ("tirol_window_manager_v1", 1)]
UNSUPPORTED_TIROL = {"set_collection_behavior"}
OUTPUT = {"w": 1280, "h": 800, "menubar_h": 24}


class Proto:
    def __init__(self, paths):
        self.ifaces = {}
        for p in paths:
            for i in ET.parse(p).getroot().iter("interface"):
                msgs = {}
                for kind in ("request", "event"):
                    msgs[kind] = [(m.get("name"), [(a.get("type"), a.get("interface"))
                                                  for a in m.iter("arg")])
                                  for m in i.iter(kind)]
                self.ifaces[i.get("name")] = msgs

    def opcode(self, iface, ev):
        for n, (name, _) in enumerate(self.ifaces[iface]["event"]):
            if name == ev:
                return n
        raise KeyError(f"{iface}.{ev}")


class ProtocolError(Exception):
    pass


class Client:
    def __init__(self, srv, sock, n):
        self.srv, self.sock, self.n = srv, sock, n
        self.buf, self.fds = b"", []
        self.objs = {1: ("wl_display", None)}
        self.app = f"app{n}"
        self.manager = None
        self.pid = struct.unpack("3i", sock.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))[0]
        self.sent = {}
        self.dead = False

    # -- encoding ----------------------------------------------------------
    def send(self, oid, ev, *args):
        iface = self.objs[oid][0]
        op = self.srv.proto.opcode(iface, ev)
        sig = self.srv.proto.ifaces[iface]["event"][op][1]
        body = b""
        for (t, _), v in zip(sig, args):
            if t in ("int", "fixed"):
                body += struct.pack("<i", v)
            elif t in ("uint", "object", "new_id"):
                body += struct.pack("<I", v or 0)
            elif t == "string":
                if v is None:
                    body += struct.pack("<I", 0)
                else:
                    b = v.encode() + b"\0"
                    body += struct.pack("<I", len(b)) + b + b"\0" * (-len(b) % 4)
            elif t == "array":
                body += struct.pack("<I", len(v)) + v + b"\0" * (-len(v) % 4)
            else:
                raise ProtocolError(f"cannot encode {t}")
        if self.dead:
            return
        try:
            self.sock.sendall(struct.pack("<II", oid, (8 + len(body)) << 16 | op) + body)
        except OSError:          # client went away; serve() drops it
            self.dead = True
        self.srv.log(f"-> c{self.n} {iface}@{oid}.{ev}{tuple(args)}")

    def delete(self, oid):
        self.objs.pop(oid, None)
        if oid < 0xff000000:
            self.send(1, "delete_id", oid)

    # -- decoding ----------------------------------------------------------
    def feed(self):
        fds = array.array("i")
        data, anc, _, _ = self.sock.recvmsg(4096, socket.CMSG_SPACE(28 * fds.itemsize))
        for lvl, typ, d in anc:
            if lvl == socket.SOL_SOCKET and typ == socket.SCM_RIGHTS:
                fds.frombytes(d[: len(d) - len(d) % fds.itemsize])
        self.fds.extend(fds)
        if not data:
            return False
        self.buf += data
        while len(self.buf) >= 8:
            oid, w = struct.unpack_from("<II", self.buf)
            size, op = w >> 16, w & 0xffff
            if size < 8 or size % 4:
                raise ProtocolError(f"bad size {size}")
            if len(self.buf) < size:
                break
            msg, self.buf = self.buf[8:size], self.buf[size:]
            self.dispatch(oid, op, msg)
        return True

    def dispatch(self, oid, op, msg):
        if oid not in self.objs:
            raise ProtocolError(f"unknown object {oid}")
        iface, data = self.objs[oid]
        reqs = self.srv.proto.ifaces[iface]["request"]
        if op >= len(reqs):
            raise ProtocolError(f"{iface}: bad opcode {op}")
        name, sig = reqs[op]
        args, off = [], 0
        for t, itf in sig:
            if t == "fd":
                args.append(self.fds.pop(0))
                continue
            (v,) = struct.unpack_from("<i" if t in ("int", "fixed") else "<I", msg, off)
            off += 4
            if t == "string":
                s = msg[off: off + v - 1].decode() if v else None
                off += (v + 3) & ~3
                args.append(s)
            elif t == "new_id" and itf is None:      # wl_registry.bind
                s = msg[off: off + v - 1].decode()
                off += (v + 3) & ~3
                ver, nid = struct.unpack_from("<II", msg, off)
                off += 8
                args.extend([s, ver, nid])
            elif t == "array":
                args.append(msg[off: off + v])
                off += (v + 3) & ~3
            else:
                args.append(v)
        self.srv.log(f"<- c{self.n} {iface}@{oid}.{name}{tuple(args)}")
        h = getattr(self.srv, f"r_{iface}__{name}", None)
        if h is None:
            if iface.startswith("tirol_") and name in UNSUPPORTED_TIROL:
                self.send(self.manager, "unsupported", name)
                return
            if name == "destroy":
                self.delete(oid)
                return
            raise ProtocolError(f"stub: {iface}.{name} not implemented")
        h(self, oid, data, *args)


class Surface:
    def __init__(self):
        self.pending = None   # (w, h) of attached buffer
        self.size = None
        self.toplevel = None  # xdg_toplevel oid
        self.xdg = None
        self.configured = False


class TWin:
    """A tirol_window before and after it maps into the model."""
    def __init__(self, client, oid, surface, number):
        self.client, self.oid, self.surface, self.number = client, oid, surface, number
        self.name = f"w{number}"
        self.title = ""
        self.level, self.flags, self.inset, self.pos = 0, [], 0, (0, 0)
        self.parent = None
        self.mapped = False


class Server:
    def __init__(self, path, ignore_levels=False, logf=None):
        self.proto = Proto(XML)
        self.world = World({"format": "tirol-window-script", "v": 0, "output": OUTPUT,
                            "apps": [], "steps": []}, ignore_levels)
        self.lsock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        if os.path.exists(path):
            os.unlink(path)
        self.lsock.bind(path)
        self.lsock.listen(8)
        self.clients, self.nclients = {}, 0
        self.wins: dict[str, TWin] = {}
        self.next_number = 1
        self.logf = logf
        self.serial = 0
        self._titles = {}

    def log(self, s):
        if self.logf:
            self.logf.write(s + "\n")

    # -- core --------------------------------------------------------------
    def r_wl_display__sync(self, c, oid, _, cb):
        c.objs[cb] = ("wl_callback", None)
        c.send(cb, "done", self.serial)
        c.delete(cb)

    def r_wl_display__get_registry(self, c, oid, _, reg):
        c.objs[reg] = ("wl_registry", None)
        for i, (name, ver) in enumerate(GLOBALS):
            c.send(reg, "global", i + 1, name, ver)

    def r_wl_registry__bind(self, c, oid, _, name, iface, ver, nid):
        gname, gver = GLOBALS[name - 1]
        if iface != gname or ver > gver:
            raise ProtocolError(f"bad bind {iface} v{ver}")
        c.objs[nid] = (iface, None)
        if iface == "wl_shm":
            c.send(nid, "format", 0)
            c.send(nid, "format", 1)
        if iface == "tirol_window_manager_v1":
            if c.manager is not None:
                raise ProtocolError("already_bound")
            c.manager = nid
            self.world.add_app(c.app)
            self.emit()

    def r_wl_compositor__create_surface(self, c, oid, _, nid):
        c.objs[nid] = ("wl_surface", Surface())

    def r_wl_shm__create_pool(self, c, oid, _, nid, fd, size):
        os.close(fd)
        c.objs[nid] = ("wl_shm_pool", size)

    def r_wl_shm_pool__create_buffer(self, c, oid, size, nid, offset, w, h, stride, fmt):
        if offset + stride * h > size or stride < w * 4:
            raise ProtocolError("invalid_stride")
        c.objs[nid] = ("wl_buffer", (w, h))

    def r_wl_surface__attach(self, c, oid, s, buf, x, y):
        s.pending = c.objs[buf][1] if buf else None

    def r_wl_surface__damage_buffer(self, c, oid, s, *a):
        pass

    r_wl_surface__damage = r_wl_surface__damage_buffer

    def r_wl_surface__frame(self, c, oid, s, cb):
        c.objs[cb] = ("wl_callback", None)
        c.send(cb, "done", 0)
        c.delete(cb)

    def r_wl_surface__commit(self, c, oid, s):
        if s.toplevel and not s.configured:
            self._configure(c, s)
            return
        if s.pending and s.size is None:
            s.size = s.pending
            tw = c.objs[s.toplevel][1]
            if tw is not None:
                self.map(tw)

    def _configure(self, c, s):
        s.configured = True
        c.send(s.toplevel, "configure", 0, 0, b"")
        self.serial += 1
        c.send(s.xdg, "configure", self.serial)

    def r_wl_surface__destroy(self, c, oid, s):
        c.delete(oid)

    def r_xdg_wm_base__get_xdg_surface(self, c, oid, _, nid, surf):
        s = c.objs[surf][1]
        s.xdg = nid
        c.objs[nid] = ("xdg_surface", s)

    def r_xdg_wm_base__pong(self, c, oid, _, serial):
        pass

    def r_xdg_surface__get_toplevel(self, c, oid, s, nid):
        s.toplevel = nid
        c.objs[nid] = ("xdg_toplevel", None)

    def r_xdg_surface__ack_configure(self, c, oid, s, serial):
        pass

    def r_xdg_surface__set_window_geometry(self, c, oid, s, *a):
        pass

    def r_xdg_toplevel__set_title(self, c, oid, tw, title):
        self._titles[(c.n, oid)] = title
        if tw is not None:
            tw.title = title
            if tw.mapped:
                self.world.w[tw.name].title = title

    def r_xdg_toplevel__set_app_id(self, c, oid, tw, app_id):
        pass

    # -- tirol -------------------------------------------------------------
    def r_tirol_window_manager_v1__get_window(self, c, oid, _, nid, top):
        if c.objs[top][1] is not None:
            raise ProtocolError("role")
        surf = next(s for (i, s) in c.objs.values() if i == "xdg_surface" and s.toplevel == top)
        tw = TWin(c, nid, surf, self.next_number)
        self.next_number += 1
        tw.title = self._titles.get((c.n, top), "")
        c.objs[top] = ("xdg_toplevel", tw)
        c.objs[nid] = ("tirol_window_v1", tw)
        self.wins[tw.name] = tw
        c.send(nid, "window_number", tw.number)

    def r_tirol_window_manager_v1__set_activation_policy(self, c, oid, _, p):
        names = ("regular", "accessory", "prohibited")
        if p >= len(names):
            raise ProtocolError("bad_policy")
        self.step({"op": "set_policy", "app": c.app, "policy": names[p]})

    def r_tirol_window_manager_v1__activate(self, c, oid, _):
        self.step({"op": "activate", "app": c.app})

    def r_tirol_window_manager_v1__create_menu(self, c, oid, _, nid):
        c.objs[nid] = ("tirol_menu_v1", {"items": [], "pending": []})

    def r_tirol_menu_v1__add_item(self, c, oid, m, iid, parent, title, key, mods, flags):
        if iid == 0 or any(i[0] == iid for i in m["pending"]) or (
                parent and not any(i[0] == parent for i in m["pending"])):
            raise ProtocolError("bad_menu")
        m["pending"].append((iid, parent, title))

    def r_tirol_menu_v1__clear(self, c, oid, m):
        m["pending"] = []

    def r_tirol_menu_v1__commit(self, c, oid, m):
        m["items"] = list(m["pending"])

    def r_tirol_window_manager_v1__set_menu(self, c, oid, _, menu):
        items = c.objs[menu][1]["items"] if menu else []
        self.world.apps[c.app]["menu"] = [t for (i, p, t) in items if p == 0]

    def r_tirol_window_manager_v1__get_window_list(self, c, oid, _, nid):
        c.objs[nid] = ("tirol_window_list_v1", None)
        order = self.world.front_to_back()
        rest = [n for n in self.world.w if n not in order]
        for n in order + rest:
            tw, w = self.wins[n], self.world.w[n]
            c.send(nid, "entry", tw.number, tw.client.pid, w.level, *w.frame,
                   1 if n in order else 0, tw.title if tw.client is c else None)
        c.send(nid, "done")
        c.delete(nid)

    def r_tirol_window_v1__set_level(self, c, oid, tw, level):
        tw.level = level
        if tw.mapped:
            self.step({"op": "set_level", "win": tw.name, "level": level})

    def r_tirol_window_v1__set_flags(self, c, oid, tw, flags):
        names = [f for b, f in ((1, "cannot_become_key"), (2, "cannot_become_main"),
                                (4, "hides_on_deactivate")) if flags & b]
        tw.flags = names
        if tw.mapped:
            self.step({"op": "set_flags", "win": tw.name, "flags": names})

    def r_tirol_window_v1__set_content_inset(self, c, oid, tw, top):
        tw.inset = top
        if tw.mapped:
            self.world.w[tw.name].inset = top

    def r_tirol_window_v1__set_position(self, c, oid, tw, x, y):
        tw.pos = (x, y)
        if tw.mapped:
            self.step({"op": "set_position", "win": tw.name, "x": x, "y": y})

    def r_tirol_window_v1__order(self, c, oid, tw, mode, rel):
        modes = {0: "out", 1: "above", 0xffffffff: "below"}
        st = {"op": "order", "win": tw.name, "mode": modes[mode]}
        if rel:
            st["rel"] = c.objs[rel][1].name
        self.step(st)

    def r_tirol_window_v1__make_key(self, c, oid, tw):
        if tw.mapped:
            self.step({"op": "make_key", "win": tw.name})

    def r_tirol_window_v1__begin_sheet(self, c, oid, tw, parent):
        p = c.objs[parent][1]
        if p is tw or p.parent is not None:
            raise ProtocolError("bad_parent")
        tw.parent = p

    def r_tirol_window_v1__end_sheet(self, c, oid, tw):
        self.step({"op": "end_sheet", "win": tw.name})

    def r_tirol_window_v1__set_fullscreen(self, c, oid, tw, on):
        self.step({"op": "fullscreen", "win": tw.name, "on": on})

    def map(self, tw):
        tw.mapped = True
        w, h = tw.surface.size
        if tw.parent is not None:
            self.step({"op": "begin_sheet", "app": tw.client.app, "win": tw.name,
                       "title": tw.title, "parent": tw.parent.name, "size": [w, h]})
        else:
            self.step({"op": "map", "app": tw.client.app, "win": tw.name, "title": tw.title,
                       "frame": [tw.pos[0], tw.pos[1], w, h], "level": tw.level,
                       "flags": tw.flags, "inset": tw.inset})

    def step(self, st):
        self.world.step(st)
        self.emit()

    def emit(self):
        """Send every observable change since the last call."""
        wd = self.world
        for c in self.clients.values():
            if c.manager is None:
                continue
            a = c.app
            act = 1 if wd.active == a else 0
            mb = (1 if wd.owner == a else 0, 1 if wd.menubar_visible() else 0)
            if c.sent.get("active") != act:
                c.sent["active"] = act
                c.send(c.manager, "activation", act)
            if c.sent.get("menu_bar") != mb:
                c.sent["menu_bar"] = mb
                c.send(c.manager, "menu_bar", *mb)
        order = set(wd.front_to_back())
        for n, tw in self.wins.items():
            if not tw.mapped or tw.oid not in tw.client.objs:
                continue
            w = wd.w[n]
            c = tw.client
            fr = tuple(w.frame)
            st = (1 if wd.key == n else 0,
                  1 if wd.apps[w.app]["main"] == n and wd.active == w.app else 0,
                  1 if n in order else 0, 1 if w.fullscreen else 0)
            if c.sent.get(("frame", n)) != fr:
                c.sent[("frame", n)] = fr
                c.send(tw.oid, "frame", *fr)
            if c.sent.get(("state", n)) != st:
                c.sent[("state", n)] = st
                c.send(tw.oid, "state", *st)

    # -- loop --------------------------------------------------------------
    def serve(self, once):
        seen = False
        while True:
            socks = [self.lsock] + [c.sock for c in self.clients.values()]
            r, _, _ = select.select(socks, [], [], 30)
            if not r:
                self.log("timeout")
                return 3
            for s in r:
                if s is self.lsock:
                    cs, _ = self.lsock.accept()
                    self.nclients += 1
                    self.clients[cs.fileno()] = Client(self, cs, self.nclients)
                    seen = True
                    continue
                c = self.clients[s.fileno()]
                try:
                    alive = c.feed() and not c.dead
                except OSError:
                    alive = False
                except (ProtocolError, KeyError, IndexError, StopIteration) as e:
                    self.log(f"PROTOCOL_ERROR c{c.n}: {e}")
                    print(f"STUB PROTOCOL_ERROR c{c.n}: {e}", file=sys.stderr)
                    alive = False
                if not alive:
                    del self.clients[s.fileno()]
                    s.close()
            if once and seen and not self.clients:
                return 0


def main(argv=None):
    ap = argparse.ArgumentParser(prog="tests.stub_compositor")
    ap.add_argument("socket")
    ap.add_argument("--ignore-levels", action="store_true")
    ap.add_argument("--once", action="store_true")
    ap.add_argument("--log")
    a = ap.parse_args(argv)
    logf = open(a.log, "w") if a.log else None
    srv = Server(a.socket, a.ignore_levels, logf)
    print("STUB READY", flush=True)
    rc = srv.serve(a.once)
    if logf:
        logf.close()
    return rc


if __name__ == "__main__":
    sys.exit(main())
